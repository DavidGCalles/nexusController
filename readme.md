# 🦀 NexusController

> **✅ Smart Driver restored (Dec 8, 2026):** the "Scientific Mapper" regression from v0.1 is over. Phase 2 (data-driven config, calibration wizard, runtime normalization) is complete under ADR-002 (#2) — see its post-implementation review in `docs/adr/002-post-implementation-review.md`.

## 🎯 Mission
**NexusController** is a hardware-agnostic input daemon designed to abstract complex controller ecosystems into a standardized, low-latency WebSocket stream.

It acts as a middleware between your physical devices and your applications (web games, creative coding sketches, UI prototypes), decoupling input handling from application logic.

### Why Rust?
Moved from Python (`pygame` + `asyncio`) to **Rust** to guarantee:
* **Deterministic Latency:** Zero Garbage Collection pauses.
* **Concurrency:** Separated high-frequency polling (Input Thread) from network broadcasting (Server Thread).
* **Type Safety:** Strict compilation guarantees for the input pipeline.

## 🏗️ Architecture
* **Input Layer:** `gilrs` (Cross-platform, headless, event-based).
* **Async Runtime:** `tokio` (Industry standard for async I/O).
* **Network:** `tokio-tungstenite` (WebSocket).
* **Serialization:** `serde_json` (Standardized JSON output).
* **Mapping:** data-driven profiles (`controller_config.json`, ADR-002 #2) inverted at startup into an O(1) `RuntimeMapping`, with per-axis baseline for deadzone/anti-drift normalization.

## 🎮 Proof of Concept: CyberMaze
The repository includes **CyberMaze**, a complete twin-stick shooter demo running in the browser that validates the multi-device architecture.

* **Location:** `examples/cybermaze/`
* **Tech:** HTML5 Canvas + Vanilla JS.
* **Features Validated:**
    * Real-time multi-controller support (Hot-plugging).
    * Low-latency WebSocket streaming (60fps+).
    * JSON Protocol parsing in JS.

## 🚀 Quick Start

### 1. Requirements
* Rust (latest stable via `rustup`).
* A gamepad connected (Xbox, PS4/5, Generic).

### 2. Run the Daemon
```bash
# Clone and enter the repo
git clone https://github.com/davidgcalles/nexuscontroller.git
cd nexuscontroller

# Run via Cargo
cargo run --release
```

You should see: 📡 WS Server listening on ws://0.0.0.0:8765

You can also download an executable from releases page.

### 3. Test with the standalone viewer
- Open `examples/viewer.html` from anywhere (even `file://`), type the host IP running the daemon, and watch the stream live. No local server, no source edits. See #18 / PR #20.
- Or play CyberMaze: open `examples/cybermaze/index.html`, press START on any controller to join the lobby, left stick to move, right stick to aim/shoot.

## 🛣️ Roadmap & Status

**Phase 2 ("Smart Driver") completed Dec 8, 2026** under ADR-002 (#2). Current focus: **Phase 3 (Orchestration)**.

- [x] **Phase 1: Plumbing (The Core)**
    - [x] `nexus-core`: Raw event loop with `gilrs`.
    - [x] `nexus-server`: Async WebSocket infrastructure.
    - [x] JSON Protocol implementation.

- [x] **Phase 2: The "Smart" Driver ✅ (ADR-002, #2)**
    - [x] **Data-Driven Configuration:** JSON remapping for non-standard controllers, `NEXUS_CONFIG` / `controller_config.json`, O(1) `RuntimeMapping`, fail-fast on explicit config. See #6 / PR #17.
    - [x] **Calibration Tool:** CLI wizard generating hardware profiles. `cargo run --release --bin scientific_mapper`. See #7 / PR #16.
    - [x] **Dynamic Input Router ("The Shim"):** RawEvent → InputState through the loaded profile. See #8 / PR #19.
    - [x] **Signal Normalization:** software deadzones + anti-drift from the calibration baseline, applied at runtime by the router. See #8 / PR #19.
    - [x] **Standalone Viewer:** single-file `examples/viewer.html` with visual IP selector (`file://`, URL param, localStorage). See #18 / PR #20.

- [ ] **Phase 3: Orchestration & Hardware Expansion**
    - [ ] **Binary Protocol / Bit-Packing:** Fast-path serialization for serial/hardware consumers (#5).
    - [ ] **Serial Broadcasting:** Output stream for microcontrollers (ESP-NOW bridges).
    - [ ] **Multi-Controller Registry:** Persistent player slots and robust hot-plugging management (#9).

## 📄 Architecture Decision Records
- [ADR-001: Rewrite core backend in Rust](#1) — closed.
- [ADR-002: Strict type serialization for controller configuration](#2) — implemented Dec 8, 2026; post-implementation review in `docs/adr/002-post-implementation-review.md`.

# 📂 Project Structure
```
.
├── src/                # Rust Source Code
│   ├── main.rs         # Daemon Entry Point
│   └── bin/            # Utility binaries (sniffers, scientific mapper)
├── docs/
│   └── adr/            # Post-implementation reviews (lecciones aprendidas)
├── examples/           # Client-side implementations
│   ├── cybermaze/      # Reference Game Implementation
│   └── viewer.html     # Standalone single-file debug viewer
└── legacy-python/      # Old Python v0.1.0 implementation (Archived)
```
# 📜 License
MIT
