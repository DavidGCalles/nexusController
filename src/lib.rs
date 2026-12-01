//! nexuscontroller: lib compartida entre el daemon y los bins de utilidad.
//!
//! - `codes`: espacio de códigos canónico ADR-002 (productor y consumidor).
//! - `profile`: carga e inversión de `controller_config.json` (#6).

pub mod codes;
pub mod profile;
