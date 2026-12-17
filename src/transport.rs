// SPDX-License-Identifier: GPL-3.0-or-later

//! The renderer writes frame-stamped, fixed-size events into an SPSC queue.
//! A worker handles wall-clock scheduling, the socket, and all error recovery.

use crate::direct::DirectPort;
use crate::wire::{FRAME_LEN, GREETING, MAX_AGE_MS, RELEASE, clock_ms, connect_nonblocking};
use rtrb::{Consumer, Producer, RingBuffer};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const QUEUE_SIZE: usize = 8192;
const POLL: Duration = Duration::from_micros(500);
const IDLE_POLL: Duration = Duration::from_millis(3);
const RETRY: Duration = Duration::from_millis(100);
const LATE_REANCHOR: Duration = Duration::from_millis(12);

#[derive(Clone, Copy)]
struct Event {
    epoch: u64,
    playback_generation: u64,
    frame: u64,
    data: [u8; 3],
}

/// One atomic snapshot keeps the play flag and its generation consistent.
/// Each Stop invalidates the previous performance, even if the worker has
/// not yet observed it. The next Play admits notes rendered just before it.
#[derive(Default)]
pub(crate) struct PlaybackGate(AtomicU64);

#[derive(Clone, Copy)]
struct PlaybackSnapshot {
    generation: u64,
    playing: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Delivery {
    Hold,
    Send,
    Discard,
}

impl PlaybackGate {
    pub(crate) fn update(&self, playing: bool) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                ((current & 1 != 0) != playing).then(|| current.wrapping_add(1))
            });
    }

    fn snapshot(&self) -> PlaybackSnapshot {
        let value = self.0.load(Ordering::Acquire);
        PlaybackSnapshot {
            generation: value >> 1,
            playing: value & 1 != 0,
        }
    }

    pub(crate) fn playing(&self) -> bool {
        self.snapshot().playing
    }
}

impl PlaybackSnapshot {
    fn delivery(self, generation: u64) -> Delivery {
        if self.generation != generation {
            Delivery::Discard
        } else if self.playing {
            Delivery::Send
        } else {
            Delivery::Hold
        }
    }
}

#[derive(Default)]
struct State {
    epoch: AtomicU64,
    closing: AtomicBool,
    produced: AtomicU64,
    longest_piece: AtomicU64,
}

