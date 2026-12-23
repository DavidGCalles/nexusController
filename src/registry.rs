//! Input Registry & Multi-Device Management (nexusController #9).
//!
//! Sustituye el enfoque singleton de `legacy-python/inputSource.py` por un
//! registro que rastrea los dispositivos conectados dinámicamente y les asigna
//! "Player Indices" estables (Player 1, Player 2, ...) aunque los `GamepadId`
//! sean inestables: un hot-plug puede re-enumerar el mando con otro `GamepadId`
//! e incluso con otro GUID (hallazgo del smoke de la PR #19 con el DragonRise
//! KROM, ver comentario en #9), así que el emparejamiento se hace por fingerprint
//! (nombre USB real + GUID) y, en su defecto, por nombre USB real.
//!
//! Política ante desconexión: los player indices restantes se compactan hacia
//! abajo (Player 2 promociona a Player 1), de modo que el slot libre queda
//! siempre al final.

use gilrs::GamepadId;
use log::info;
use serde::Serialize;
use std::collections::HashMap;
use std::hash::Hash;

use crate::router::InputState;

// --- DTOs (protocolo JSON), movidos desde main.rs ---

#[derive(Serialize, Clone, Debug)]
pub struct ControllerState {
    pub id: usize,
    /// Player Index estable (1-based) asignado por el registry.
    pub player: Option<usize>,
    pub connected: bool,
    pub name: String,
    pub guid: String,
    pub buttons: Buttons,
    pub axes: Axes,
    /// Firma del dispositivo para reasignar el player index tras un replug.
    /// No viaja en el JSON.
    #[serde(skip)]
    pub fingerprint: DeviceFingerprint,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Buttons {
    pub south: bool, // A
    pub east: bool,  // B
    pub west: bool,  // X
    pub north: bool, // Y
    pub lb: bool,
    pub rb: bool,
    pub l3: bool,
    pub r3: bool,
    pub start: bool,
    pub select: bool,
    pub d_up: bool,
    pub d_down: bool,
    pub d_left: bool,
    pub d_right: bool,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Axes {
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    pub lt: f32,
    pub rt: f32,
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
            lx: s.lx,
            ly: s.ly,
            rx: s.rx,
            ry: s.ry,
            lt: s.lt,
            rt: s.rt,
        }
    }
}

/// Firma de identidad del dispositivo: nombre USB real + GUID.
/// El GUID solo no basta: no sobrevive a ciertos replugs (PR #19 smoke).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceFingerprint {
    pub name: String,
    pub guid: String,
}

impl DeviceFingerprint {
    pub fn new(name: &str, guid: &str) -> Self {
        Self {
            name: name.to_string(),
            guid: guid.to_string(),
        }
    }
}

/// Registro de dispositivos conectados. En producción `K = gilrs::GamepadId`;
/// el genérico permite tests unitarios sin hardware (`K = u32`).
pub struct InputRegistry<K: Copy + Eq + Hash = GamepadId> {
    /// Dispositivos conectados: `HashMap<GamepadId, ControllerState>`.
    pub devices: HashMap<K, ControllerState>,
    /// fingerprint -> player index (1-based) de los dispositivos vivos.
    slots: HashMap<DeviceFingerprint, usize>,
    /// nombre USB -> último player index usado (persiste tras disconnect para
    /// reasignar el mismo índice a un replug con GUID distinto).
    names: HashMap<String, usize>,
}

