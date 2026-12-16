// SPDX-License-Identifier: GPL-3.0-or-later

use crate::wire::RELEASE;
use std::io;

/// Multiple prepared instruments can overlap. An idle client never owns the
/// port. A newly sounding client takes over; an older cleanup cannot cut it.
#[derive(Default)]
pub(crate) struct Performance {
    issued: u64,
    owner: Option<u64>,
    channels: u16,
    notes: [u128; 16],
}

impl Performance {
    pub(crate) fn forward(
        &mut self,
        session: &mut Option<u64>,
        msg: [u8; 3],
        send: &mut impl FnMut([u8; 3]) -> io::Result<()>,
    ) -> io::Result<()> {
        if msg == RELEASE {
            if let Some(id) = session.take() {
                self.end(id, send)?;
            }
        } else {
            let id = *session.get_or_insert_with(|| self.session());
            self.message(id, msg, send)?;
        }
        Ok(())
    }

    fn session(&mut self) -> u64 {
        // Only a performance that actually sends a message can preempt an older
        // one. IDs remain ordered after an owner releases the shared port.
        self.issued += 1;
        self.issued
    }

    fn message(
        &mut self,
        client: u64,
        msg: [u8; 3],
        send: &mut impl FnMut([u8; 3]) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.owner != Some(client) {
            if client < self.issued {
                return Ok(());
            }
            self.silence(send)?;
            self.owner = Some(client);
        }
        send(msg)?;
        let channel = usize::from(msg[0] & 15);
        self.channels |= 1 << channel;
        match (msg[0] >> 4, msg[1], msg[2]) {
            (0x8, key, _) | (0x9, key, 0) => self.notes[channel] &= !(1 << key),
            (0x9, key, _) => self.notes[channel] |= 1 << key,
            (0xb, 120 | 123, _) => self.notes[channel] = 0,
            _ => {}
        }
        Ok(())
    }

    fn end(
        &mut self,
        client: u64,
        send: &mut impl FnMut([u8; 3]) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.owner == Some(client) {
            self.silence(send)?;
        }
        Ok(())
    }

    pub(crate) fn silence(
        &mut self,
        send: &mut impl FnMut([u8; 3]) -> io::Result<()>,
    ) -> io::Result<()> {
        for channel in 0..16u8 {
            if self.channels & (1 << channel) == 0 {
                continue;
            }
            send([0xb0 | channel, 64, 0])?;
            let held = &mut self.notes[usize::from(channel)];
            while *held != 0 {
                let key = held.trailing_zeros() as u8;
                send([0x80 | channel, key, 0])?;
                *held &= *held - 1;
            }
            send([0xb0 | channel, 123, 0])?;
            send([0xb0 | channel, 120, 0])?;
            send([0xe0 | channel, 0, 64])?;
        }
        self.channels = 0;
        self.owner = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preemption_releases_notes_and_ignores_stale_disconnect() {
        let mut performance = Performance::default();
        let mut all = Vec::new();
        let mut collect = |msg| {
            all.push(msg);
            Ok(())
        };
        let first = performance.session();
        performance
            .message(first, [0x90, 30, 90], &mut collect)
            .unwrap();
        let second = performance.session();
        performance
            .message(second, [0x99, 36, 110], &mut collect)
            .unwrap();
        performance.end(1, &mut collect).unwrap();
        assert_eq!(performance.owner, Some(2));
        assert_eq!(performance.notes[9], 1 << 36);
        performance.end(2, &mut collect).unwrap();
        performance
            .message(first, [0x90, 50, 100], &mut collect)
            .unwrap();
        assert!(!all.contains(&[0x90, 50, 100]));
        assert!(all.contains(&[0x80, 30, 0]));
        assert!(all.contains(&[0x89, 36, 0]));
    }
}
