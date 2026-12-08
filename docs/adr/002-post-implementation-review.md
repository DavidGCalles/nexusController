# ADR-002 — Revisión post-implementación (lección aprendida)

- **Fecha de cierre:** 8 dic 2026
- **Issue:** #2 (ADR 002: Strict Type Serialization for Controller Configuration)
- **Estado:** implementado y validado en hardware

## Qué decidió el ADR-002

Schema estricto con `serde` para `controller_config.json`: fail-fast en arranque si la config es inválida, formato JSON se mantiene por compatibilidad con el viewer y cybermaze, y mapeo data-driven sin recompilar.

## Cómo se implementó (cadena de PRs)

| PR | Issue | Aporte |
|---|---|---|
| #16 | #7 | `scientific_mapper` portado a binario Rust (`src/bin/scientific_mapper.rs`): capture de botones/ejes/dpad, baseline media móvil de 20 muestras, Wait for Neutral, hold 0.8s. Mergeada el 2 dic. |
| #17 | #6 | `ControllerProfile` + `VirtualTarget` + `RuntimeMapping` invertido (ID → target, lookup O(1) sin IDs hardcodeados). Carga por `NEXUS_CONFIG` (fatal si falla) u opcional `controller_config.json` en cwd; fallback a modo directo sin perfil. Mergeada el 2 dic. |
| #19 | #8 | Router "The Shim": `InputState` + routing de `RawEvent` por `RuntimeMapping` en el input loop + normalización runtime (deadzone 0.12 + anti-drift con la baseline). Mergeada el 8 dic tras smoke en pxmx-base. |
| #20 | #18 | Viewer standalone single-file con selector visual de IP (file://, URL param, localStorage). Mergeada el 8 dic. |

## Validación

- 8/8 tests en verde; arranque del daemon con el perfil KROM pintando `Mapped Hardware Axis 107 to TriggerLeft` y baseline de 10 ejes calibrados.
- Smoke E2E en pxmx-base (8 dic): modo router con perfil (incl. 107/109 botón-como-eje), dpad, gatillos como interruptor 0/1, deadzone + anti-drift en sticks, modo directo sin perfil (backwards-compatible) y hot-plug.

## Lecciones aprendidas

1. **La decisión se sostuvo.** Los tres decision drivers se cumplieron: fiabilidad (serde valida en carga, `NEXUS_CONFIG` roto → fatal en arranque, cero fallos en caliente), interoperabilidad (JSON intacto: viewer y cybermaze siguieron funcionando sin tocar el formato) y extensibilidad (el perfil generado por el wizard para el KROM se consume sin recompilar). El fallback a modo directo mantuvo vivo el spike del host durante la transición.
2. **El schema "estricto" necesitó un convenio de IDs, no tipos nuevos.** El KROM DragonRise reporta cada gatillo por dos canales: analógico en ABS_BRAKE (que gilrs deja como `Axis::Unknown`, invisible al polling de ejes) y digital en BTN_TL2/BTN_TR2. La solución fue ampliar el espacio de IDs del mapa `axes` con `BUTTON_AS_AXIS_OFFSET` (100): 107 = LeftTrigger2, 109 = RightTrigger2 con baseline 0.0, y `capture_trigger` acepta el primer canal que supere el umbral sostenido. Moraleja: en input hardware, la capa de abstracción hay que diseñarla para lo que el driver *no* expone.
3. **Coste de la rigidez, aceptado.** `Option<T>` y deserializadores a medida costaron verbosidad, pero a cambio el loop crítico resuelve con lookups O(1) sobre `RuntimeMapping`.
4. **Deuda conocida que deja el ADR.** El GUID del KROM no sobrevive al replug (se re-enumera con un GamepadId nuevo; ver #9) y el viewer acumula tarjetas por id marcando solo DISCONNECTED: emparejar por GUID no bastaría hoy.
5. **Proceso.** PRs apiladas (#16 bajo #17) revisadas en orden base-primero con los fixes porteados a la rama de arriba; el smoke manual paso a paso en hardware real fue el que detectó el bug del gatillo antes del merge.

## Veredicto

ADR-002 cumplido. Comentario de cierre publicado en el issue #2; readme y roadmap actualizados en la PR de cierre.