impl<K: Copy + Eq + Hash> Default for InputRegistry<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Copy + Eq + Hash> InputRegistry<K> {
    pub fn new() -> Self {
        Self {
            devices: HashMap::new(),
            slots: HashMap::new(),
            names: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.devices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    pub fn get(&self, id: &K) -> Option<&ControllerState> {
        self.devices.get(id)
    }

    pub fn player_index(&self, id: &K) -> Option<usize> {
        self.devices.get(id).and_then(|d| d.player)
    }

    /// Índice de jugador más bajo libre (1-based).
    fn lowest_free_slot(&self) -> usize {
        let mut i = 1;
        while self.slots.values().any(|&v| v == i) {
            i += 1;
        }
        i
    }

    /// Conecta un dispositivo y le asigna un player index estable.
    /// Devuelve el player index asignado.
    pub fn handle_connect(&mut self, id: K, id_num: usize, name: &str, guid: &str) -> usize {
        let fp = DeviceFingerprint::new(name, guid);
        // ¿Replug de un dispositivo ya conocido? Primero por fingerprint exacto...
        let player = self
            .slots
            .get(&fp)
            .copied()
            // ...luego por nombre USB real si su último índice quedó libre
            // (el GUID puede cambiar en el replug, el nombre no).
            .or_else(|| {
                self.names
                    .get(name)
                    .copied()
                    .filter(|&i| !self.slots.values().any(|&v| v == i))
            })
            .unwrap_or_else(|| self.lowest_free_slot());
        self.slots.insert(fp.clone(), player);
        self.names.insert(name.to_string(), player);
        let state = ControllerState {
            id: id_num,
            player: Some(player),
            connected: true,
            name: name.to_string(),
            guid: guid.to_string(),
            buttons: Buttons::default(),
            axes: Axes::default(),
            fingerprint: fp,
        };
        self.devices.insert(id, state);
        info!("🎮 Player {} Connected: {} [{}]", player, name, guid);
        player
    }

    /// Desconecta un dispositivo, libera su player index y compacta los
    /// índices restantes hacia abajo (política de promoción: Player 2 pasa a
    /// ser Player 1). Devuelve el estado retirado con `connected = false`.
    pub fn handle_disconnect(&mut self, id: K) -> Option<ControllerState> {
        let mut entry = self.devices.remove(&id)?;
        let player = entry.player.unwrap_or(0);
        self.slots.remove(&entry.fingerprint);
        info!(
            "🎮 Player {} Disconnected: {} [{}]",
            player, entry.name, entry.guid
        );

        // Compactar slots vivos: ocupan 1..=n en orden de su índice anterior.
        let mut remaining: Vec<(DeviceFingerprint, usize)> = self
            .slots
            .iter()
            .map(|(f, &i)| (f.clone(), i))
            .collect();
        remaining.sort_by_key(|(_, i)| *i);
        self.slots.clear();
        for (idx, (fp, old_index)) in remaining.into_iter().enumerate() {
            let new_index = idx + 1;
            if new_index != old_index {
                info!(
                    "⬆️ Player {} promoted to Player {} ({})",
                    old_index, new_index, fp.name
                );
            }
            self.names.insert(fp.name.clone(), new_index);
            self.slots.insert(fp, new_index);
        }
        // Refrescar el player index en los dispositivos vivos.
        for dev in self.devices.values_mut() {
            dev.player = self.slots.get(&dev.fingerprint).copied();
        }

        entry.connected = false;
        Some(entry)
    }

    /// Inserta o actualiza el estado emitido de un mando (botones/ejes/connected).
    /// Si el mando no estaba registrado, lo conecta primero.
    pub fn upsert(
        &mut self,
        id: K,
        id_num: usize,
        name: &str,
        guid: &str,
        connected: bool,
        buttons: Buttons,
        axes: Axes,
    ) -> &ControllerState {
        if !self.devices.contains_key(&id) {
            self.handle_connect(id, id_num, name, guid);
        }
        let e = self.devices.get_mut(&id).expect("acaba de insertarse");
        e.id = id_num;
        e.connected = connected;
        e.name = name.to_string();
        e.guid = guid.to_string();
        e.buttons = buttons;
        e.axes = axes;
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_controllers_get_two_entries_and_players_1_and_2() {
        let mut reg = InputRegistry::<u32>::new();
        let p1 = reg.handle_connect(0, 0, "Pad A", "guid-a");
        let p2 = reg.handle_connect(1, 1, "Pad B", "guid-b");
        assert_eq!(p1, 1);
        assert_eq!(p2, 2);
        assert_eq!(reg.len(), 2);
        assert_eq!(reg.player_index(&0), Some(1));
        assert_eq!(reg.player_index(&1), Some(2));
    }

    #[test]
    fn disconnecting_player_1_promotes_player_2() {
        let mut reg = InputRegistry::<u32>::new();
        reg.handle_connect(0, 0, "Pad A", "guid-a");
        reg.handle_connect(1, 1, "Pad B", "guid-b");
        let gone = reg.handle_disconnect(0).unwrap();
        assert_eq!(gone.player, Some(1));
        assert!(!gone.connected);
        assert_eq!(reg.len(), 1);
        assert_eq!(reg.player_index(&1), Some(1)); // Player 2 promocionado
    }

    #[test]
    fn reconnect_with_same_fingerprint_reuses_player_index() {
        let mut reg = InputRegistry::<u32>::new();
        reg.handle_connect(0, 0, "Pad A", "guid-a");
        reg.handle_disconnect(0);
        // Replug: nuevo GamepadId, mismo nombre + GUID.
        let p = reg.handle_connect(7, 7, "Pad A", "guid-a");
        assert_eq!(p, 1);
        assert_eq!(reg.player_index(&7), Some(1));
    }

    #[test]
    fn replug_with_new_guid_but_same_usb_name_reuses_player_index() {
        // Hallazgo del smoke de la PR #19: el GUID no sobrevive al replug
        // del DragonRise KROM; el nombre USB sí.
        let mut reg = InputRegistry::<u32>::new();
        reg.handle_connect(0, 0, "KROM KADOER", "guid-viejo");
        reg.handle_disconnect(0);
        let p = reg.handle_connect(3, 3, "KROM KADOER", "guid-nuevo");
        assert_eq!(p, 1);
    }

    #[test]
    fn new_device_takes_lowest_free_slot_after_promotion() {
        let mut reg = InputRegistry::<u32>::new();
        reg.handle_connect(0, 0, "Pad A", "guid-a");
        reg.handle_connect(1, 1, "Pad B", "guid-b");
        reg.handle_disconnect(0); // B promociona a 1
        let p = reg.handle_connect(2, 2, "Pad C", "guid-c");
        assert_eq!(p, 2);
    }

    #[test]
    fn upsert_creates_entry_if_missing_and_updates_state() {
        let mut reg = InputRegistry::<u32>::new();
        let mut b = Buttons::default();
        b.south = true;
        {
            let s = reg.upsert(5, 5, "Pad X", "gx", true, b, Axes::default());
            assert_eq!(s.player, Some(1));
            assert!(s.buttons.south);
            assert!(s.connected);
        }
        let s = reg.upsert(5, 5, "Pad X", "gx", true, Buttons::default(), Axes::default());
        assert!(!s.buttons.south);
        assert_eq!(reg.len(), 1);
    }

    #[test]
    fn unknown_device_disconnect_is_noop() {
        let mut reg = InputRegistry::<u32>::new();
        assert!(reg.handle_disconnect(42).is_none());
        assert!(reg.is_empty());
    }
}
