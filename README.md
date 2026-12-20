# OxiGuitar MIDI Out

## English

Press Play in OxiGuitar to play your DAW's guitar and drum instruments over live MIDI. This Linux plugin runs on OxiGuitar 0.29.0, SDK 3.3. Each sounding guitar string can bend independently. Percussion uses MIDI channel 10.

Build with Rust 1.99+, Cargo, Bash, GNU tar, pkg-config and the ALSA development files. The Flatpak scripts use Python 3. Install OxiGuitar with its Guitar Pro and PipeWire extensions. From the repository directory, run:

```bash
./scripts/build.sh
./scripts/install-flatpak.sh
./scripts/open-flatpak.sh fixtures/two-strings-and-kit.gp5
```

The installable package is `dist/oxiguitar-midi-out.oxp`. Connect **OxiGuitar MIDI Direct** to a monitored MIDI input in your DAW and press Space. The separate live profile keeps OxiGuitar's ordinary editor available. For a persistent port use `--bridge`. For a prepared local REAPER receiver use `--reaper`. [User manual](manual_usuario.md) · [REAPER setup](tools/reaper.md) · [Test score](fixtures/README.md)

On CachyOS with the official OxiGuitar 0.29.3 Flatpak, the PulseAudio socket permission exposes `/dev/snd/seq` to the app. Direct ALSA needs read and write access to that device. If the device is unavailable in your sandbox, use `--bridge` with the host ALSA sequencer.

On an OxiGuitar build with playback events and the export barrier from [PR #425](https://github.com/mateusrdp/oxiguitar/pull/425), the Flatpak launcher enables live-only MIDI automatically from 0.29.4. For a manually launched desktop build, set `OXIGUITAR_MIDI_PLAYBACK_EVENTS=1`. Leave this unset on older builds and when using the CLI. Tracks assigned to MIDI Out are silent in audio exports. Keep using the REAPER backing script for score sync.

## Español

Pulsa Play en OxiGuitar para tocar la guitarra y la batería de tu DAW por MIDI en directo. Este plugin para Linux funciona con OxiGuitar 0.29.0 y SDK 3.3. Cada cuerda puede hacer un bend independiente. La batería usa el canal MIDI 10.

Para compilar necesitas Rust 1.99 o posterior, Cargo, Bash, GNU tar, pkg-config y los archivos de desarrollo ALSA. Los scripts de Flatpak utilizan Python 3. Instala OxiGuitar con los complementos Guitar Pro y PipeWire y ejecuta los tres comandos anteriores desde la carpeta del repositorio.

El paquete instalable es `dist/oxiguitar-midi-out.oxp`. Conecta **OxiGuitar MIDI Direct** a una entrada MIDI monitorizada de tu DAW y pulsa Espacio. El lanzador abre un perfil de directo independiente del editor habitual. Usa `--bridge` para crear un puerto persistente o `--reaper` para conectar una sesión de REAPER ya preparada. [Manual de uso](manual_usuario.md) · [Configuración de REAPER](tools/reaper.md) · [Tablatura de prueba](fixtures/README.md)

En CachyOS, el permiso del socket de PulseAudio del Flatpak oficial de OxiGuitar 0.29.3 expone `/dev/snd/seq` a la aplicación. La salida ALSA directa necesita acceso de lectura y escritura a ese dispositivo. Si el dispositivo no está disponible en el sandbox, usa `--bridge` con el secuenciador ALSA del equipo.

En una compilación de OxiGuitar con los eventos de reproducción y la espera antes de exportar del [PR #425](https://github.com/mateusrdp/oxiguitar/pull/425), el lanzador Flatpak activa automáticamente el MIDI solo en directo desde la versión 0.29.4. Si abres la aplicación de escritorio manualmente, define `OXIGUITAR_MIDI_PLAYBACK_EVENTS=1`. Déjalo sin definir en versiones anteriores y al usar la CLI. Las pistas asignadas a MIDI Out quedan en silencio al exportar audio. Conserva el script de acompañamiento de REAPER para sincronizar la partitura.

[OxiGuitar 0.29.0](https://github.com/mateusrdp/oxiguitar/releases/tag/v0.29.0) · [SDK 3.3](https://github.com/mateusrdp/oxiguitar/blob/v0.29.0/crates/oxiguitar-plugin-api/src/realtime.rs)

GPL-3.0-or-later · Made with 🖤 in Barcelona City 🇪🇸
