//! Dynamic Input Router "The Shim" (nexusController #8).
//!
//! Sustituye los checks hardcodeados del input loop por un pipeline data-driven:
//! cada `RawEvent` (ID de hardware + valor) se enruta a través del
//! `RuntimeMapping` cargado del perfil (#6) para actualizar un `InputState`
//! estricto. Incluye normalización runtime de ejes (deadzone + baseline anti-drift).

use gilrs::{Axis, Button, EventType};
use serde::Serialize;
use std::collections::HashMap;

use crate::codes::{axis_code, axis_from_code, button_as_axis_code, button_code, button_from_code, split_axis_code};
use crate::profile::{RuntimeMapping, VirtualTarget};

/// Deadzone por defecto para ejes analógicos (se puede overridear por perfil).
pub const DEFAULT_DEADZONE: f32 = 0.12;

/// Estado de entrada estandarizado (el "Output Protocol" estricto del issue #8).
/// Reemplaza a los structs `Buttons`/`Axes` hardcodeados del main loop.
#[derive(Clone, Debug, Default, Serialize)]
pub struct InputState {
    // --- Botones (dialecto XInput) ---
    pub face_bottom: bool,
    pub face_right: bool,
    pub face_left: bool,
    pub face_top: bool,
    pub shoulder_left: bool,
    pub shoulder_right: bool,
    pub select: bool,
    pub start: bool,
    pub thumb_l: bool,
    pub thumb_r: bool,
    pub dpad_up: bool,
    pub dpad_down: bool,
    pub dpad_left: bool,
    pub dpad_right: bool,
    // --- Ejes ---
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    pub lt: f32,
    pub rt: f32,
    // --- Slots de expansión Aux (botones como 0.0/1.0, ejes como f32) ---
    #[serde(skip_serializing_if = "HashMap::is_empty", default)]
    pub aux: HashMap<String, f32>,
}

/// Evento raw abstraído del hardware: un código numérico (tabla canónica ADR-002)
/// más un valor (1.0/0.0 para botones, -1..1 para ejes).
#[derive(Clone, Debug, PartialEq)]
pub struct RawEvent {
    pub code: u32,
    pub value: f32,
    pub is_button: bool,
}

/// Conversión pura botón -> RawEvent (testable sin gilrs::ev::Code).
fn button_event(button: Button, value: f32) -> Option<RawEvent> {
    button_code(button).map(|code| RawEvent { code, value, is_button: true })
}

/// Conversión pura eje -> RawEvent (testable sin gilrs::ev::Code).
fn axis_event(axis: Axis, value: f32) -> Option<RawEvent> {
    axis_code(axis).map(|code| RawEvent { code, value, is_button: false })
}

impl RawEvent {
    /// Convierte un `gilrs::EventType` en un `RawEvent` usando el espacio de
    /// códigos canónico. Devuelve `None` para eventos que no son de entrada
    /// (Connected/Disconnected se gestionan aparte).
    ///
    /// Nota: gilrs 0.10`s `ev::Code` tiene campos privados y no se puede
    /// construir a mano, así que los tests unitarios prueban `button_event`/
    /// `axis_event` directamente; este método solo hace el match y delega.
    pub fn from_gilrs(event: &EventType) -> Option<RawEvent> {
        match event {
            EventType::ButtonPressed(button, _) => button_event(*button, 1.0),
            EventType::ButtonReleased(button, _) => button_event(*button, 0.0),
            EventType::ButtonChanged(button, value, _) => {
                // Los gatillos analógicos (LeftTrigger2/RightTrigger2) llegan aquí
                // como ButtonChanged con value en 0..1. Los tratamos como eje si
                // el perfil los mapea como button-as-axis; si no, como botón digital.
                button_event(*button, *value)
            }
            EventType::AxisChanged(axis, value, _) => axis_event(*axis, *value),
            _ => None,
        }
    }

    /// Variante para gatillos que el hardware reporta como botón analógico
    /// (button-as-axis, ADR-002): el código viaja con el offset 100.
    pub fn button_as_axis(button: Button, value: f32) -> Option<RawEvent> {
        button_as_axis_code(button).map(|code| RawEvent { code, value, is_button: false })
    }
}

