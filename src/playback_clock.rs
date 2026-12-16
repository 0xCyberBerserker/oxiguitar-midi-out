// SPDX-License-Identifier: GPL-3.0-or-later

//! Publish score time for a local DAW backing track, off the audio callback.

use oxiguitar_plugin::Piece;
use rustix::time::{ClockId, clock_gettime};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub(crate) struct PlaybackClock {
    sample: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    selected: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    rate: f64,
}

impl PlaybackClock {
    pub(crate) fn new(path: PathBuf, selected: Arc<AtomicBool>, rate: u32) -> io::Result<Self> {
        let sample = Arc::new(AtomicU64::new(0));
        let running = Arc::new(AtomicBool::new(true));
        let pending = Arc::clone(&sample);
        let live = Arc::clone(&running);
        let worker = thread::Builder::new()
            .name("oxi-playback-clock".into())
            .spawn(move || {
                let nonce = clock_gettime(ClockId::Monotonic);
                let staging = path.with_extension(format!(
                    "{}-{}-{}.tmp",
                    std::process::id(),
                    nonce.tv_sec,
                    nonce.tv_nsec
                ));
                let mut last = 0;
                while live.load(Ordering::Acquire) {
                    let value = pending.load(Ordering::Acquire);
                    if value != last {
                        let time = clock_gettime(ClockId::Monotonic);
                        let stamp = time.tv_sec as u64 * 1000 + time.tv_nsec as u64 / 1_000_000;
                        let position = value >> 16;
                        let speed = value & 0xffff;
                        let _ = write_sample(&path, &staging, stamp, position, speed);
                        last = value;
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                // A watchdog silences a stale snapshot if a stream disappears.
            })?;
        Ok(Self {
            sample,
            running,
            selected,
            worker: Some(worker),
            rate: f64::from(rate),
        })
    }

    pub(crate) fn observe(&self, piece: &Piece<'_, '_>) {
        let value =
            if self.selected.load(Ordering::Relaxed) && piece.step() > 0.0 && piece.time() >= 0.0 {
                let position = (piece.time() * 1000.0).round().clamp(0.0, u32::MAX.into()) as u64;
                let speed = (piece.step() * self.rate * 1000.0)
                    .round()
                    .clamp(1.0, 2000.0) as u64;
                (position << 16) | speed
            } else {
                0
            };
        self.sample.store(value, Ordering::Release);
    }
}

impl Drop for PlaybackClock {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn write_sample(
    path: &std::path::Path,
    staging: &std::path::Path,
    stamp: u64,
    position: u64,
    speed: u64,
) -> io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(staging)?;
    let result = writeln!(file, "{stamp} {position} {speed}");
    drop(file);
    if let Err(error) = result.and_then(|()| std::fs::rename(staging, path)) {
        let _ = std::fs::remove_file(staging);
        return Err(error);
    }
    Ok(())
}
