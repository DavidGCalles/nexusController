//! Scientific Mapper (Rust port) — nexusController #7
//!
//! Port de `legacy-python/src/nexuscontroller/mappers/scientific_mapper.py` (v0.1).
//! Asistente de calibración interactivo: recorre los targets semánticos estándar,
//! captura el botón/eje físico correspondiente vía gilrs, calcula la línea base
//! de reposo ("Wait for Neutral") y serializa el perfil resultante a
//! `controller_config.json` (schema ADR-002, consumido por #6).
//!
//! Uso:
//! ```bash
//! cargo run --release --bin scientific_mapper -- [--out <ruta>] [--gamepad <idx>]
//! ```

use gilrs::{Axis, Button, GamepadId, Gilrs};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::thread::sleep;
use std::time::{Duration, Instant};

// --- Constantes de calibración (idénticas al legacy v0.1) ---

/// El mismo botón/eje debe mantenerse activo este tiempo para confirmarse.
const HOLD_TIME: Duration = Duration::from_millis(800);
/// Desviación mínima sobre la línea base para considerar que un eje se está moviendo.
const DELTA_THRESHOLD: f32 = 0.6;
/// Tolerancia para considerar el mando "en reposo" (Wait for Neutral).
const NEUTRAL_EPSILON: f32 = 0.2;
/// Muestras de la calibración de reposo (media móvil, como el legacy).
const CALIBRATION_SAMPLES: usize = 20;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(50);
const NEUTRAL_INTERVAL: Duration = Duration::from_millis(100);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Offset que marca un ID "botón-como-eje" dentro del mapa `axes` del perfil:
/// los gatillos que el hardware solo reporta como botón digital (p. ej. el
/// DragonRise KROM, cuyo eje analógico ABS_BRAKE queda como Axis::Unknown
/// para gilrs) se serializan como índice de BUTTON_TABLE + este offset. Los
/// IDs 0..AXIS_TABLE.len() siguen siendo índices de AXIS_TABLE.
const BUTTON_AS_AXIS_OFFSET: u32 = 100;

// --- Espacio de códigos (ADR-002) ---
// gilrs no expone IDs numéricos crudos como pygame: abstrae los mandos a sus
// enums `Button`/`Axis`. El "ID de hardware" del perfil es el índice del
// elemento en estas tablas canónicas. Productor (este bin) y consumidor
// (el lookup de #6) viven en el mismo repo y comparten este espacio de códigos,
// de modo que `controller_config.json` sigue siendo Name -> ID e invertible.

