// SPDX-License-Identifier: GPL-3.0-or-later

//! Local stream protocol. The bridge greets each renderer. Each message then
//! carries its kernel-clock timestamp (u64 LE milliseconds) and three MIDI
//! bytes. An expired frame cannot resurrect a note after a receiver stall.

use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use rustix::time::{ClockId, clock_gettime};
use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;

pub(crate) const GREETING: &[u8; 8] = b"OXIMIDI2";
pub(crate) const FRAME_LEN: usize = 11;
pub(crate) const MAX_AGE_MS: u64 = 250;
pub(crate) const RELEASE: [u8; 3] = [0xff, 0, 0];

pub(crate) fn clock_ms() -> u64 {
    let now = clock_gettime(ClockId::Boottime);
    now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000
}

pub(crate) fn connect_nonblocking(path: &Path) -> io::Result<UnixStream> {
    // A full Unix accept backlog must never pin plugin unload or bridge startup.
    let fd = net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
        None,
    )?;
    net::connect(&fd, &SocketAddrUnix::new(path)?)?;
    Ok(UnixStream::from(fd))
}