impl State {
    fn invalidate(&self, old: u64) {
        let _ = self.epoch.compare_exchange(
            old,
            old.wrapping_add(1),
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

pub(crate) struct Transport {
    queue: Producer<Event>,
    state: Arc<State>,
    playback: Option<Arc<PlaybackGate>>,
    playback_generation: u64,
    worker: Option<JoinHandle<()>>,
    frame: u64,
    epoch: u64,
}

impl Transport {
    /// Called by the host while preparing, off the audio thread. An idle
    /// instrument never claims the bridge. The first message opens the session.
    pub(crate) fn open(
        socket: &Path,
        sample_rate: u32,
        playback: Option<Arc<PlaybackGate>>,
    ) -> io::Result<Self> {
        Self::start(
            Destination::Bridge(socket.to_owned()),
            sample_rate,
            playback,
        )
    }

    pub(crate) fn direct(
        port: Arc<DirectPort>,
        sample_rate: u32,
        playback: Option<Arc<PlaybackGate>>,
    ) -> io::Result<Self> {
        Self::start(Destination::Direct(port), sample_rate, playback)
    }

    fn start(
        destination: Destination,
        sample_rate: u32,
        playback: Option<Arc<PlaybackGate>>,
    ) -> io::Result<Self> {
        if sample_rate == 0 {
            return Err(io::Error::other("MIDI output needs a nonzero sample rate"));
        }
        let (queue, consumer) = RingBuffer::new(QUEUE_SIZE);
        let state = Arc::new(State::default());
        let worker_state = Arc::clone(&state);
        let worker_playback = playback.clone();
        let playback_generation = playback
            .as_ref()
            .map_or(0, |gate| gate.snapshot().generation);
        let worker = thread::Builder::new()
            .name("oxi-midi-out".into())
            .spawn(move || {
                dispatch(
                    destination,
                    consumer,
                    worker_state,
                    worker_playback,
                    sample_rate,
                )
            })?;
        Ok(Self {
            queue,
            state,
            playback,
            playback_generation,
            worker: Some(worker),
            frame: 0,
            epoch: 0,
        })
    }

    /// Check once before mapping each piece. On loss, discard local note,
    /// keyswitch and pitch configuration state: the bridge silences the old
    /// connection and the next note must initialize its channel afresh.
    #[inline]
    pub(crate) fn needs_reset(&mut self) -> bool {
        let epoch = self.state.epoch.load(Ordering::Acquire);
        let generation = self
            .playback
            .as_ref()
            .map_or(0, |gate| gate.snapshot().generation);
        let reset = self.epoch != epoch || self.playback_generation != generation;
        self.playback_generation = generation;
        self.epoch = epoch;
        reset
    }

    #[inline]
    pub(crate) fn emit(&mut self, offset_frames: u32, data: [u8; 3]) {
        if self.epoch != self.state.epoch.load(Ordering::Acquire) {
            return;
        }
        let event = Event {
            epoch: self.epoch,
            playback_generation: self.playback_generation,
            frame: self.frame.saturating_add(u64::from(offset_frames)),
            data,
        };
        if self.queue.push(event).is_err() {
            // The ring might be full of Note Ons. Use an out-of-band epoch:
            // a panic must succeed even when there is no space for a Note Off.
            self.state.invalidate(self.epoch);
        }
    }

    /// End a performance after the host's ordered ALL_OFF. Frames in the
    /// next loop may start immediately, through the same connection.
    #[inline]
    pub(crate) fn release(&mut self) {
        self.emit(0, RELEASE);
    }

    #[inline]
    pub(crate) fn advance(&mut self, frames: usize) {
        let n = frames as u64;
        self.frame = self.frame.saturating_add(n);
        if n > self.state.longest_piece.load(Ordering::Relaxed) {
            self.state.longest_piece.store(n, Ordering::Relaxed);
        }
        self.state.produced.store(self.frame, Ordering::Release);
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        // The SDK destroys prepared instruments off the audio thread. Joining
        // also guarantees the worker exits before the native library unloads.
        self.state.closing.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

enum Destination {
    Bridge(PathBuf),
    Direct(Arc<DirectPort>),
}

enum Link {
    Bridge(UnixStream),
    Direct(Arc<DirectPort>, Option<u64>),
}

impl Destination {
    fn connect(&self) -> io::Result<Link> {
        match self {
            Self::Direct(port) => Ok(Link::Direct(Arc::clone(port), None)),
            Self::Bridge(path) => {
                let mut socket = connect_nonblocking(path)?;
                socket.set_nonblocking(false)?;
                socket.set_read_timeout(Some(Duration::from_millis(200)))?;
                let mut greeting = [0; GREETING.len()];
                socket.read_exact(&mut greeting)?;
                if &greeting != GREETING {
                    return Err(io::Error::other("unexpected MIDI bridge greeting"));
                }
                socket.set_nonblocking(true)?;
                Ok(Link::Bridge(socket))
            }
        }
    }
}

impl Link {
    fn send(&mut self, data: [u8; 3]) -> io::Result<()> {
        match self {
            Self::Direct(port, id) => port.send(id, data),
            Self::Bridge(socket) => {
                let mut frame = [0; FRAME_LEN];
                frame[..8].copy_from_slice(&clock_ms().to_le_bytes());
                frame[8..].copy_from_slice(&data);
                socket.write_all(&frame)
            }
        }
    }

    fn disconnected(&mut self) -> bool {
        let Self::Bridge(socket) = self else {
            return false;
        };
        // There are no further bridge-to-renderer frames after the greeting.
        match socket.read(&mut [0]) {
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => false,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => false,
            _ => true,
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Self::Direct(port, id) = self {
            let _ = port.send(id, RELEASE);
        }
        // EOF on the Unix stream performs the same cleanup in the bridge.
    }
}

#[derive(Clone, Copy)]
struct Clock {
    frame: u64,
    wall: Instant,
}

impl Clock {
    fn deadline(&self, frame: u64, rate: u32) -> Instant {
        let seconds = (frame.saturating_sub(self.frame)) as f64 / f64::from(rate);
        self.wall + Duration::from_secs_f64(seconds)
    }
}

fn dispatch(
    destination: Destination,
    mut queue: Consumer<Event>,
    state: Arc<State>,
    playback: Option<Arc<PlaybackGate>>,
    rate: u32,
) {
    let mut socket: Option<Link> = None;
    let mut clock: Option<Clock> = None;
    let mut pending: Option<Event> = None;
    let mut epoch = 0;
    let mut generation = playback
        .as_ref()
        .map_or(0, |gate| gate.snapshot().generation);
    let mut pending_since = Instant::now();
    let mut reconnect = None;
    let mut last_io = Instant::now();
    let mut next_health = last_io + RETRY;
    while !state.closing.load(Ordering::Acquire) {
        let now = Instant::now();
        let current = state.epoch.load(Ordering::Acquire);
        let latest_generation = playback
            .as_ref()
            .map_or(0, |gate| gate.snapshot().generation);
        if current != epoch || latest_generation != generation {
            // EOF at the bridge terminates any notes we already sent.
            socket = None;
            clock = None;
            if current != epoch
                || pending.is_some_and(|event| event.playback_generation != latest_generation)
            {
                pending = None;
            }
            epoch = current;
            generation = latest_generation;
        }
        if now >= next_health {
            if socket.as_mut().is_some_and(Link::disconnected) {
                socket = None;
                state.invalidate(epoch);
                reconnect = Some(now + RETRY);
                continue;
            }
            next_health = now + RETRY;
        }
        if let Some(next) = reconnect {
            // Never replay queued notes that were played while disconnected.
            for _ in 0..queue.slots() {
                let _ = queue.pop();
            }
            if now < next {
                thread::sleep(IDLE_POLL);
                continue;
            }
            match destination.connect() {
                Ok(new) => {
                    state.invalidate(epoch);
                    epoch = state.epoch.load(Ordering::Acquire);
                    socket = Some(new);
                    clock = None;
                    reconnect = None;
                }
                Err(_) => reconnect = Some(now + RETRY),
            }
            continue;
        }
        if pending.is_none() {
            pending = queue.pop().ok();
            pending_since = now;
        }
        let Some(event) = pending else {
            let delay = if now.duration_since(last_io) > RETRY {
                IDLE_POLL
            } else {
                POLL
            };
            thread::sleep(delay);
            continue;
        };
        if event.epoch != epoch {
            pending = None;
            continue;
        }
        let age_limit = (u64::from(rate) * MAX_AGE_MS / 1000)
            .max(2 * state.longest_piece.load(Ordering::Relaxed));
        if state
            .produced
            .load(Ordering::Acquire)
            .saturating_sub(event.frame)
            > age_limit
        {
            // The producer kept playing while our worker stalled. Discard its
            // entire generation, including queued Note Ons from before the stall.
            state.invalidate(epoch);
            continue;
        }
        if let Some(gate) = &playback {
            let live = gate.snapshot();
            if live.generation != generation {
                continue;
            }
            match live.delivery(event.playback_generation) {
                Delivery::Discard => {
                    pending = None;
                    continue;
                }
                Delivery::Hold => {
                    if now.duration_since(pending_since) >= Duration::from_millis(MAX_AGE_MS) {
                        state.invalidate(epoch);
                    } else {
                        thread::sleep(POLL);
                    }
                    continue;
                }
                Delivery::Send => {}
            }
        }
        if socket.is_none() {
            if event.data == RELEASE {
                pending = None;
                continue;
            }
            match destination.connect() {
                Ok(new) => {
                    socket = Some(new);
                    // The connection's first event sets the wall-clock phase.
                    // Keep the event through the handshake, even on first play.
                    clock = Some(Clock {
                        frame: event.frame,
                        wall: Instant::now(),
                    });
                }
                Err(_) => {
                    state.invalidate(epoch);
                    reconnect = Some(now + RETRY);
                }
            }
            continue;
        }
        let origin = clock.get_or_insert(Clock {
            frame: event.frame,
            wall: now,
        });
        let due = origin.deadline(event.frame, rate);
        if due.saturating_duration_since(now)
            > Duration::from_secs_f64(age_limit as f64 / f64::from(rate))
        {
            // A faster-than-real-time render cannot drive physical MIDI.
            // Abort this batch instead of queuing an audible backlog.
            state.invalidate(epoch);
            continue;
        }
        if now.saturating_duration_since(due) > LATE_REANCHOR {
            // A suspended device may resume with the same sample counter.
            *origin = Clock {
                frame: event.frame,
                wall: now,
            };
        } else if let Some(remaining) = due.checked_duration_since(now)
            && !remaining.is_zero()
        {
            thread::sleep(remaining.min(POLL));
            continue;
        }
        if playback.as_ref().is_some_and(|gate| {
            gate.snapshot().delivery(event.playback_generation) != Delivery::Send
        }) {
            continue;
        }
        if let Some(link) = socket.as_mut()
            && link.send(event.data).is_err()
        {
            state.invalidate(epoch);
            reconnect = Some(now + RETRY);
        }
        if event.data == RELEASE {
            clock = None;
        }
        last_io = now;
        pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_offsets_and_idle_frames_preserve_time() {
        let clock = Clock {
            frame: 100,
            wall: Instant::now(),
        };
        assert_eq!(
            clock.deadline(580, 48_000) - clock.wall,
            Duration::from_millis(10)
        );
    }

    #[test]
    fn playback_gate_holds_startup_notes_and_discards_the_stopped_generation() {
        let gate = PlaybackGate::default();
        let initial = gate.snapshot();
        assert_eq!(initial.delivery(initial.generation), Delivery::Hold);
        gate.update(true);
        assert_eq!(gate.snapshot().delivery(initial.generation), Delivery::Send);
        gate.update(true);
        assert_eq!(gate.snapshot().delivery(initial.generation), Delivery::Send);
        gate.update(false);
        let stopped = gate.snapshot();
        assert_eq!(stopped.delivery(initial.generation), Delivery::Discard);
        assert_eq!(stopped.delivery(stopped.generation), Delivery::Hold);
        gate.update(false);
        gate.update(true);
        assert_eq!(gate.snapshot().delivery(stopped.generation), Delivery::Send);
        assert_eq!(
            gate.snapshot().delivery(initial.generation),
            Delivery::Discard
        );
    }

    #[test]
    fn full_ring_suppresses_the_rest_of_a_broken_batch() {
        let (queue, mut consumer) = RingBuffer::new(1);
        let mut transport = Transport {
            queue,
            state: Arc::new(State::default()),
            playback: None,
            playback_generation: 0,
            worker: None,
            frame: 17,
            epoch: 0,
        };
        transport.emit(0, [0x90, 30, 80]);
        transport.emit(1, [0x80, 30, 0]);
        let old = consumer.pop().unwrap();
        transport.release();
        assert!(consumer.is_empty());
        assert!(transport.needs_reset());
        assert!(!transport.needs_reset());
        transport.advance(48);
        transport.emit(2, [0x90, 31, 90]);
        let new = consumer.pop().unwrap();
        assert_ne!(old.epoch, new.epoch);
        assert_eq!(new.frame, 67);
    }

    #[test]
    fn reconnect_drops_outage_notes_and_preserves_the_next_first_note() {
        use std::os::unix::net::UnixListener;
        use std::sync::mpsc;
        use std::time::{SystemTime, UNIX_EPOCH};
        use std::{env, fs, process};

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!("oxi-midi-{}-{unique}.sock", process::id()));
        let mut transport = Transport::open(&path, 48_000, None).unwrap();
        fn wait_reset(transport: &mut Transport) {
            let end = Instant::now() + Duration::from_secs(3);
            while !transport.needs_reset() {
                assert!(Instant::now() < end, "transport never signaled recovery");
                thread::sleep(Duration::from_millis(1));
            }
        }
        transport.emit(0, [0x90, 31, 60]);
        wait_reset(&mut transport);
        transport.emit(0, [0x90, 32, 60]);
        let listener = UnixListener::bind(&path).unwrap();
        let (tx, rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            client.write_all(GREETING).unwrap();
            let mut messages = Vec::new();
            for _ in 0..3 {
                let mut frame = [0; FRAME_LEN];
                client.read_exact(&mut frame).unwrap();
                messages.extend_from_slice(&frame[8..]);
            }
            tx.send(messages).unwrap();
        });
        wait_reset(&mut transport);
        transport.emit(0, [0x90, 33, 60]);
        transport.advance(48);
        transport.emit(0, [0x80, 33, 0]);
        transport.release();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(3)).unwrap(),
            [0x90, 33, 60, 0x80, 33, 0, 0xff, 0, 0]
        );
        server.join().unwrap();
        fs::remove_file(path).unwrap();
    }
}
