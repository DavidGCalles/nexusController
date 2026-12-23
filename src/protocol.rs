//! Protocolo binario "Fast Path" (nexusController #5).
//!
//! Port a Rust del `struct.pack('<Hhhhhhh', ...)` de
//! `legacy-python/inputSource.py` (`InputSource.to_bytes`): 14 booleanos
//! empaquetados en un `u16` (bitmask) + 6 ejes `i16`, 14 bytes little-endian
//! fijos, byte-compatibles con la implementación Python para clientes
//! "Fast Path" que no quieren parsear JSON.

use crate::router::InputState;

/// Tamaño del paquete binario: u16 botones + 6 × i16 ejes = 14 bytes.
pub const PACKED_LEN: usize = 2 + 6 * 2;

/// Escala float -> i16 (idéntica al `f2i` de Python: `int(v * 32767)`).
pub const AXIS_SCALE: f32 = 32767.0;

/// Estado empaquetado con layout `<Hhhhhhh` (little-endian):
/// `buttons` (u16, bitmask) + 6 ejes `i16` en orden lx, ly, rx, ry, lt, rt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PackedState {
    pub buttons: u16,
    pub axes: [i16; 6],
}

/// Orden de bits del bitmask, idéntico a `inputSource.py`:
/// 0:A 1:B 2:X 3:Y 4:LB 5:RB 6:Back 7:Start 8:L3 9:R3 10:Up 11:Down 12:Left 13:Right.
const BUTTON_BITS: [fn(&InputState) -> bool; 14] = [
    |s: &InputState| s.face_bottom,   // 0: A
    |s: &InputState| s.face_right,    // 1: B
    |s: &InputState| s.face_left,     // 2: X
    |s: &InputState| s.face_top,      // 3: Y
    |s: &InputState| s.shoulder_left, // 4: LB
    |s: &InputState| s.shoulder_right, // 5: RB
    |s: &InputState| s.select,       // 6: Back
    |s: &InputState| s.start,          // 7: Start
    |s: &InputState| s.thumb_l,      // 8: L3
    |s: &InputState| s.thumb_r,      // 9: R3
    |s: &InputState| s.dpad_up,      // 10: Up
    |s: &InputState| s.dpad_down,    // 11: Down
    |s: &InputState| s.dpad_left,    // 12: Left
    |s: &InputState| s.dpad_right,   // 13: Right
];

/// Empaqueta los 14 booleanos del `InputState` en el bitmask `u16`.
pub fn pack_buttons(state: &InputState) -> u16 {
    let mut mask: u16 = 0;
    for (bit, pressed) in BUTTON_BITS.iter().enumerate() {
        if pressed(state) {
            mask |= 1 << bit;
        }
    }
    mask
}

/// Escala un eje float a `i16`, byte-idéntica al `f2i` de Python:
/// `int(max(-1.0, min(1.0, v)) * 32767)`. Tanto `int()` en Python como el
/// cast `as` en Rust truncan hacia cero (y el clamp satura a ±32767).
/// El producto se calcula en `f64`: en `f32` el redondeo del producto
/// podía diferir en 1 LSB del `int()` de Python (en `f64` el producto es
/// exacto: 24 + 15 bits de mantisa <= 53).
pub fn f32_to_i16(value: f32) -> i16 {
    ((value.clamp(-1.0, 1.0) as f64) * (AXIS_SCALE as f64)) as i16
}

impl PackedState {
    /// Construye el estado empaquetado desde el `InputState` del router (#8).
    pub fn from_input_state(state: &InputState) -> Self {
        Self {
            buttons: pack_buttons(state),
            axes: [
                f32_to_i16(state.lx),
                f32_to_i16(state.ly),
                f32_to_i16(state.rx),
                f32_to_i16(state.ry),
                f32_to_i16(state.lt),
                f32_to_i16(state.rt),
            ],
        }
    }

