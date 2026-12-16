# REAPER receiver

## English

Start the MIDI bridge, open a REAPER project and enable its input in **Preferences → Audio → MIDI Inputs**. In the PipeWire graph, connect the OxiGuitar MIDI source to the REAPER MIDI input. OxiGuitar owns Play, Stop and looping. REAPER can stay stopped.

- Make a parent track with Neural DSP Archetype Gojira. Add one child track per melodic MIDI channel you need, using a separate sfizz with the same METAL-GTX SFZ on each. Select the bridge input and the intended channel on each child. This gives each string its own pitch wheel and keyswitch state. The first nine strings normally use channels 1 through 9. Channels 11 through 16 can also carry melodic notes.
- Add a drum track outside the guitar folder and select the bridge input on channel 10. For the Matt Halpern P V factory layout, copy `gm-to-pv.jsfx` to `Effects/OxiGuitar/` inside the REAPER resource folder. Insert it before KONTRA and load your own P V kit. The map translates rock-kit GM keys to P V and sends them to the instrument on channel 1. It covers kick, snare, toms, hi-hats, crashes, ride, splash and china.
- For each instrument input, enable monitoring and arm the track with **Record: disable (input monitoring only)**. Save the project. During practice, clips and REAPER transport playback are optional.

METAL-GTX Lite sustain and mute patches cover MIDI note 30 (F♯1). The optional METAL-GTX articulation profile selects the `Sus_PBR12` patch for bends with a ±12-semitone wheel. Notes below a virtual instrument's recorded range need a different patch or deliberate transposition. The amp belongs after sfizz.

### Linux launcher

On a cold start REAPER checks the expected RPP, its track count, the audio engine, a monitored MIDI input and the parameters of any active Gojira instance. The launcher then connects the selected audio and MIDI ports, confirms the connections to REAPER and waits for its final acknowledgment before opening OxiGuitar. Each handshake belongs to the current process. The default timeout is 300 seconds, configurable with `OXI_REAPER_READY_TIMEOUT`.

For an empty practice receiver with sampled instruments, create an empty file named `prime-empty` in the receiver directory. On a cold start, after routing, REAPER runs two empty Play/Stop cycles. Each starts only when the project is stopped, contains zero media items and every armed track has a MIDI input with recording disabled. Each waits for at least 4.1 seconds of playback-clock movement and positive region and sample counters wherever active sfizz instances expose them. Both cycles share the startup timeout. REAPER restores the edit cursor after each Stop and signals readiness after the second. Other projects retain their current transport state.

When the same directory also contains `keep-transport-running`, the live receiver stays in Play after the second warm-up. Use this for instruments that need a moving host transport, such as the tested KONTRA setup. OxiGuitar still owns song playback. The receiver's armed tracks have recording disabled. An optional backing item starts muted and follows the score at 100% speed. The host can stay in Play during a pause so KONTRA is ready for the next note.

For the backing option, `backing-source` contains the absolute path of the only media item, at project time zero on an unarmed track. Save it muted. `backing-score` holds the absolute score path, artist and title on three lines. The launcher uses that score by default and the clock is active only while the matching score plays.

`reaper-receiver.sh` starts or reconnects a dedicated REAPER instance through the user's systemd manager. It needs Bash, `pw-link`, REAPER configured for PipeWire JACK and a running bridge. Set `REAPER_BIN` to your REAPER wrapper when needed. The default source is `OxiGuitar MIDI Out`. Set `OXI_MIDI_PORT_NAME` to `OxiGuitar MIDI Direct` to select the direct output. The receiver directory defaults to `$XDG_DATA_HOME/oxiguitar-midi-out/reaper`, normally `~/.local/share/oxiguitar-midi-out/reaper`. Set `OXI_REAPER_DIR` to use another location.

Prepare your own session under that directory as `OxiGuitar MIDI Out.RPP` and use a separate `profile/reaper.ini` with `jack_client=OxiGuitar-REAPER`, `jack_midiins=1` and `midiins=1` under `[reaper]`. Assign the track inputs to **MIDI Input 1**. Copy the drum JSFX to this profile's Effects folder and load licensed instruments from their local installations. To use a particular stereo speaker pair, put its PipeWire node name on one line in `speaker-node`, or supply `OXI_REAPER_SINK`.

