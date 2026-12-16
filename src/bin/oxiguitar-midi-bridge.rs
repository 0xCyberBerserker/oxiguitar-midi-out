// SPDX-License-Identifier: GPL-3.0-or-later

//! Host-side Unix socket to virtual ALSA Sequencer port for OxiGuitar.

#[path = "../performance.rs"]
mod performance;
#[path = "../wire.rs"]
mod wire;

use midir::MidiOutput;
use midir::os::unix::VirtualOutput;
use performance::Performance;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::process::geteuid;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wire::{FRAME_LEN, GREETING, MAX_AGE_MS, RELEASE, clock_ms, connect_nonblocking};

const PORT: &str = "OxiGuitar MIDI Out";

/// A lock covers checking/removing stale sockets and the complete server
/// lifetime. Keep the lock file: unlinking it would race a concurrent startup.
struct Endpoint {
    listener: UnixListener,
    path: PathBuf,
    inode: (u64, u64),
    _lock: File,
}

impl Endpoint {
    fn bind(path: &Path) -> io::Result<Self> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        let metadata = fs::symlink_metadata(parent)?;
        let uid = geteuid().as_raw();
        if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::other(
                "socket directory must be private (mode 0700) and owned by this user",
            ));
        }
        let mut lock_path = path.as_os_str().to_os_string();
        lock_path.push(".lock");
        if let Ok(existing) = fs::symlink_metadata(&lock_path)
            && (!existing.is_file() || existing.uid() != uid)
        {
            return Err(io::Error::other("unexpected MIDI bridge lock file"));
        }
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(lock_path)?;
        lock.try_lock()
            .map_err(|e| io::Error::other(format!("MIDI bridge lock: {e}")))?;
        match fs::symlink_metadata(path) {
            Ok(existing) if existing.file_type().is_socket() && existing.uid() == uid => {
                match connect_nonblocking(path) {
                    Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                        fs::remove_file(path)?
                    }
                    Ok(_) => return Err(io::Error::other("socket already has a listener")),
                    Err(e) => return Err(e),
                }
            }
            Ok(_) => {
                return Err(io::Error::other(
                    "refusing to replace an unexpected socket path",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(path)?;
        let meta = fs::symlink_metadata(path)?;
        let endpoint = Self {
            listener,
            inode: (meta.dev(), meta.ino()),
            path: path.into(),
            _lock: lock,
        };
        fs::set_permissions(path, Permissions::from_mode(0o600))?;
        endpoint.listener.set_nonblocking(true)?;
        Ok(endpoint)
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|m| (m.dev(), m.ino()) == self.inode) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct Peer {
    id: Option<u64>,
    socket: UnixStream,
    frame: [u8; FRAME_LEN],
    count: usize,
    closed: bool,
}

impl Peer {
    fn new(mut socket: UnixStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        socket.write_all(GREETING)?;
        Ok(Self {
            id: None,
            socket,
            frame: [0; FRAME_LEN],
            count: 0,
            closed: false,
        })
    }

    fn forward(
        &mut self,
        performance: &mut Performance,
        send: &mut impl FnMut([u8; 3]) -> io::Result<()>,
    ) -> io::Result<()> {
        // A bounded read per poll keeps other clients and termination responsive.
        let mut bytes = [0; FRAME_LEN * 256];
        let count = match self.socket.read(&mut bytes) {
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(());
            }
            Err(_) => 0,
        };
        if count == 0 {
            self.closed = true;
        }
        for &byte in &bytes[..count] {
            self.frame[self.count] = byte;
            self.count += 1;
            if self.count == self.frame.len() {
                self.count = 0;
                let sent =
                    u64::from_le_bytes(self.frame[..8].try_into().expect("fixed time field"));
                let msg = [self.frame[8], self.frame[9], self.frame[10]];
                if clock_ms().abs_diff(sent) > MAX_AGE_MS {
                    // The receiving process stalled: closing also drops every
                    // remaining frame in its kernel buffer. Never replay it.
                    self.closed = true;
                    break;
                }
                if msg == RELEASE || valid(msg) {
                    performance.forward(&mut self.id, msg, send)?;
                } else {
                    self.closed = true;
                    break;
                }
            }
        }
        if self.closed {
            performance.forward(&mut self.id, RELEASE, send)?;
        }
        Ok(())
    }
}

fn valid([status, first, second]: [u8; 3]) -> bool {
    matches!(status >> 4, 0x8 | 0x9 | 0xb | 0xe) && first < 128 && second < 128
}

fn serve(
    listener: &UnixListener,
    stopped: &AtomicBool,
    performance: &mut Performance,
    send: &mut impl FnMut([u8; 3]) -> io::Result<()>,
) -> io::Result<()> {
    let mut peers: Vec<Peer> = Vec::new();
    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    while !stopped.load(Ordering::Acquire) {
        let mut fds: Vec<_> = std::iter::once(PollFd::new(listener, PollFlags::IN))
            .chain(peers.iter().map(|p| PollFd::new(&p.socket, PollFlags::IN)))
            .collect();
        match poll(&mut fds, Some(&timeout)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => {}
            Err(err) => return Err(err.into()),
        }
        match listener.accept() {
            Ok((socket, _)) => {
                if let Ok(peer) = Peer::new(socket) {
                    peers.push(peer);
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(err) => return Err(err),
        }
        for peer in &mut peers {
            peer.forward(performance, send)?;
        }
        peers.retain(|p| !p.closed);
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let path = args.next().ok_or("usage: oxiguitar-midi-bridge SOCKET")?;
    if path == "--help" || path == "-h" {
        println!(
            "oxiguitar-midi-bridge SOCKET\nCreate a virtual ALSA MIDI port. SOCKET must be inside a private directory."
        );
        return Ok(());
    }
    if args.next().is_some() {
        return Err("usage: oxiguitar-midi-bridge SOCKET".into());
    }
    let stopped = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP] {
        signal_hook::flag::register(signal, Arc::clone(&stopped))?;
    }
    let endpoint = Endpoint::bind(Path::new(&path))?;
    let mut output = MidiOutput::new(PORT)?.create_virtual(PORT)?;
    let mut send = |msg: [u8; 3]| output.send(&msg).map_err(io::Error::other);
    let mut performance = Performance::default();
    println!("{PORT} ready at {}", endpoint.path.display());
    let result = serve(&endpoint.listener, &stopped, &mut performance, &mut send);
    let cleanup = performance.silence(&mut send);
    result.and(cleanup)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffered_messages_expire_and_release_their_owner() {
        let (writer, reader) = UnixStream::pair().unwrap();
        let mut writer = writer;
        let mut peer = Peer::new(reader).unwrap();
        let mut state = Performance::default();
        let mut sent = Vec::new();
        let mut send = |msg| {
            sent.push(msg);
            Ok(())
        };
        let mut frame = [0; FRAME_LEN];
        frame[..8].copy_from_slice(&clock_ms().to_le_bytes());
        frame[8..].copy_from_slice(&[0x90, 30, 96]);
        writer.write_all(&frame[..5]).unwrap();
        peer.forward(&mut state, &mut send).unwrap();
        writer.write_all(&frame[5..]).unwrap();
        peer.forward(&mut state, &mut send).unwrap();
        frame[..8].copy_from_slice(&clock_ms().saturating_sub(MAX_AGE_MS + 50).to_le_bytes());
        frame[8..].copy_from_slice(&[0x90, 41, 96]);
        writer.write_all(&frame).unwrap();
        peer.forward(&mut state, &mut send).unwrap();
        assert!(peer.closed);
        assert!(sent.contains(&[0x90, 30, 96]));
        assert!(sent.contains(&[0x80, 30, 0]));
        assert!(!sent.contains(&[0x90, 41, 96]));
    }

    #[test]
    fn protocol_carries_channel_messages_only() {
        assert!(valid([0xe7, 0, 64]));
        assert!(!valid([0xe7, 128, 64]));
        assert!(!valid([0xf0, 0, 0]));
    }
}