    /// Serializa a 14 bytes little-endian, idéntico a
    /// `struct.pack('<Hhhhhhh', buttons, lx, ly, rx, ry, lt, rt)` en Python.
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(PACKED_LEN);
        out.extend_from_slice(&self.buttons.to_le_bytes());
        for axis in &self.axes {
            out.extend_from_slice(&axis.to_le_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> InputState {
        let mut s = InputState::new();
        s.face_bottom = true; // A -> bit 0
        s.start = true;       // Start -> bit 7
        s.dpad_up = true;     // Up -> bit 10
        s.dpad_right = true;  // Right -> bit 13
        s.lx = 1.0;
        s.ly = -1.0;
        s.rx = 0.5;
        s.ry = -0.5;
        s.lt = 0.0;
        s.rt = 0.25;
        s
    }

    #[test]
    fn each_button_maps_to_its_python_bit() {
        let cases: [(fn(&mut InputState), u16); 14] = [
            (|s: &mut InputState| s.face_bottom = true, 1 << 0),
            (|s: &mut InputState| s.face_right = true, 1 << 1),
            (|s: &mut InputState| s.face_left = true, 1 << 2),
            (|s: &mut InputState| s.face_top = true, 1 << 3),
            (|s: &mut InputState| s.shoulder_left = true, 1 << 4),
            (|s: &mut InputState| s.shoulder_right = true, 1 << 5),
            (|s: &mut InputState| s.select = true, 1 << 6),
            (|s: &mut InputState| s.start = true, 1 << 7),
            (|s: &mut InputState| s.thumb_l = true, 1 << 8),
            (|s: &mut InputState| s.thumb_r = true, 1 << 9),
            (|s: &mut InputState| s.dpad_up = true, 1 << 10),
            (|s: &mut InputState| s.dpad_down = true, 1 << 11),
            (|s: &mut InputState| s.dpad_left = true, 1 << 12),
            (|s: &mut InputState| s.dpad_right = true, 1 << 13),
        ];
        for (set, expected_mask) in cases {
            let mut s = InputState::new();
            set(&mut s);
            assert_eq!(pack_buttons(&s), expected_mask);
        }
    }

    #[test]
    fn all_buttons_set_gives_14_low_bits() {
        let s = InputState {
            face_bottom: true,
            face_right: true,
            face_left: true,
            face_top: true,
            shoulder_left: true,
            shoulder_right: true,
            select: true,
            start: true,
            thumb_l: true,
            thumb_r: true,
            dpad_up: true,
            dpad_down: true,
            dpad_left: true,
            dpad_right: true,
            ..Default::default()
        };
        assert_eq!(pack_buttons(&s), 0x3FFF);
    }

    #[test]
    fn float_to_i16_matches_python_int_truncation_toward_zero() {
        assert_eq!(f32_to_i16(0.0), 0);
        assert_eq!(f32_to_i16(1.0), 32767);
        assert_eq!(f32_to_i16(-1.0), -32767);
        // int(0.5 * 32767) = int(16383.5) = 16383 (trunca hacia cero)
        assert_eq!(f32_to_i16(0.5), 16383);
        assert_eq!(f32_to_i16(-0.5), -16383);
        // int(0.25 * 32767) = int(8191.75) = 8191
        assert_eq!(f32_to_i16(0.25), 8191);
        // clamp fuera de [-1, 1]
        assert_eq!(f32_to_i16(2.0), 32767);
        assert_eq!(f32_to_i16(-2.0), -32767);
        // Caso límite f32->f64: el producto exacto es 16383.99998..., int() trunca a 16383;
        // en f32 el redondeo del producto lo empujaba a 16384.
        assert_eq!(f32_to_i16(0.5000152587890625), 16383);
    }

    #[test]
    fn serialize_matches_python_struct_pack_byte_for_byte() {
        let packed = PackedState::from_input_state(&sample_state());
        // botones = bit0 | bit7 | bit10 | bit13 = 0x2481 = 9345
        assert_eq!(packed.buttons, 0x2481);
        assert_eq!(packed.axes, [32767i16, -32767, 16383, -16383, 0, 8191]);
        let bytes = packed.serialize();
        assert_eq!(bytes.len(), PACKED_LEN);
        // struct.pack('<Hhhhhhh', 0x2481, 32767, -32767, 16383, -16383, 0, 8191)
        let expected: [u8; PACKED_LEN] = [
            0x81, 0x24, // buttons 0x2481 (LE)
            0xFF, 0x7F, // lx  32767
            0x01, 0x80, // ly -32767
            0xFF, 0x3F, // rx  16383
            0x01, 0xC0, // ry -16383
            0x00, 0x00, // lt  0
            0xFF, 0x1F, // rt  8191
        ];
        assert_eq!(bytes, expected);
    }

    #[test]
    fn default_state_serializes_to_14_zero_bytes() {
        let packed = PackedState::from_input_state(&InputState::new());
        assert_eq!(packed, PackedState::default());
        assert_eq!(packed.serialize(), vec![0u8; PACKED_LEN]);
    }
}
