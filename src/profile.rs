//! Perfil de mando y lookup invertido (nexusController #6).
//!
//! El `controller_config.json` que emite el Scientific Mapper (#7) es amistoso
//! para humanos: Nombre semántico -> ID de hardware. El input loop necesita lo
//! contrario: dado el ID que llega por gilrs, saber a qué target virtual se
//! enruta, en O(1) y sin checks de IDs hardcodeados. Este módulo carga y valida
//! el perfil al arrancar y construye ese `RuntimeMapping`.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

/// Target virtual al que se enruta una entrada de hardware. Cubre el dialecto
/// XInput del DTO del daemon más slots de expansión: cualquier clave semántica
/// no estándar del perfil acaba en `Aux(nombre)` en vez de reventar el parseo.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum VirtualTarget {
    // Botones
    FaceBottom,
    FaceRight,
    FaceLeft,
    FaceTop,
    ShoulderLeft,
    ShoulderRight,
    Select,
    Start,
    ThumbL,
    ThumbR,
    // Ejes
    AxisLeftX,
    AxisLeftY,
    AxisRightX,
    AxisRightY,
    TriggerLeft,
    TriggerRight,
    // Hats
    DPad,
    /// Slot de expansión flexible (p. ej. "paddle_left", "macro1").
    Aux(String),
}

impl VirtualTarget {
    /// Resuelve la clave semántica del JSON al target virtual. Los nombres
    /// estándar son los del wizard; todo lo demás es un slot Aux.
    pub fn from_name(name: &str) -> VirtualTarget {
        match name {
            "face_bottom" => VirtualTarget::FaceBottom,
            "face_right" => VirtualTarget::FaceRight,
            "face_left" => VirtualTarget::FaceLeft,
            "face_top" => VirtualTarget::FaceTop,
            "shoulder_left" => VirtualTarget::ShoulderLeft,
            "shoulder_right" => VirtualTarget::ShoulderRight,
            "select" => VirtualTarget::Select,
            "start" => VirtualTarget::Start,
            "thumbl" => VirtualTarget::ThumbL,
            "thumbr" => VirtualTarget::ThumbR,
            "left_stick_x" => VirtualTarget::AxisLeftX,
            "left_stick_y" => VirtualTarget::AxisLeftY,
            "right_stick_x" => VirtualTarget::AxisRightX,
            "right_stick_y" => VirtualTarget::AxisRightY,
            "trigger_left" => VirtualTarget::TriggerLeft,
            "trigger_right" => VirtualTarget::TriggerRight,
            "dpad" => VirtualTarget::DPad,
            other => VirtualTarget::Aux(other.to_string()),
        }
    }
}

/// Espejo exacto del schema ADR-002 que emite el Scientific Mapper.
#[derive(Debug, Deserialize)]
pub struct ControllerProfile {
    pub name: String,
    pub guid: String,
    #[serde(default)]
    pub buttons: BTreeMap<String, u32>,
    /// IDs de hardware: índice de AXIS_TABLE, o índice de BUTTON_TABLE +
    /// codes::BUTTON_AS_AXIS_OFFSET para gatillos digitales (button-as-axis).
    #[serde(default)]
    pub axes: BTreeMap<String, u32>,
    #[serde(default)]
    pub hats: BTreeMap<String, u32>,
    #[serde(default)]
    pub baseline: BTreeMap<String, f32>,
}

impl ControllerProfile {
    /// Invierte el perfil: Name -> ID pasa a ID -> Target virtual.
    pub fn into_runtime_mapping(self) -> Result<RuntimeMapping> {
        let mut buttons = HashMap::with_capacity(self.buttons.len());
        for (name, code) in &self.buttons {
            buttons.insert(*code, VirtualTarget::from_name(name));
        }
        let mut axes = HashMap::with_capacity(self.axes.len());
        for (name, code) in &self.axes {
            axes.insert(*code, VirtualTarget::from_name(name));
        }
        let mut hats = HashMap::with_capacity(self.hats.len());
        for (name, code) in &self.hats {
            hats.insert(*code, VirtualTarget::from_name(name));
        }
        let mut baseline = HashMap::with_capacity(self.baseline.len());
        for (key, val) in &self.baseline {
            let code: u32 = key
                .parse()
                .with_context(|| format!("clave de baseline no numérica: {:?}", key))?;
            baseline.insert(code, *val);
        }
        Ok(RuntimeMapping {
            name: self.name,
            guid: self.guid,
            buttons,
            axes,
            hats,
            baseline,
        })
    }
}

