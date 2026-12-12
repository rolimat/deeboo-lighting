# Un solo contrato IPC — diseño

Fecha: 2026-12-08. Amplía §12 (seguridad) y la arquitectura de la spec principal
`2026-11-06-deeboo-lighting-design.md`. No cambia ningún comportamiento de la app.

## 1. Por qué

El contrato entre Rust y la UI se escribe a mano en los dos lados y nada detecta que se separen: 31 comandos,
5 eventos y 35 tipos de Rust que cruzan el IPC, cada uno copiado en `ui/src/api.ts` o `ui/src/editor/api.ts`.
36 de los 59 commits de `commands.rs` tocaron también un fichero de api o de mock de la UI. Algunas copias ya
son más laxas que Rust (`Step.len`, `Step.roles` y `Sequence.moment` son `string`). Además, 15 ficheros de test
simulan el backend cada uno a su manera, y los mocks de desarrollo reimplementan reglas de Rust.

## 2. Objetivos y límites

- **Objetivos:** un cambio de tipo se hace una vez, en Rust; la deriva hace fallar `just precommit`; los mocks de
  desarrollo y Vitest comparten un único backend falso detrás de la llamada IPC.
- **Fuera de alcance:** sacar lógica de `commands.rs`, los mutex de `AppState`, el camino «guardado pero el motor
  no avisado», quitar `MomentDto`.
- **Anti-objetivos:** una dependencia nueva en el binario que se distribuye; relajar la CSP o las capacidades;
  que un secreto aparezca en un tipo generado; un paso nuevo de build o de CI.

## 3. Decisión

1. **Tipos generados con `ts-rs` 12 (MIT), solo en builds de test.** Los tipos de `src-tauri` llevan
   `#[cfg_attr(test, derive(ts_rs::TS))]`; los de `light-core`, una feature `ts` que solo activan las
   dev-dependencies de `src-tauri`. `ts-rs` no entra en el binario (`cargo tree -e normal` lo comprueba).
2. **Un test de Rust monta `ui/src/wire.ts`** y falla si el fichero commiteado difiere; `UPDATE_FIXTURES=1`
   lo reescribe. Es la convención de `player-fixture.json`: fichero generado, commiteado, nunca editado a mano.
   El mismo fichero lleva la lista de patrones (nombre, etiqueta, momento), que hoy está repetida en la UI.
3. **Una costura en la UI, `ui/src/ipc.ts`:** tabla tipada de comandos y eventos y un objeto `backend`
   (real: `invoke`/`listen` de Tauri). Es el único fichero que importa `@tauri-apps/api`. Los dos `api.ts`
   siguen separados, uno por ventana, como fachadas finas: cada uno corresponde a su fichero de capacidades.
4. **Un backend falso, `ui/src/fake/backend.ts`,** solo para desarrollo y tests. Los dos `mock.ts` quedan como
   conductores (datos de partida, temporizadores, flags de URL). Reproduce solo estas reglas de Rust: ids nuevos
   y selección en vivo al guardar la biblioteca, cambio de entrada de audio al guardar ajustes, umbrales,
   selección de set y paleta, luces y momento forzado, segmentos cableados. Las dos primeras se fijan con un
   segundo fichero generado por Rust (`ui/src/fake/behaviour-fixture.json`) que un test de Vitest reproduce.
5. **Los nombres de comando** de la tabla se comprueban contra los ficheros de capacidades.

## 4. Alternativas descartadas

- **`tauri-specta`:** para Tauri 2 solo hay versiones candidatas, entra en el binario, cambia el registro de
  comandos y necesita un envoltorio para el User Code. Se puede revisar cuando haya 2.0 estable.
- **`typeshare`:** no expresa los enums con datos ni las tuplas de este repo y añade una herramienta a la imagen.
- **Solo fixtures:** los tipos de TypeScript seguirían escribiéndose a mano.

## 5. Seguridad (§12)

- Ningún tipo que guarde un secreto deriva `TS` (`StripConfig`, el fichero de referencias, `tuya_cloud::*`,
  `UserCode`, nada con `SecretString`). Un test comprueba que `wire.ts` no nombra `key`, `token`, `secret`,
  `password` ni `usercode`.
- `derive(TS)` solo emite declaraciones de tipo: ni valores, ni `Debug`, ni `Serialize`.
- El User Code sigue entrando solo como argumento de `wizard_start`; el backend falso no lo guarda en su registro.
- El backend falso no llega a `ui/dist`: `scripts/check-mock-treeshake.sh` lo comprueba con un marcador.
- CSP, capacidades y `tauri.conf.json` no se tocan.

## 6. Hueco aceptado

Los nombres de los argumentos y el tipo de retorno de cada comando se escriben a mano, una vez, en la tabla de
`ipc.ts`; no se comprueban contra Rust.

## 7. Entrega

Tres PR en orden: tipos generados; costura y backend falso; tests sobre el backend falso.
Plan: `docs/superpowers/plans/2026-12-08-single-ipc-contract.md` (no se commitea).
