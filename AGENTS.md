# OxiGuitar MIDI Out

## English

The Linux instrument targets the OxiGuitar 0.29.0 SDK. Keep the public lockfile and the SDK revision in sync. Use Rust 1.99+ and Bash. Run `cargo fmt --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features`, `shellcheck scripts/*.sh` and `scripts/build.sh`. Keep file and device access, allocation, locks, waits and clock reads off the renderer. Exercise stop, reconnect and bends with a real ALSA subscriber when changing transport. Use original test scores. Keep commercial samples and presets out of the repository.

## Español

El instrumento para Linux usa el SDK de OxiGuitar 0.29.0. Mantén sincronizados el fichero de bloqueo y la revisión del SDK. Usa Rust 1.99+ y Bash. Ejecuta las comprobaciones anteriores. El hilo de renderizado debe trabajar sin asignaciones, bloqueos, esperas, lecturas de reloj ni acceso a archivos o dispositivos. Valida parada, reconexión y bends con un suscriptor ALSA real al cambiar el transporte. Usa partituras originales y mantén fuera del repositorio las bibliotecas comerciales y sus presets.