/// Lookup invertido listo para el input loop: ID de hardware -> target virtual.
#[derive(Debug, Default)]
pub struct RuntimeMapping {
    pub name: String,
    pub guid: String,
    pub buttons: HashMap<u32, VirtualTarget>,
    pub axes: HashMap<u32, VirtualTarget>,
    pub hats: HashMap<u32, VirtualTarget>,
    pub baseline: HashMap<u32, f32>,
}

/// Lee y valida un `controller_config.json`, devolviendo el lookup invertido.
pub fn load_profile(path: &str) -> Result<RuntimeMapping> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("no se pudo leer el perfil {}", path))?;
    let profile: ControllerProfile = serde_json::from_str(&raw)
        .with_context(|| format!("JSON inválido en {}", path))?;
    profile
        .into_runtime_mapping()
        .with_context(|| format!("perfil inconsistente en {}", path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Perfil de ejemplo con la misma forma que el controller_config.json
    /// legacy (Xbox 360) que emite el wizard.
    const SAMPLE: &str = r#"{
        "name": "Xbox 360 Controller",
        "guid": "030008e1242f00006d01000000007200",
        "buttons": {
            "face_bottom": 0,
            "face_right": 1,
            "face_left": 2,
            "face_top": 3,
            "paddle_left": 10
        },
        "axes": {
            "left_stick_x": 0,
            "left_stick_y": 1,
            "trigger_left": 4
        },
        "hats": { "dpad": 0 },
        "baseline": { "0": 0.0, "1": -3.05e-05, "4": -1.0 }
    }"#;

    #[test]
    fn inverts_name_to_id_into_id_to_target() {
        let profile: ControllerProfile = serde_json::from_str(SAMPLE).unwrap();
        let mapping = profile.into_runtime_mapping().unwrap();

        // Inversión ID -> target virtual para los estándar...
        assert_eq!(mapping.buttons.get(&0), Some(&VirtualTarget::FaceBottom));
        assert_eq!(mapping.buttons.get(&3), Some(&VirtualTarget::FaceTop));
        assert_eq!(mapping.axes.get(&0), Some(&VirtualTarget::AxisLeftX));
        assert_eq!(mapping.axes.get(&4), Some(&VirtualTarget::TriggerLeft));
        assert_eq!(mapping.hats.get(&0), Some(&VirtualTarget::DPad));

        // ...y claves no estándar caen en el slot de expansión Aux.
        assert_eq!(
            mapping.buttons.get(&10),
            Some(&VirtualTarget::Aux("paddle_left".to_string()))
        );
    }

    #[test]
    fn parses_baseline_keys_as_axis_codes() {
        let profile: ControllerProfile = serde_json::from_str(SAMPLE).unwrap();
        let mapping = profile.into_runtime_mapping().unwrap();
        assert_eq!(mapping.baseline.get(&0), Some(&0.0));
        assert_eq!(mapping.baseline.get(&4), Some(&-1.0));
        assert_eq!(mapping.baseline.len(), 3);
    }

    #[test]
    fn rejects_non_numeric_baseline_keys() {
        let bad = r#"{ "name": "x", "guid": "", "baseline": { "foo": 0.0 } }"#;
        let profile: ControllerProfile = serde_json::from_str(bad).unwrap();
        assert!(profile.into_runtime_mapping().is_err());
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(load_profile("/tmp/no_existe_ni_va_a_existir.json").is_err());
    }

    /// Perfil estilo DragonRise KROM: los gatillos viajan como
    /// botones-como-eje (107 = LeftTrigger2 + 100, 109 = RightTrigger2 + 100).
    #[test]
    fn inverts_button_as_axis_trigger_codes() {
        let krom = r#"{
            "name": "TG2 Controller",
            "guid": "",
            "buttons": { "face_bottom": 0 },
            "axes": {
                "left_stick_x": 0,
                "left_stick_y": 1,
                "right_stick_x": 3,
                "right_stick_y": 4,
                "trigger_left": 107,
                "trigger_right": 109
            },
            "hats": { "dpad": 0 },
            "baseline": { "0": 0.0, "107": 0.0, "109": 0.0 }
        }"#;
        let profile: ControllerProfile = serde_json::from_str(krom).unwrap();
        let mapping = profile.into_runtime_mapping().unwrap();
        assert_eq!(mapping.axes.get(&107), Some(&VirtualTarget::TriggerLeft));
        assert_eq!(mapping.axes.get(&109), Some(&VirtualTarget::TriggerRight));
        assert_eq!(mapping.baseline.get(&107), Some(&0.0));
    }
}
