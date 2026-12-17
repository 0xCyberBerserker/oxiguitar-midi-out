// SPDX-License-Identifier: GPL-3.0-or-later

//! An OxiGuitar instrument that sends score events to a Linux MIDI port.

mod direct;
mod mapping;
mod performance;
mod playback_clock;
mod transport;
mod wire;

use std::ffi::OsStr;
use std::io::{self, ErrorKind as IoErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::{env, fs};

use direct::DirectPort;
use mapping::{Config, Mapper};
use oxiguitar_plugin::api::{message::Prepare, realtime::RtEventKind};
use oxiguitar_plugin::{Error, ErrorKind, Event, Host, Instrument, Level, Piece, Plugin, Renderer};
use playback_clock::PlaybackClock;
use transport::{PlaybackGate, Transport};

/// SDK entry point for the external MIDI instrument.
pub struct MidiOut {
    host: Host,
    backend: Backend,
    sync: Option<ScoreSync>,
    playback: Option<Arc<PlaybackGate>>,
}

struct ScoreSync {
    artist: String,
    title: String,
    selected: Arc<AtomicBool>,
}

enum Backend {
    Direct(Mutex<Option<Arc<DirectPort>>>),
    Bridge,
}

fn port(slot: &Mutex<Option<Arc<DirectPort>>>) -> io::Result<Arc<DirectPort>> {
    let mut slot = slot
        .lock()
        .map_err(|_| io::Error::other("MIDI port unavailable"))?;
    if let Some(port) = &*slot {
        return Ok(Arc::clone(port));
    }
    let port = Arc::new(DirectPort::new()?);
    *slot = Some(Arc::clone(&port));
    Ok(port)
}

impl Plugin for MidiOut {
    fn start(host: Host) -> Result<Self, Error> {
        let backend = match env::var("OXIGUITAR_MIDI_BACKEND").as_deref() {
            Ok("bridge") => Backend::Bridge,
            Ok("direct") | Err(env::VarError::NotPresent) => Backend::Direct(Mutex::default()),
            _ => {
                return Err(Error::new(
                    ErrorKind::Invalid,
                    "OXIGUITAR_MIDI_BACKEND must be direct or bridge",
                ));
            }
        };
        let sync = env::var("OXIGUITAR_SYNC_SCORE").ok().and_then(|value| {
            let (artist, title) = value.split_once('\t')?;
            Some(ScoreSync {
                artist: artist.to_owned(),
                title: title.to_owned(),
                selected: Arc::new(AtomicBool::new(false)),
            })
        });
        Ok(Self {
            host,
            backend,
            sync,
            playback: (env::var("OXIGUITAR_MIDI_PLAYBACK_EVENTS").as_deref() == Ok("1"))
                .then(|| Arc::new(PlaybackGate::default())),
        })
    }

    // Publish the port when the GUI opens a score, before the first downbeat.
    // The CLI uses prepare() directly. The plugin owns the port across edits.
    fn event(&self, event: &Event) {
        if let Some(gate) = &self.playback {
            match event {
                Event::Playback(playback) => gate.update(playback.playing),
                Event::ScoreOpened { .. } | Event::ScoreClosed => gate.update(false),
                _ => {}
            }
        }
        if let Some(sync) = &self.sync {
            match event {
                Event::ScoreOpened { .. } | Event::ScoreChanged { .. } => {
                    let matches = self.host.score().ok().flatten().is_some_and(|(_, score)| {
                        score.info.artist == sync.artist && score.info.title == sync.title
                    });
                    sync.selected.store(matches, Ordering::Relaxed);
                }
                Event::ScoreClosed => sync.selected.store(false, Ordering::Relaxed),
                _ => {}
            }
        }
        if let Event::ScoreOpened { .. } = event
            && let Backend::Direct(ref slot) = self.backend
            && let Err(why) = port(slot)
        {
            self.host.notify(
                Level::Warning,
                format!("MIDI Out: {why}. Try the host bridge / Prueba el puente del host."),
            );
        }
    }

    fn instrument(&self, id: &str) -> Option<&dyn Instrument> {
        (id == "midi-out").then_some(self)
    }
}

fn read_config(path: &Path) -> Result<Config, Error> {
    match fs::read_to_string(path) {
        Ok(contents) => toml::from_str(&contents)
            .map_err(|why| Error::new(ErrorKind::Invalid, format!("{}: {why}", path.display()))),
        Err(why) if why.kind() == IoErrorKind::NotFound => Ok(Config::default()),
        Err(why) => Err(Error::new(
            ErrorKind::Failed,
            format!("{}: {why}", path.display()),
        )),
    }
}

// Flatpak exposes this app-specific runtime directory on both sides of its
// namespace. Native OxiGuitar can use its private plugin data directory.
fn socket_path(data: &Path) -> PathBuf {
    if env::var("FLATPAK_ID").as_deref() == Ok("io.github.mateusrdp.OxiGuitar")
        && let Some(runtime) = env::var_os("XDG_RUNTIME_DIR")
    {
        return PathBuf::from(runtime).join("app/io.github.mateusrdp.OxiGuitar/midi-out.sock");
    }
    data.join("bridge.sock")
}

// SDK 3.3 has no realtime/offline marker. The bundled CLI identifies its
// two audio export modes in argv. The dedicated GUI profile omits exporters.
fn cli_audio_export() -> bool {
    let mut args = env::args_os();
    if !args
        .next()
        .is_some_and(|arg| Path::new(&arg).file_name() == Some(OsStr::new("oxiguitar-cli")))
    {
        return false;
    }
    match args.next().as_deref().and_then(OsStr::to_str) {
        Some("export") => true,
        Some("play") => {
            while let Some(arg) = args.next() {
                match arg.to_str() {
                    Some("--wav") => return true,
                    Some("--from" | "--loop" | "--speed" | "--tracks" | "--device") => {
                        args.next();
                    }
                    _ => {}
                }
            }
            false
        }
        _ => false,
    }
}

impl Instrument for MidiOut {
    fn prepare(&self, prepare: &Prepare) -> Result<Box<dyn Renderer>, Error> {
        if cli_audio_export() {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "MIDI Out is a live instrument. Export audio in the DAW. / Exporta el audio desde el DAW.",
            ));
        }
        let data = self.host.folders()?.data;
        let config = read_config(&data.join("articulations.toml"))?;
        let mapper =
            Mapper::new(prepare, &config).map_err(|why| Error::new(ErrorKind::Invalid, why))?;
        let transport = match self.backend {
            Backend::Direct(ref slot) => port(slot)
                .and_then(|port| Transport::direct(port, prepare.rate, self.playback.clone())),
            Backend::Bridge => {
                Transport::open(&socket_path(&data), prepare.rate, self.playback.clone())
            }
        }
        .map_err(|why| Error::new(ErrorKind::Failed, why.to_string()))?;
        let clock = self.sync.as_ref().and_then(|sync| {
            PlaybackClock::new(
                socket_path(&data).with_file_name("playback-clock"),
                Arc::clone(&sync.selected),
                prepare.rate,
            )
            .ok()
        });
        Ok(Box::new(Output {
            mapper,
            transport,
            clock,
            playback: self.playback.clone(),
        }))
    }
}

struct Output {
    mapper: Mapper,
    transport: Transport,
    clock: Option<PlaybackClock>,
    playback: Option<Arc<PlaybackGate>>,
}

impl Renderer for Output {
    fn render(&mut self, piece: &mut Piece<'_, '_>) {
        if let Some(clock) = &self.clock
            && self.playback.as_ref().is_none_or(|gate| gate.playing())
        {
            clock.observe(piece);
        }
        if self.transport.needs_reset() {
            self.mapper.reset();
        }
        self.mapper
            .render(piece, |offset, bytes| self.transport.emit(offset, bytes));
        let events = piece.events();
        if events.iter().any(|e| e.kind == RtEventKind::ALL_OFF)
            && !events.iter().any(|e| e.kind == RtEventKind::NOTE_ON)
        {
            self.transport.release();
        }
        self.transport.advance(piece.frames());
    }
}

oxiguitar_plugin::export_plugin!(MidiOut);
