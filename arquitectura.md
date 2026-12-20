# Signal path / Recorrido de la señal

## English

OxiGuitar 0.29.0 chooses the first compatible instrument for a track. A separate live profile loads MIDI Out with the Guitar Pro reader and the PipeWire audio device. When preparing a renderer, the plugin parses the TOML map, constructs its lookup tables and allocates a bounded single-producer, single-consumer ring. The audio callback translates the score's note IDs, velocities, string numbers and pitch curves into short MIDI 1.0 messages with frame offsets. Bends are sampled at 250 Hz. The callback leaves local PCM silent.

The worker uses the sample rate to schedule MIDI. Direct mode publishes one virtual ALSA Sequencer port through midir as soon as the GUI opens a score. Bridge mode sends timestamped messages to a host process through a private Unix socket. The bridge checks message age and owns a stable ALSA port. PipeWire can pass either source to JACK applications. A queue overflow or interruption invalidates old work. The active session releases its notes on Stop, disconnect or an orderly handover to another renderer.

```mermaid
flowchart LR
  Tab[OxiGuitar] --> Map[Instrument and keyswitch map]
  Map --> Ring[Bounded SPSC ring]
  Ring --> Worker[MIDI worker]
  Worker -->|Direct| ALSA[ALSA Sequencer]
  Worker -->|Unix socket| Bridge[Host bridge]
  Bridge --> ALSA
  ALSA -->|melodic channels| Guitar[sfizz and amp]
  ALSA -->|channel 10| Drums[Drum sampler]
```

Per-string channels isolate the pitch wheels, keyswitches and releases of simultaneously sounding voices. The drum channel bypasses guitar articulations. The plugin receives the score before the host's track mix. Audio latency depends on the OxiGuitar and DAW buffers, scheduling and instrument processing. The SDK supplies no track mixer state. OxiGuitar 0.29.4 delivers Playback events before starting an audio export. The optional gate holds early live notes for the Play event and invalidates queued notes on Stop; the renderer clock continues to drive REAPER backing synchronization.

## Español

OxiGuitar 0.29.0 elige el primer instrumento compatible con cada pista. El perfil de directo carga MIDI Out, el lector Guitar Pro y la salida PipeWire. Al preparar el renderer, el plugin lee el mapa TOML, construye las tablas de consulta y reserva una cola acotada con un productor y un consumidor. El callback de audio traduce los identificadores de nota, intensidades, cuerdas y curvas de pitch a mensajes MIDI 1.0 con posición en frames. Los bends se muestrean a 250 Hz. El audio local del plugin queda en silencio.

El hilo MIDI programa los mensajes a partir de la frecuencia de muestreo. En modo directo, midir publica un puerto virtual ALSA Sequencer en cuanto la interfaz abre una partitura. En modo puente, el hilo envía mensajes con marca temporal por un socket Unix privado. El proceso auxiliar comprueba su antigüedad y mantiene un puerto estable en el host. PipeWire puede entregar ambas salidas a aplicaciones JACK. Si se llena la cola o se interrumpe la conexión, se descartan los mensajes caducados. La sesión activa libera sus notas al detenerse, perder la conexión o ceder la salida a otro renderer.

Los canales por cuerda independizan bends, keyswitches y finales de nota. La batería conserva su propio canal. OxiGuitar entrega las notas antes de mezclar sus pistas. La latencia depende de los búferes del editor y del DAW, de la planificación del sistema y del procesamiento de los instrumentos. El SDK carece de información sobre el mezclador de pistas. OxiGuitar 0.29.4 entrega los eventos Playback antes de comenzar la exportación de audio. El control opcional retiene las primeras notas hasta recibir Play e invalida las notas en cola al recibir Stop. El reloj del renderizador sigue sincronizando el acompañamiento en REAPER.
