// SPDX-License-Identifier: GPL-3.0-or-later

//! One public ALSA Sequencer port per plugin. Worker threads serialize
//! individual sends and ownership transitions; the audio thread never locks.

use crate::performance::Performance;
use midir::os::unix::VirtualOutput;
use midir::{MidiOutput, MidiOutputConnection};
use std::io;
use std::sync::Mutex;

const NAME: &str = "OxiGuitar MIDI Direct";

pub(crate) struct DirectPort {
    state: Mutex<Output>,
}

struct Output {
    connection: MidiOutputConnection,
    performance: Performance,
}

impl DirectPort {
    pub(crate) fn new() -> io::Result<Self> {
        let connection = MidiOutput::new(NAME)
            .map_err(io::Error::other)?
            .create_virtual(NAME)
            .map_err(|e| io::Error::other(e.to_string()))?;
        Ok(Self {
            state: Mutex::new(Output {
                connection,
                performance: Performance::default(),
            }),
        })
    }

    pub(crate) fn send(&self, id: &mut Option<u64>, msg: [u8; 3]) -> io::Result<()> {
        let mut output = self
            .state
            .lock()
            .map_err(|_| io::Error::other("MIDI output poisoned"))?;
        let Output {
            connection,
            performance,
        } = &mut *output;
        let mut send = |bytes: [u8; 3]| connection.send(&bytes).map_err(io::Error::other);
        performance.forward(id, msg, &mut send)
    }
}
