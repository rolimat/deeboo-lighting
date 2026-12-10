# Camino en tiempo real del engine — diseño

Fecha: 2026-12-10. Amplía §6.5 (planificador de envíos) y la arquitectura del hilo del engine de la spec
principal `2026-11-06-deeboo-lighting-design.md`. Sale de la revisión previa a la v0.1.0
(hallazgos A1, B4, B5 y B12).

## 1. Por qué

El hilo del engine atiende una sola cola: bytes MIDI, órdenes de la UI y noticias de la tira. Todo lo que lo
bloquea o llena su cola retrasa los ticks del reloj y, con ellos, la luz. La revisión encontró cuatro puntos
donde eso pasa o donde un envío se pierde:

1. **A1.** Por debajo de 125 BPM un tick MIDI dura más que el suelo fijo de 20 ms. El envío de un paso vence
   entre dos ticks y solo lo saca el temporizador. Si el temporizador se salta (hay un tick más nuevo en la
   cola) o el hilo despierta tarde, el pulso siguiente replanifica y borra el envío: el paso no se ve.
2. **B4.** La captura de audio se abre en el hilo del engine al dar Start: enumerar dispositivos, crear el
   stream y arrancarlo. Mientras tanto no se atiende ningún tick.
3. **B5.** Todos los mensajes MIDI entran en la cola (notas, CC, active sensing), no solo los del reloj. Un
   controlador que emite muchos CC puede llenarla y hacer que se pierdan ticks y órdenes de la UI.
4. **B12.** Con el reloj parado, cada vez que se muestra una ventana (también cada foco del editor) se cierra
   y se vuelve a abrir la conexión con la fuente MIDI. Un Start que llegue en ese momento se pierde.

## 2. Objetivos

- Un envío que ya ha vencido nunca se borra al replanificar.
- El hilo del engine no espera a CoreAudio.
- A la cola del engine solo entran los bytes MIDI que el reloj usa.
- La conexión MIDI solo se rehace cuando hace falta.

No son objetivos: los hallazgos A2–A7 y el resto de B (se evalúan después); cambiar `MESSAGE_GAP_US`;
cambiar el límite de la UI para el adelanto.

Sería un fracaso aunque los tests pasen: que el micrófono quede abierto con el show parado; que la app deje de
reconectar una fuente MIDI que vuelve; cualquier asignación, bloqueo o log en el callback de audio.

## 3. Enfoques

**A1.** Dos medidas, las dos se hacen:
- `Engine::on_midi` envía lo vencido (`Scheduler::due`) **antes** de que el pulso replanifique. Es la
  corrección de fondo: replanificar deja de poder borrar un envío vencido.
- El adelanto mínimo pasa a ser un tick MIDI al tempo actual (medio periodo / 12), con 20 ms como mínimo.
  Así el envío vence justo cuando llega el tick anterior al pulso y sale por el camino normal, sin depender
  del temporizador. Sin tempo conocido vale 20 ms.
- Descartado: solo subir la constante (no cubre tempos más lentos que el nuevo valor).

**B4.** La captura vive en un hilo propio. El stream de `cpal` no puede cambiar de hilo
(`Stream` no es `Send`), así que no sirve abrirlo en otro hilo y pasarlo al engine.
- El engine pide «abre» o «cierra» sin esperar. El hilo de audio abre, guarda el stream y avisa con un input
  nuevo, `Input::AudioOpened`; el engine recoge entonces el resultado.
- Mientras se abre, el show sigue sin detección (ya lo tolera).
- Una respuesta de una petición que ya se cerró o se sustituyó se descarta, y su stream se cierra.
- El hilo de audio registra en debug cuánto tardó la apertura, para medirlo en un Mac.
- Descartados: dejar el micrófono siempre abierto (indicador naranja permanente; la spec dice que solo se
  abre cuando hay algo que seguir) y consultar el resultado por sondeo (la app es dirigida por eventos).

**B5.** `midi::forward` descarta todo byte de estado que no sea `0xF8`, `0xFA`, `0xFB` o `0xFC`, los únicos
que usa `light_core::clock`. Sin asignaciones en el callback. No hay alternativa razonable.

**B12.** Elegido por el usuario (2026-12-10): al mostrarse una ventana se reconecta solo si la fuente
está disponible y la conexión no vale (no la había, o es de otra fuente, o la fuente había desaparecido). Es
la misma regla que ya aplica el aviso de CoreMIDI (`on_sources`); las dos rutas comparten una función.
- Se pierde el «abrir el popover para forzar la reconexión» con el reloj parado. Venía de antes de que
  existiera el aviso de CoreMIDI.
- Descartado: mantener ese remedio solo para el popover de la bandeja (dos reglas distintas).
- El vigilante sigue la identidad de cada fuente y avisa de una fuente recreada con el mismo nombre como
  desaparecida y de vuelta, así que el engine la reconecta sin el viejo remedio de «reconectar en cada
  muestra».

## 4. Lo que queda a quien lo construya

- La forma exacta del puerto de audio (`AudioPort`) y de su fake en los tests, dentro de lo que fija el plan.
- Cómo se muestra el estado «abriendo» en `Status.audio`: igual que cerrado.

## 5. Sin verificar

- Que abrir la captura tarde cientos de ms en un Mac real: se medirá con el log nuevo.
- Nada de esto se prueba con MIDI, audio ni tira reales en CI (Docker); queda para la sesión e2e.
- Que la ruta de un endpoint recreado, y su identidad en macOS (hash de la fuente CoreMIDI), funcionan: no
  se prueba con un Mac real.
