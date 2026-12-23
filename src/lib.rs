//! nexuscontroller: lib compartida entre el daemon y los bins de utilidad.
//!
//! - `codes`: espacio de códigos canónico ADR-002 (productor y consumidor).
//! - `profile`: carga e inversión de `controller_config.json` (#6).
//! - `router`: Dynamic Input Router "The Shim" (#8) — enruta RawEvents vía
//!   el RuntimeMapping para actualizar un InputState estricto, con
//!   normalización runtime de ejes (deadzone + baseline anti-drift).
<<<<<<< HEAD
//! - `registry`: Input Registry multi-dispositivo con player indices
//!   estables sobre GamepadIds inestables (#9).

pub mod codes;
pub mod profile;
pub mod registry;
=======
//! - `protocol`: protocolo binario "Fast Path" (#5) — PackedState `<Hhhhhhh`
//!   byte-compatible con el `struct.pack` de legacy-python/inputSource.py.

pub mod codes;
pub mod profile;
pub mod protocol;
>>>>>>> origin
pub mod router;