To monitor a guitar, put its exact PipeWire capture port from `pw-link -o` on one line in `guitar-input`. The receiver assigns it to mono input 2. Arm the guitar track with **Record: disable (input monitoring only)** and monitoring enabled. The launcher can open the project if the interface is unplugged.

```bash
./tools/reaper-receiver.sh
```

For silent integration testing, prepare `QA/OxiGuitar MIDI Out - silent.RPP` containing two string channels plus drums with the **master hardware send at zero**, and use `QA/profile/reaper.ini` with `jack_client=OxiGuitar-REAPER-QA`. Keep both profile and project directories separate from the normal receiver. The launcher runs this instance inside Xvfb, disconnects its physical audio outputs and writes track levels, peak holds, input and FX details to `$XDG_RUNTIME_DIR/oxiguitar-midi-out-qa.tsv`. An optional startup Lua script overrides the level probe. Close the QA instance after testing.

```bash
./tools/reaper-receiver.sh --silent
systemctl --user stop oxiguitar-reaper-qa
```

Run `lua tools/tests/reaper-ready.lua` from the repository root to check the startup handshake, both Play/Stop cycles and their shared timeout in memory.

## Español

Arranca el puente MIDI, abre el proyecto de REAPER y habilita su entrada en **Preferencias → Audio → Entradas MIDI**. En el grafo PipeWire conecta la fuente MIDI de OxiGuitar con la entrada MIDI de REAPER. Play, Stop y los bucles se controlan desde OxiGuitar. REAPER puede permanecer detenido.

- Crea una pista carpeta con Neural DSP Archetype Gojira. Añade una pista hija por cada canal MIDI melódico que necesites, con una instancia de sfizz y el mismo SFZ de METAL-GTX en cada una. En cada hija elige la entrada del puente y su canal correspondiente. Así cada cuerda conserva su propio bend y su propia articulación. Las primeras nueve cuerdas suelen usar los canales del 1 al 9. Los canales del 11 al 16 también pueden llevar notas melódicas.
- Fuera de la carpeta, crea una pista de batería con la entrada del puente en el canal 10. Para el mapa de fábrica de Matt Halpern P V, copia `gm-to-pv.jsfx` a `Effects/OxiGuitar/` en la carpeta de recursos de REAPER. Insértalo antes de KONTRA y carga tu kit P V. El filtro convierte las teclas GM de batería de rock a las de P V y las envía al instrumento por su canal 1. Incluye bombo, caja, toms, charles, crashes, ride, splash y china.
- Habilita la monitorización y arma cada entrada instrumental con **Record: disable (input monitoring only)**. Guarda el proyecto. Puedes practicar con el transporte de REAPER detenido y las pistas vacías.

Los patches de sustain y mute de METAL-GTX Lite cubren la nota MIDI 30 (Fa♯1). El perfil opcional de articulaciones METAL-GTX activa el patch `Sus_PBR12` para bends de ±12 semitonos. Si una nota cae por debajo del rango grabado del instrumento virtual, hace falta otro patch o una transposición intencionada. Coloca el amplificador después de sfizz.

### Lanzador Linux

En el arranque en frío, REAPER comprueba el RPP esperado, su número de pistas, el motor de audio, una entrada MIDI monitorizada y los parámetros de las instancias activas de Gojira. El lanzador conecta las salidas de audio y la entrada MIDI seleccionadas, confirma esas conexiones a REAPER y espera su respuesta antes de abrir OxiGuitar. Cada confirmación pertenece a la instancia actual. El tiempo de espera predeterminado es de 300 segundos, configurable con `OXI_REAPER_READY_TIMEOUT`.

