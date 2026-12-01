//! Espacio de códigos canónico (ADR-002), compartido por TODO el paquete.
//!
//! gilrs no expone IDs numéricos crudos como pygame: abstrae los mandos a sus
//! enums `Button`/`Axis`. El "ID de hardware" de los perfiles es el índice del
//! elemento en estas tablas. Productor (`scientific_mapper`) y consumidor
//! (`profile`, lookup del input loop) viven en el mismo crate y comparten este
//! espacio de códigos, de modo que `controller_config.json` es un mapa
//! Name -> ID invertible sin asumir nada del hardware concreto.

use gilrs::{Axis, Button};

/// Todas las variantes conocidas de `gilrs::Button` (sin Unknown).
/// El índice ES el código de hardware que viaja en el JSON.
pub const BUTTON_TABLE: &[Button] = &[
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
/// El índice ES el código de hardware que viaja en el JSON.
pub const AXIS_TABLE: &[Axis] = &[
    Axis::LeftStickX,
    Axis::LeftStickY,
    Axis::LeftZ,
    Axis::RightStickX,
    Axis::RightStickY,
    Axis::RightZ,
    Axis::DPadX,
    Axis::DPadY,
];

/// Código numérico de un botón gilrs según la tabla canónica.
pub fn button_code(b: Button) -> Option<u32> {
    BUTTON_TABLE.iter().position(|&x| x == b).map(|i| i as u32)
}

/// Botón gilrs correspondiente a un código numérico de la tabla canónica.
pub fn button_from_code(code: u32) -> Option<Button> {
    BUTTON_TABLE.get(code as usize).copied()
}

/// Código numérico de un eje gilrs según la tabla canónica.
pub fn axis_code(a: Axis) -> Option<u32> {
    AXIS_TABLE.iter().position(|&x| x == a).map(|i| i as u32)
}

/// Eje gilrs correspondiente a un código numérico de la tabla canónico.
pub fn axis_from_code(code: u32) -> Option<Axis> {
    AXIS_TABLE.get(code as usize).copied()
}

/// GUID del mando en hex plano, igual que lo emite el daemon.
pub fn uuid_to_string(uuid: [u8; 16]) -> String {
    uuid.iter().map(|b| format!("{:02x}", b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_roundtrip_is_stable() {
        // La posición en la tabla define el código: ida y vuelta deben casar
        // para TODAS las variantes, porque los perfiles ya emitidos dependen
        // de que este orden no cambie nunca (ADR-002).
        for (i, &b) in BUTTON_TABLE.iter().enumerate() {
            assert_eq!(button_code(b), Some(i as u32));
            assert_eq!(button_from_code(i as u32), Some(b));
        }
        for (i, &a) in AXIS_TABLE.iter().enumerate() {
            assert_eq!(axis_code(a), Some(i as u32));
            assert_eq!(axis_from_code(i as u32), Some(a));
        }
    }

    #[test]
    fn known_variants_are_all_covered() {
        // Orden canónico congelado: South=0, East=1, LeftStickX=0, DPadY=7.
        assert_eq!(button_code(Button::South), Some(0));
        assert_eq!(button_code(Button::DPadRight), Some(18));
        assert_eq!(axis_code(Axis::LeftStickX), Some(0));
        assert_eq!(axis_code(Axis::DPadY), Some(7));
    }
}