/// Todas las variantes conocidas de `gilrs::Button` (sin Unknown).
const BUTTON_TABLE: &[Button] = &[
    Button::South,
    Button::East,
    Button::C,
    Button::North,
    Button::West,
    Button::Z,
    Button::LeftTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::Mode,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

/// Todas las variantes conocidas de `gilrs::Axis` (sin Unknown).
const AXIS_TABLE: &[Axis] = &[
    Axis::LeftStickX,
    Axis::LeftStickY,
    Axis::LeftZ,
    Axis::RightStickX,
    Axis::RightStickY,
    Axis::RightZ,
    Axis::DPadX,
    Axis::DPadY,
];

/// Targets semánticos estándar, en el mismo orden que el legacy v0.1.
const BUTTON_TARGETS: &[&str] = &[
    "face_bottom",
    "face_right",
    "face_left",
    "face_top",
    "shoulder_left",
    "shoulder_right",
    "select",
    "start",
    "thumbl",
    "thumbr",
];

const AXIS_TARGETS: &[&str] = &[
    "left_stick_x",
    "left_stick_y",
    "right_stick_x",
    "right_stick_y",
    "trigger_left",
    "trigger_right",
];

// --- DTO de salida (schema ADR-002) ---

#[derive(Serialize)]
struct ControllerProfile {
    name: String,
    guid: String,
    buttons: BTreeMap<String, u32>,
    axes: BTreeMap<String, u32>,
    hats: BTreeMap<String, u32>,
    baseline: BTreeMap<String, f32>,
}

fn uuid_to_string(uuid: [u8; 16]) -> String {
    uuid.iter().map(|b| format!("{:02x}", b)).collect()
}

// --- Helpers de captura ---

/// Drena la cola de eventos de gilrs para que el estado del mando esté fresco.
fn pump(gilrs: &mut Gilrs) {
    while gilrs.next_event().is_some() {}
}

/// Primer botón pulsado según el orden de la tabla (igual que el legacy:
/// el primer `get_button` verdadero gana).
fn first_pressed(pad: &gilrs::Gamepad) -> Option<usize> {
    BUTTON_TABLE.iter().position(|&b| pad.is_pressed(b))
}

/// Desviación máxima sobre la línea base: (índice del eje, delta).
fn max_axis_delta(pad: &gilrs::Gamepad, baseline: &BTreeMap<u32, f32>) -> (usize, f32) {
    let mut best = (0usize, 0.0f32);
    for (i, &axis) in AXIS_TABLE.iter().enumerate() {
        let rest = baseline.get(&(i as u32)).copied().unwrap_or(0.0);
        let delta = (pad.value(axis) - rest).abs();
        if delta > best.1 {
            best = (i, delta);
        }
    }
    best
}

/// "Wait for Neutral": bloquea hasta que todos los ejes estén a menos de
/// NEUTRAL_EPSILON de su reposo y ningún botón esté pulsado.
fn wait_for_neutral(gilrs: &mut Gilrs, id: GamepadId, baseline: &BTreeMap<u32, f32>) {
    loop {
        print!("\r   ✋ Suelta los controles... ");
        let _ = io::stdout().flush();
        pump(gilrs);
        let pad = gilrs.gamepad(id);
        let calm_axes = max_axis_delta(&pad, baseline).1 <= NEUTRAL_EPSILON;
        let calm_buttons = BUTTON_TABLE.iter().all(|&b| !pad.is_pressed(b));
        if calm_axes && calm_buttons {
            break;
        }
        sleep(NEUTRAL_INTERVAL);
    }
    println!("\r   ✅ Reposo detectado.                ");
}

/// Calibración de reposo: media móvil de 20 muestras por eje (fidelidad al
/// algoritmo del legacy: `baseline = (baseline + val) / 2`).
fn get_baseline(gilrs: &mut Gilrs, id: GamepadId) -> BTreeMap<u32, f32> {
    println!("\n⚖️  CALIBRANDO SENSORES (NO TOQUES NADA)...");
    let mut baseline: BTreeMap<u32, f32> = BTreeMap::new();
    for _ in 0..CALIBRATION_SAMPLES {
        pump(gilrs);
        let pad = gilrs.gamepad(id);
        for (i, &axis) in AXIS_TABLE.iter().enumerate() {
            let val = pad.value(axis);
            let entry = baseline.entry(i as u32).or_insert(val);
            *entry = (*entry + val) / 2.0;
        }
        sleep(SAMPLE_INTERVAL);
    }
    println!("✅ Calibración terminada. Valores de reposo detectados:");
    for (code, val) in &baseline {
        if val.abs() > 0.1 {
            println!("   - Eje {} descansa en {:.2} (probable gatillo)", code, val);
        }
    }
    println!("{}", "-".repeat(50));
    baseline
}

/// Captura un botón: pide el target, exige mantener el MISMO botón pulsado
/// HOLD_TIME seguidos (soltarlo o cambiar de botón reinicia, como el legacy).
fn capture_button(
    gilrs: &mut Gilrs,
    id: GamepadId,
    baseline: &BTreeMap<u32, f32>,
    target: &str,
) -> u32 {
    wait_for_neutral(gilrs, id, baseline);
    println!("👉 MANTÉN PULSADO: [ {} ]", target.to_uppercase());
    let mut candidate: Option<usize> = None;
    let mut held_since: Option<Instant> = None;
    loop {
        pump(gilrs);
        let pad = gilrs.gamepad(id);
        match (first_pressed(&pad), candidate) {
            (Some(p), Some(c)) if p == c => {
                if held_since.map_or(false, |t| t.elapsed() >= HOLD_TIME) {
                    println!("   ✅ Confirmado: botón {} ({:?})", c, BUTTON_TABLE[c]);
                    return c as u32;
                }
            }
            (Some(p), None) => {
                candidate = Some(p);
                held_since = Some(Instant::now());
            }
            _ => {
                candidate = None;
                held_since = None;
            }
        }
        sleep(POLL_INTERVAL);
    }
}

/// Captura un eje: el eje con mayor desviación sobre la línea base debe superar
/// DELTA_THRESHOLD y mantenerse como máximo HOLD_TIME (cambiar de eje reinicia).
fn capture_axis(
    gilrs: &mut Gilrs,
    id: GamepadId,
    baseline: &BTreeMap<u32, f32>,
    target: &str,
) -> u32 {
    wait_for_neutral(gilrs, id, baseline);
    println!("👉 MUEVE/APRIETA: [ {} ]", target.to_uppercase());
    let mut candidate: Option<usize> = None;
    let mut held_since: Option<Instant> = None;
    loop {
        pump(gilrs);
        let pad = gilrs.gamepad(id);
        let (best, delta) = max_axis_delta(&pad, baseline);
        if delta > DELTA_THRESHOLD {
            match (candidate, best) {
                (Some(c), b) if c == b => {
                    if held_since.map_or(false, |t| t.elapsed() >= HOLD_TIME) {
                        println!("   ✅ Confirmado: eje {} ({:?})", b, AXIS_TABLE[b]);
                        return b as u32;
                    }
                }
                (None, b) => {
                    candidate = Some(b);
                    held_since = Some(Instant::now());
                }
                _ => {
                    candidate = None;
                    held_since = None;
                }
            }
        } else {
            candidate = None;
            held_since = None;
        }
        sleep(POLL_INTERVAL);
    }
}

/// Captura un gatillo. Hay dos canales posibles según el hardware:
/// - Analógico: eje conocido de gilrs (LeftZ/RightZ), como en mandos con
///   gatillo analógico estándar.
/// - Digital: botón de gatillo (LeftTrigger2/RightTrigger2) con valor 0..1,
///   el mismo del que el daemon alimenta `lt`/`rt`. Es el único canal visible
///   en mandos como el DragonRise KROM, cuyo eje analógico (ABS_BRAKE) queda
///   como Axis::Unknown para gilrs y por tanto invisible al polling de ejes
///   (lo que dejaba el wizard colgado en TRIGGER_LEFT).
/// Gana el primer canal que supere DELTA_THRESHOLD y se sostenga HOLD_TIME;
/// el canal digital se serializa como "botón-como-eje" (BUTTON_TABLE index +
/// BUTTON_AS_AXIS_OFFSET) para que el consumidor (#6) sepa leerlo del botón.
fn capture_trigger(
    gilrs: &mut Gilrs,
    id: GamepadId,
    baseline: &mut BTreeMap<u32, f32>,
    target: &str,
) -> u32 {
    /// Canal por el que se está confirmando el gatillo.
    #[derive(Clone, Copy, PartialEq)]
    enum TriggerChannel {
        Axis(usize),
        Button(usize),
    }

    wait_for_neutral(gilrs, id, baseline);
    println!("👉 MUEVE/APRIETA A FONDO: [ {} ]", target.to_uppercase());
    let button = if target == "trigger_left" {
        Button::LeftTrigger2
    } else {
        Button::RightTrigger2
    };
    let button_idx = BUTTON_TABLE
        .iter()
        .position(|&b| b == button)
        .expect("gatillo presente en BUTTON_TABLE");
    let mut candidate: Option<TriggerChannel> = None;
    let mut held_since: Option<Instant> = None;
    loop {
        pump(gilrs);
        let pad = gilrs.gamepad(id);
        let (best_axis, axis_delta) = max_axis_delta(&pad, baseline);
        let button_delta = pad
            .button_data(button)
            .map(|d| d.value())
            .unwrap_or(0.0);
        // Gana el canal con mayor desviación (empate: el analógico, que
        // preserva la graduación). Cambiar de canal reinicia la cuenta.
        let winner = if axis_delta > DELTA_THRESHOLD && axis_delta >= button_delta {
            Some(TriggerChannel::Axis(best_axis))
        } else if button_delta > DELTA_THRESHOLD {
            Some(TriggerChannel::Button(button_idx))
        } else {
            None
        };
        match (candidate, winner) {
            (None, Some(w)) => {
                candidate = Some(w);
                held_since = Some(Instant::now());
            }
            (Some(c), Some(w)) if c == w => {
                if held_since.map_or(false, |t| t.elapsed() >= HOLD_TIME) {
                    return match c {
                        TriggerChannel::Axis(i) => {
                            println!("   ✅ Confirmado: eje {} ({:?})", i, AXIS_TABLE[i]);
                            i as u32
                        }
                        TriggerChannel::Button(i) => {
                            let code = BUTTON_AS_AXIS_OFFSET + i as u32;
                            println!(
                                "   ✅ Confirmado: botón de gatillo {} ({:?}) — canal digital, ID {}",
                                i,
                                BUTTON_TABLE[i],
                                code
                            );
                            // En reposo el botón vale 0: baseline explícita 0
                            // para que el consumidor (#6) aplique la misma
                            // lógica de deadzone que a los ejes.
                            baseline.insert(code, 0.0);
                            code
                        }
                    };
                }
            }
            _ => {
                candidate = None;
                held_since = None;
            }
        }
        sleep(POLL_INTERVAL);
    }
}

/// Captura el D-Pad. gilrs no tiene "hats" como pygame: el dpad aparece como
/// botones (DPadUp..) o como ejes (DPadX/DPadY). Aceptamos cualquiera de las
/// dos vías para "arriba" y fijamos el hat 0 (solo existe un dpad por mando).
fn capture_dpad(gilrs: &mut Gilrs, id: GamepadId, baseline: &BTreeMap<u32, f32>) -> u32 {
    wait_for_neutral(gilrs, id, baseline);
    println!("👉 PULSA: [ D-PAD ARRIBA ]");
    loop {
        pump(gilrs);
        let pad = gilrs.gamepad(id);
        if pad.value(Axis::DPadY) > 0.9 || pad.is_pressed(Button::DPadUp) {
            println!("   ✅ Confirmado: dpad (hat 0)");
            return 0;
        }
        sleep(POLL_INTERVAL);
    }
}

fn main() {
    // --- Args: --out <ruta> (default: controller_config.json), --gamepad <idx> (default: 0) ---
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out_path = String::from("controller_config.json");
    let mut gamepad_idx = 0usize;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" if i + 1 < args.len() => {
                out_path = args[i + 1].clone();
                i += 2;
            }
            "--gamepad" if i + 1 < args.len() => {
                gamepad_idx = args[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            _ => i += 1,
        }
    }

    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("❌ No se pudo inicializar el sistema de entrada: {}", e);
            std::process::exit(1);
        }
    };

    // --- Selección de mando ---
    let pads: Vec<GamepadId> = gilrs.gamepads().map(|(id, _)| id).collect();
    if pads.is_empty() {
        eprintln!("❌ Sin mando.");
        std::process::exit(1);
    }
    println!("🎮 Mandos detectados:");
    for (n, (_id, pad)) in gilrs.gamepads().enumerate() {
        println!("   [{}] {} [{}]", n, pad.name(), uuid_to_string(pad.uuid()));
    }
    let id = pads[gamepad_idx.min(pads.len() - 1)];
    if gamepad_idx >= pads.len() {
        println!(
            "⚠️ Índice --gamepad {} fuera de rango, usando el primero.",
            gamepad_idx
        );
    }
    println!(
        "🔬 Scientific Mapper v0.2 — calibrando: {}",
        gilrs.gamepad(id).name()
    );

    // --- Wizard (mismo flujo que el legacy v0.1) ---
    let mut baseline = get_baseline(&mut gilrs, id);

    let mut buttons = BTreeMap::new();
    for target in BUTTON_TARGETS {
        buttons.insert(
            (*target).to_string(),
            capture_button(&mut gilrs, id, &baseline, target),
        );
    }

    let mut axes = BTreeMap::new();
    for target in AXIS_TARGETS {
        // Los gatillos aceptan doble canal (eje analógico o botón digital
        // según el hardware); el resto de ejes, captura analógica pura.
        let code = if *target == "trigger_left" || *target == "trigger_right" {
            capture_trigger(&mut gilrs, id, &mut baseline, target)
        } else {
            capture_axis(&mut gilrs, id, &baseline, target)
        };
        axes.insert((*target).to_string(), code);
    }

    let mut hats = BTreeMap::new();
    hats.insert("dpad".to_string(), capture_dpad(&mut gilrs, id, &baseline));

    // --- Serialización (schema ADR-002) ---
    let profile = ControllerProfile {
        name: gilrs.gamepad(id).name().to_string(),
        guid: uuid_to_string(gilrs.gamepad(id).uuid()),
        buttons,
        axes,
        hats,
        baseline: baseline
            .iter()
            .map(|(code, val)| (code.to_string(), *val))
            .collect(),
    };

    let json = serde_json::to_string_pretty(&profile).expect("serializar el perfil");
    println!("\n💾 JSON Generado con éxito:");
    println!("{}", json);
    std::fs::write(&out_path, &json).expect("escribir controller_config.json");
    println!("✅ Perfil guardado en: {}", out_path);
}