Para un receptor de práctica vacío con instrumentos de muestras, crea un archivo vacío llamado `prime-empty` en la carpeta del receptor. Al arrancar en frío, tras conectar los puertos, REAPER inicia dos ciclos vacíos de Play y Stop. Cada uno empieza solo si el proyecto está parado, contiene cero elementos de medios y todas las pistas armadas reciben MIDI con la grabación deshabilitada. En cada ciclo espera al menos 4,1 segundos de avance real y comprueba que los contadores disponibles de regiones y muestras sean positivos en cada sfizz activo. Los dos ciclos comparten el tiempo de espera. REAPER restaura el cursor tras cada parada y confirma que está listo después de la segunda. Los demás proyectos conservan su estado de transporte.

Si la misma carpeta también contiene `keep-transport-running`, el receptor en directo permanece en Play tras el segundo ciclo. Sirve para instrumentos que necesitan que el transporte avance, como KONTRA en la configuración probada. OxiGuitar sigue controlando el tema. Las pistas armadas tienen la grabación deshabilitada. Una pista de acompañamiento opcional empieza silenciada y sigue la partitura al 100 %. Durante la pausa, REAPER puede seguir en Play para mantener KONTRA listo.

Para el acompañamiento, `backing-source` contiene la ruta absoluta del único elemento de audio, situado al inicio en una pista sin armar. Guárdalo silenciado. En `backing-score` escribe la ruta absoluta de la tablatura, el artista y el título en tres líneas. El lanzador abre esa tablatura por defecto y el reloj solo se activa cuando se reproduce la partitura correspondiente.

`reaper-receiver.sh` arranca o reconecta una instancia dedicada de REAPER mediante systemd de usuario. Requiere Bash, `pw-link`, REAPER configurado para PipeWire JACK y el puente en marcha. Usa `REAPER_BIN` si necesitas tu propio lanzador de REAPER. La fuente por defecto es `OxiGuitar MIDI Out`. Para la salida directa, asigna `OxiGuitar MIDI Direct` a `OXI_MIDI_PORT_NAME`. La carpeta por defecto es `$XDG_DATA_HOME/oxiguitar-midi-out/reaper`, habitualmente `~/.local/share/oxiguitar-midi-out/reaper`. Puedes elegir otra con `OXI_REAPER_DIR`.

Guarda tu sesión en esa carpeta como `OxiGuitar MIDI Out.RPP`. Utiliza un `profile/reaper.ini` independiente con `jack_client=OxiGuitar-REAPER`, `jack_midiins=1` y `midiins=1` en la sección `[reaper]`. Asigna las pistas a **MIDI Input 1**. Copia el JSFX de batería a Effects de ese perfil y carga tus instrumentos con licencia desde su instalación local. Para seleccionar una pareja de altavoces concreta, escribe el nombre de su nodo PipeWire en una sola línea en `speaker-node`, o usa `OXI_REAPER_SINK`.

Para monitorizar una guitarra, escribe en `guitar-input` el puerto exacto de captura que muestra `pw-link -o`. El receptor lo asigna a la entrada mono 2. Arma la pista de guitarra con **Record: disable (input monitoring only)** y activa la monitorización. El lanzador puede abrir el proyecto con la interfaz desconectada.

```bash
./tools/reaper-receiver.sh
```

Para pruebas silenciosas, prepara `QA/OxiGuitar MIDI Out - silent.RPP` con dos canales de cuerda y batería, y con el **envío de hardware del máster a cero**. Usa un `QA/profile/reaper.ini` independiente con `jack_client=OxiGuitar-REAPER-QA`. El lanzador abre esta instancia en Xvfb, desconecta las salidas físicas y escribe los niveles actuales y máximos, las entradas y los plugins de cada pista en `$XDG_RUNTIME_DIR/oxiguitar-midi-out-qa.tsv`. Un script Lua opcional sustituye al medidor. Cierra la instancia de prueba al terminar.

```bash
./tools/reaper-receiver.sh --silent
systemctl --user stop oxiguitar-reaper-qa
```

Desde la raíz del repositorio, ejecuta `lua tools/tests/reaper-ready.lua` para comprobar en memoria las confirmaciones de arranque, ambos ciclos de Play y Stop y el tiempo de espera compartido.