/// Normalización de eje con deadzone y baseline anti-drift.
///
/// - Si `|value - baseline| <= deadzone` → 0.0
/// - Si no, reescala linealmente el tramo fuera de la deadzone a [-1, 1].
pub fn normalize_axis(value: f32, baseline: f32, deadzone: f32) -> f32 {
    let delta = value - baseline;
    let abs = delta.abs();
    if abs <= deadzone {
        0.0
    } else {
        let sign = if delta >= 0.0 { 1.0 } else { -1.0 };
        let range = 1.0 - deadzone;
        let scaled = (abs - deadzone) / range;
        sign * scaled.min(1.0)
    }
}

impl InputState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enruta un `RawEvent` a través del `RuntimeMapping` y actualiza el estado.
    /// Devuelve `true` si el evento produjo un cambio (útil para logging).
    pub fn update(&mut self, event: &RawEvent, mapping: &RuntimeMapping) -> bool {
        if event.is_button {
            if let Some(target) = mapping.buttons.get(&event.code) {
                return self.apply_button(target, event.value > 0.5);
            }
            // DPad como botones digitales: gilrs reporta el hat como 4 botones
            // (DPadUp/Down/Left/Right). Si el perfil declara un hat, se enrutan
            // a los campos dpad_* aunque no estén en el mapa de botones.
            if !mapping.hats.is_empty() {
                if let Some(btn) = button_from_code(event.code) {
                    if let Some(changed) = self.apply_dpad_button(btn, event.value > 0.5) {
                        return changed;
                    }
                }
            }
            // ¿Será un botón-como-eje (gatillo analógico)?
            if let Some((true, btn_code)) = split_axis_code(event.code) {
                // Reconstruimos el código original del mapa axes
                let axis_code = event.code; // ya tiene el offset
                if let Some(target) = mapping.axes.get(&axis_code) {
                    return self.apply_axis(target, event.value, mapping, axis_code);
                }
                let _ = btn_code;
            }
            return false;
        } else {
            if let Some(target) = mapping.axes.get(&event.code) {
                return self.apply_axis(target, event.value, mapping, event.code);
            }
            // DPad como ejes (DPadX/DPadY): solo si el perfil declara hat.
            if !mapping.hats.is_empty() {
                if let Some(axis) = axis_from_code(event.code) {
                    if matches!(axis, Axis::DPadX | Axis::DPadY) {
                        if let Some(target) = mapping.hats.get(&0) {
                            return self.apply_hat(target, event.value, axis);
                        }
                    }
                }
            }
            // ¿Hat genérico?
            if let Some(target) = mapping.hats.get(&event.code) {
                if let Some(axis) = axis_from_code(event.code) {
                    return self.apply_hat(target, event.value, axis);
                }
            }
            return false;
        }
    }

    /// Botones DPad* de gilrs → campos dpad_*. Devuelve None si no es botón de dpad.
    fn apply_dpad_button(&mut self, button: Button, pressed: bool) -> Option<bool> {
        let slot = match button {
            Button::DPadUp => &mut self.dpad_up,
            Button::DPadDown => &mut self.dpad_down,
            Button::DPadLeft => &mut self.dpad_left,
            Button::DPadRight => &mut self.dpad_right,
            _ => return None,
        };
        if *slot != pressed {
            *slot = pressed;
            Some(true)
        } else {
            Some(false)
        }
    }

    fn apply_button(&mut self, target: &VirtualTarget, pressed: bool) -> bool {
        let slot = match target {
            VirtualTarget::FaceBottom => Some(&mut self.face_bottom as *mut bool),
            VirtualTarget::FaceRight => Some(&mut self.face_right as *mut bool),
            VirtualTarget::FaceLeft => Some(&mut self.face_left as *mut bool),
            VirtualTarget::FaceTop => Some(&mut self.face_top as *mut bool),
            VirtualTarget::ShoulderLeft => Some(&mut self.shoulder_left as *mut bool),
            VirtualTarget::ShoulderRight => Some(&mut self.shoulder_right as *mut bool),
            VirtualTarget::Select => Some(&mut self.select as *mut bool),
            VirtualTarget::Start => Some(&mut self.start as *mut bool),
            VirtualTarget::ThumbL => Some(&mut self.thumb_l as *mut bool),
            VirtualTarget::ThumbR => Some(&mut self.thumb_r as *mut bool),
            VirtualTarget::DPad => {
                // DPad como botón individual no tiene sentido; ignorar
                return false;
            }
            VirtualTarget::Aux(name) => {
                let v = if pressed { 1.0 } else { 0.0 };
                let old = self.aux.insert(name.clone(), v);
                return old.map(|o| (o > 0.5) != pressed).unwrap_or(true);
            }
            _ => return false, // targets de eje en mapa de botones: ignorar
        };
        if let Some(ptr) = slot {
            // SAFETY: los punteros vienen de campos propios de self, uno por match.
            let slot_ref = unsafe { &mut *ptr };
            if *slot_ref != pressed {
                *slot_ref = pressed;
                return true;
            }
        }
        false
    }

    fn apply_axis(&mut self, target: &VirtualTarget, value: f32, mapping: &RuntimeMapping, code: u32) -> bool {
        let baseline = mapping.baseline.get(&code).copied().unwrap_or(0.0);
        let normalized = normalize_axis(value, baseline, DEFAULT_DEADZONE);
        match target {
            VirtualTarget::AxisLeftX => { if (self.lx - normalized).abs() > f32::EPSILON { self.lx = normalized; return true; } }
            VirtualTarget::AxisLeftY => { if (self.ly - normalized).abs() > f32::EPSILON { self.ly = normalized; return true; } }
            VirtualTarget::AxisRightX => { if (self.rx - normalized).abs() > f32::EPSILON { self.rx = normalized; return true; } }
            VirtualTarget::AxisRightY => { if (self.ry - normalized).abs() > f32::EPSILON { self.ry = normalized; return true; } }
            VirtualTarget::TriggerLeft => { if (self.lt - normalized).abs() > f32::EPSILON { self.lt = normalized; return true; } }
            VirtualTarget::TriggerRight => { if (self.rt - normalized).abs() > f32::EPSILON { self.rt = normalized; return true; } }
            VirtualTarget::Aux(name) => {
                let old = self.aux.insert(name.clone(), normalized);
                return old.map(|o| (o - normalized).abs() > f32::EPSILON).unwrap_or(true);
            }
            _ => return false,
        }
        false
    }

    /// Hat como ejes: DPadX (-1 izquierda, +1 derecha), DPadY (+1 arriba, -1 abajo).
    fn apply_hat(&mut self, target: &VirtualTarget, value: f32, axis: Axis) -> bool {
        if !matches!(target, VirtualTarget::DPad) {
            return false;
        }
        let mut changed = false;
        match axis {
            Axis::DPadX => {
                let left = value < -0.5;
                let right = value > 0.5;
                if self.dpad_left != left { self.dpad_left = left; changed = true; }
                if self.dpad_right != right { self.dpad_right = right; changed = true; }
            }
            Axis::DPadY => {
                let up = value > 0.5;
                let down = value < -0.5;
                if self.dpad_up != up { self.dpad_up = up; changed = true; }
                if self.dpad_down != down { self.dpad_down = down; changed = true; }
            }
            _ => return false,
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ControllerProfile;

    fn sample_mapping() -> RuntimeMapping {
        let json = r#"{
            "name": "Test Pad",
            "guid": "abcd",
            "buttons": { "face_bottom": 0, "start": 11, "paddle_left": 10 },
            "axes": {
                "left_stick_x": 0,
                "left_stick_y": 1,
                "trigger_left": 107
            },
            "hats": { "dpad": 0 },
            "baseline": { "0": 0.05, "1": 0.0, "107": 0.0 }
        }"#;
        let profile: ControllerProfile = serde_json::from_str(json).unwrap();
        profile.into_runtime_mapping().unwrap()
    }

    #[test]
    fn button_press_routes_to_correct_field() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        // face_bottom = botón código 0, pressed
        let ev = RawEvent { code: 0, value: 1.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert!(state.face_bottom);
        // release
        let ev = RawEvent { code: 0, value: 0.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert!(!state.face_bottom);
    }

    #[test]
    fn start_button_routes() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        let ev = RawEvent { code: 11, value: 1.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert!(state.start);
    }

    #[test]
    fn aux_button_goes_to_aux_map() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        let ev = RawEvent { code: 10, value: 1.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert_eq!(state.aux.get("paddle_left"), Some(&1.0));
    }

    #[test]
    fn axis_normalization_applies_deadzone_and_baseline() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        // left_stick_x = eje código 0, baseline 0.05, deadzone 0.12
        // valor 0.10: delta = 0.05, abs <= 0.12 → 0.0
        let ev = RawEvent { code: 0, value: 0.10, is_button: false };
        state.update(&ev, &mapping);
        assert_eq!(state.lx, 0.0);
        // valor 0.50: delta = 0.45, abs > 0.12 → sign * (0.45-0.12)/(1-0.12) = 0.375
        let ev = RawEvent { code: 0, value: 0.50, is_button: false };
        state.update(&ev, &mapping);
        assert!((state.lx - 0.375).abs() < 0.001);
        // valor -0.80: delta = -0.85 → -(0.85-0.12)/0.88 = -0.8295...
        let ev = RawEvent { code: 0, value: -0.80, is_button: false };
        state.update(&ev, &mapping);
        assert!(state.lx < -0.8 && state.lx > -0.85);
    }

    #[test]
    fn button_as_axis_trigger_routes_to_trigger_left() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        // trigger_left mapeado como 107 (button-as-axis: LeftTrigger2 + 100)
        let ev = RawEvent { code: 107, value: 0.8, is_button: false };
        assert!(state.update(&ev, &mapping));
        assert!(state.lt > 0.7);
    }

    #[test]
    fn normalize_axis_basic() {
        assert_eq!(normalize_axis(0.05, 0.0, 0.12), 0.0);
        assert_eq!(normalize_axis(0.12, 0.0, 0.12), 0.0);
        assert!((normalize_axis(1.0, 0.0, 0.12) - 1.0).abs() < f32::EPSILON);
        assert!((normalize_axis(-1.0, 0.0, 0.12) + 1.0).abs() < f32::EPSILON);
        // con baseline
        assert_eq!(normalize_axis(0.10, 0.05, 0.12), 0.0);
        let v = normalize_axis(0.50, 0.05, 0.12);
        assert!((v - 0.375).abs() < 0.001);
    }

    #[test]
    fn unknown_code_is_ignored() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        let ev = RawEvent { code: 999, value: 1.0, is_button: true };
        assert!(!state.update(&ev, &mapping));
    }

    // gilrs 0.10::ev::Code no se puede construir a mano (campos privados):
    // se testean los helpers puros que usa from_gilrs al hacer el match.
    #[test]
    fn button_event_maps_to_canonical_code() {
        let ev = button_event(Button::South, 1.0);
        assert_eq!(ev, Some(RawEvent { code: 0, value: 1.0, is_button: true }));
        let ev = button_event(Button::South, 0.0);
        assert_eq!(ev, Some(RawEvent { code: 0, value: 0.0, is_button: true }));
    }

    #[test]
    fn axis_event_maps_to_canonical_code() {
        let ev = axis_event(Axis::LeftStickX, 0.5);
        assert_eq!(ev, Some(RawEvent { code: 0, value: 0.5, is_button: false }));
    }

    #[test]
    fn from_gilrs_ignores_non_input_events() {
        // Connected/Disconnected no llevan Code y deben devolver None
        assert_eq!(RawEvent::from_gilrs(&EventType::Connected), None);
        assert_eq!(RawEvent::from_gilrs(&EventType::Disconnected), None);
    }

    #[test]
    fn dpad_buttons_route_when_hat_declared() {
        let mapping = sample_mapping(); // declara hats: {"dpad": 0}
        let mut state = InputState::new();
        // DPadUp = botón código 15 en BUTTON_TABLE
        let ev = RawEvent { code: 15, value: 1.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert!(state.dpad_up);
        let ev = RawEvent { code: 15, value: 0.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert!(!state.dpad_up);
        // DPadLeft = 17
        let ev = RawEvent { code: 17, value: 1.0, is_button: true };
        assert!(state.update(&ev, &mapping));
        assert!(state.dpad_left);
    }

    #[test]
    fn dpad_buttons_ignored_without_hat() {
        let json = r#"{"name":"x","guid":"","buttons":{"face_bottom":0},"axes":{},"hats":{},"baseline":{}}"#;
        let profile: ControllerProfile = serde_json::from_str(json).unwrap();
        let mapping = profile.into_runtime_mapping().unwrap();
        let mut state = InputState::new();
        let ev = RawEvent { code: 15, value: 1.0, is_button: true };
        assert!(!state.update(&ev, &mapping));
        assert!(!state.dpad_up);
    }

    #[test]
    fn dpad_axes_route_when_hat_declared() {
        let mapping = sample_mapping();
        let mut state = InputState::new();
        // DPadX = eje código 6; +1 = derecha
        let ev = RawEvent { code: 6, value: 1.0, is_button: false };
        assert!(state.update(&ev, &mapping));
        assert!(state.dpad_right);
        assert!(!state.dpad_left);
        // DPadY = eje código 7; +1 = arriba
        let ev = RawEvent { code: 7, value: 1.0, is_button: false };
        assert!(state.update(&ev, &mapping));
        assert!(state.dpad_up);
        assert!(!state.dpad_down);
    }
}
