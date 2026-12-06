use gilrs::{Gilrs, Event, EventType, Button, Axis, GilrsBuilder, GamepadId};
use log::{info, warn, error, debug};
use serde::Serialize;
use std::collections::HashMap;
use std::{thread, time::Duration};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio::sync::broadcast;
use futures_util::{SinkExt, StreamExt};

use nexuscontroller::codes::uuid_to_string;
use nexuscontroller::profile::{self, RuntimeMapping, VirtualTarget};
use nexuscontroller::router::{InputState, RawEvent};

// --- 1. DTOs (Protocolo JSON) ---

#[derive(Serialize, Clone, Debug)]
struct ControllerState {
    id: usize,
    connected: bool,
    name: String,
    guid: String,
    buttons: Buttons,
    axes: Axes,
}

#[derive(Serialize, Clone, Debug, Default)]
struct Buttons {
    south: bool, // A
    east: bool,  // B
    west: bool,  // X
    north: bool, // Y
    lb: bool,
    rb: bool,
    l3: bool,
    r3: bool,
    start: bool,
    select: bool,
    d_up: bool,
    d_down: bool,
    d_left: bool,
    d_right: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
struct Axes {
    lx: f32, ly: f32,
    rx: f32, ry: f32,
    lt: f32, rt: f32,
}

impl From<&InputState> for Buttons {
    fn from(s: &InputState) -> Self {
        Buttons {
            south: s.face_bottom,
            east: s.face_right,
            west: s.face_left,
            north: s.face_top,
            lb: s.shoulder_left,
            rb: s.shoulder_right,
            l3: s.thumb_l,
            r3: s.thumb_r,
            start: s.start,
            select: s.select,
            d_up: s.dpad_up,
            d_down: s.dpad_down,
            d_left: s.dpad_left,
            d_right: s.dpad_right,
        }
    }
}

impl From<&InputState> for Axes {
    fn from(s: &InputState) -> Self {
        Axes {
            lx: s.lx, ly: s.ly,
            rx: s.rx, ry: s.ry,
            lt: s.lt, rt: s.rt,
        }
    }
}

/// Itera un RuntimeMapping de forma determinista (por código ascendente),
/// para que el resumen del lookup en el log sea legible y comparable.
fn sorted_entries(
    map: &std::collections::HashMap<u32, VirtualTarget>,
) -> Vec<(u32, &VirtualTarget)> {
    let mut entries: Vec<(u32, &VirtualTarget)> =
        map.iter().map(|(code, target)| (*code, target)).collect();
    entries.sort_by_key(|(code, _)| *code);
    entries
}

// --- 2. MAIN DAEMON ---

#[tokio::main]
async fn main() {
    // Configura el log para ver DEBUG si el usuario lo pide, sino INFO
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    info!("🦀 Nexus Core v0.5.0 - Dynamic Input Router (#8)");

    let (tx, _rx) = broadcast::channel::<String>(100);
    let tx_server = tx.clone();

    // SERVER TASK
    tokio::spawn(async move {
        let addr = "0.0.0.0:8765";
        let listener = match TcpListener::bind(addr).await {
            Ok(l) => { info!("📡 WS Server listening on ws://{}", addr); l },
            Err(e) => { error!("❌ Bind Error: {}", e); return; }
        };
        
        while let Ok((stream, _)) = listener.accept().await {
            let addr = stream.peer_addr().unwrap();
            info!("👋 New Client: {}", addr);
            let mut rx = tx_server.subscribe();
            
            tokio::spawn(async move {
                if let Ok(mut ws) = accept_async(stream).await {
                    loop {
                        tokio::select! {
                            Ok(msg) = rx.recv() => {
                                if ws.send(tokio_tungstenite::tungstenite::Message::Text(msg)).await.is_err() { break; }
                            }
                            _ = ws.next() => {}
                        }
                    }
                    info!("👋 Client Disconnected: {}", addr);
                }
            });
        }
    });

    // INPUT LOOP
    let mut gilrs = match Gilrs::new() {
        Ok(g) => { 
            info!("✅ Input System Online");
            for (_id, gamepad) in g.gamepads() {
                info!("🎮 Detected: {} [{}]", gamepad.name(), uuid_to_string(gamepad.uuid()));
            }
            g 
        },
        Err(e) => { error!("❌ Critical: {}", e); return; }
    };

    // --- PERFILES (ADR-002 / #6): carga e inversión del controller_config.json ---
    let (config_path, explicit) = match std::env::var("NEXUS_CONFIG") {
        Ok(p) => (p, true),
        Err(_) => ("controller_config.json".to_string(), false),
    };
    let mapping: Option<RuntimeMapping> = if explicit || std::path::Path::new(&config_path).exists() {
        match profile::load_profile(&config_path) {
            Ok(m) => {
                info!("📂 Perfil cargado: {} [{}]", m.name, m.guid);
                for (code, target) in sorted_entries(&m.buttons) {
                    info!("🗺️  Mapped Hardware Button {} to {:?}", code, target);
                }
                for (code, target) in sorted_entries(&m.axes) {
                    info!("🗺️  Mapped Hardware Axis {} to {:?}", code, target);
                }
                for (code, target) in sorted_entries(&m.hats) {
                    info!("🗺️  Mapped Hardware Hat {} to {:?}", code, target);
                }
                info!("⚖️  Baseline de reposo: {} ejes calibrados", m.baseline.len());
                Some(m)
            }
            Err(e) if explicit => {
                error!("❌ Perfil {}: {:#}", config_path, e);
                return;
            }
            Err(e) => {
                warn!("⚠️ Perfil {} ilegible ({:#}); continuando en modo directo", config_path, e);
                None
            }
        }
    } else {
        info!("📂 Sin perfil: modo directo (gilrs → DTO sin remapear)");
        None
    };

    // Estado por mando: en modo router, cada gamepad tiene su InputState.
    let mut states: HashMap<GamepadId, InputState> = HashMap::new();

    loop {
        while let Some(Event { id, event, .. }) = gilrs.next_event() {
            let pad = gilrs.gamepad(id);
            
            let should_send = matches!(event, 
                EventType::ButtonPressed(..) | EventType::ButtonReleased(..) |
                EventType::AxisChanged(..) | EventType::ButtonChanged(..) |
                EventType::Connected | EventType::Disconnected
            );

            if !should_send { continue; }

            let state = if let Some(ref map) = mapping {
                // --- MODO ROUTER (nexusController #8) ---
                let input_state = states.entry(id).or_insert_with(InputState::new);
                
                // Procesar el evento a través del router
                match event {
                    EventType::ButtonChanged(btn, val, _) => {
                        // Los gatillos analógicos (LeftTrigger2/RightTrigger2) pueden
                        // venir como ButtonChanged: probar primero como button-as-axis
                        if let Some(raw) = RawEvent::button_as_axis(btn, val) {
                            if map.axes.contains_key(&raw.code) {
                                input_state.update(&raw, map);
                            } else if let Some(raw_btn) = RawEvent::from_gilrs(&event) {
                                input_state.update(&raw_btn, map);
                            }
                        } else if let Some(raw) = RawEvent::from_gilrs(&event) {
                            input_state.update(&raw, map);
                        }
                    }
                    _ => {
                        if let Some(raw) = RawEvent::from_gilrs(&event) {
                            input_state.update(&raw, map);
                        }
                    }
                }
                
                ControllerState {
                    id: id.into(),
                    connected: event != EventType::Disconnected,
                    name: pad.name().to_string(),
                    guid: uuid_to_string(pad.uuid()),
                    buttons: input_state.into(),
                    axes: input_state.into(),
                }
            } else {
                // --- MODO DIRECTO (sin perfil, backwards-compatible) ---
                ControllerState {
                    id: id.into(),
                    connected: event != EventType::Disconnected,
                    name: pad.name().to_string(),
                    guid: uuid_to_string(pad.uuid()), 
                    buttons: Buttons {
                        south: pad.is_pressed(Button::South),
                        east: pad.is_pressed(Button::East),
                        west: pad.is_pressed(Button::West),
                        north: pad.is_pressed(Button::North),
                        lb: pad.is_pressed(Button::LeftTrigger),
                        rb: pad.is_pressed(Button::RightTrigger),
                        l3: pad.is_pressed(Button::LeftThumb),
                        r3: pad.is_pressed(Button::RightThumb),
                        start: pad.is_pressed(Button::Start),
                        select: pad.is_pressed(Button::Select),
                        d_up: pad.is_pressed(Button::DPadUp),
                        d_down: pad.is_pressed(Button::DPadDown),
                        d_left: pad.is_pressed(Button::DPadLeft),
                        d_right: pad.is_pressed(Button::DPadRight),
                    },
                    axes: Axes {
                        lx: pad.value(Axis::LeftStickX),
                        ly: pad.value(Axis::LeftStickY),
                        rx: pad.value(Axis::RightStickX),
                        ry: pad.value(Axis::RightStickY),
                        lt: pad.button_data(Button::LeftTrigger2).map(|d| d.value()).unwrap_or(0.0),
                        rt: pad.button_data(Button::RightTrigger2).map(|d| d.value()).unwrap_or(0.0),
                    }
                }
            };

            debug!("⚡ OUT [ID {}]: A={} LX={:.2}", state.id, state.buttons.south, state.axes.lx);

            if let Ok(json) = serde_json::to_string(&state) {
                let _ = tx.send(json);
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
}
