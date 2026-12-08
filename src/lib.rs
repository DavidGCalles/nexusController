//! nexuscontroller: lib compartida entre el daemon y los bins de utilidad.
//!
//! - `codes`: espacio de códigos canónico ADR-002 (productor y consumidor).
//! - `profile`: carga e inversión de `controller_config.json` (#6).
//! - `router`: Dynamic Input Router "The Shim" (#8) — enruta RawEvents vía
//!   el RuntimeMapping para actualizar un InputState estricto, con
//!   normalización runtime de ejes (deadzone + baseline anti-drift).

pub mod codes;
pub mod profile;
pub mod router;
