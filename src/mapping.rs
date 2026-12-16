// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;

use oxiguitar_plugin::{
    Piece,
    api::{
        message::Prepare,
        realtime::{PitchPoint, RtEventKind, RtNote, attack, flags, harmonic, sound},
    },
};
use serde::Deserialize;

// MIDI channels are zero based on the wire. Leave channel 10 to the drum kit.
const MELODIC: [u8; 15] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15];
const DRUMS: u8 = 9;
const BASS_LANE: usize = MELODIC.len() - 1;
const CENTER: u16 = 8192;

/// All parsing and table construction take place during instrument preparation.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub bend_range_semitones: u8,
    dedicated_bass: bool,
    keyswitches: BTreeMap<Articulation, u8>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bend_range_semitones: 2,
            dedicated_bass: false,
            keyswitches: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Articulation {
    PalmMute,
    PalmMuteUp,
    PalmMuteDown,
    Dead,
    NaturalHarmonic,
    PinchHarmonic,
    ArtificialHarmonic,
    TappedHarmonic,
    SemiHarmonic,
    FeedbackHarmonic,
    Harmonic,
    Bend,
    WideVibrato,
    Vibrato,
    Legato,
    Tapped,
    Slapped,
    Popped,
    Upstroke,
    Downstroke,
    Normal,
}

type Switches = [Option<u8>; Articulation::Normal as usize + 1];

fn keyswitch(switches: &Switches, note: &RtNote) -> Option<u8> {
    use Articulation::*;
    let get = |kind: Articulation| switches[kind as usize];
    let up = note.flags & flags::UPSTROKE != 0;
    let down = note.flags & flags::DOWNSTROKE != 0;
    let special_sound = match note.sound {
        sound::PALM_MUTE => match (up, down) {
            (true, _) => get(PalmMuteUp).or(get(PalmMute)),
            (_, true) => get(PalmMuteDown).or(get(PalmMute)),
            _ => get(PalmMute),
        },
        sound::DEAD => get(Dead),
        sound::HARMONIC => {
            let specific = match note.harmonic {
                harmonic::NATURAL => NaturalHarmonic,
                harmonic::ARTIFICIAL => ArtificialHarmonic,
                harmonic::TAPPED => TappedHarmonic,
                harmonic::PINCH => PinchHarmonic,
                harmonic::SEMI => SemiHarmonic,
                harmonic::FEEDBACK => FeedbackHarmonic,
                _ => Harmonic,
            };
            get(specific).or(get(Harmonic))
        }
        _ => None,
    };
    let motion = if note.pitch_len != 0 {
        get(Bend)
    } else if note.flags & flags::WIDE_VIBRATO != 0 {
        get(WideVibrato).or(get(Vibrato))
    } else if note.flags & flags::VIBRATO != 0 {
        get(Vibrato)
    } else {
        None
    };
    let attack = match note.attack {
        attack::LEGATO => get(Legato),
        attack::TAPPED => get(Tapped),
        attack::SLAPPED => get(Slapped),
        attack::POPPED => get(Popped),
        _ if up => get(Upstroke),
        _ if down => get(Downstroke),
        _ => None,
    };
    special_sound.or(motion).or(attack).or(get(Normal))
}

/// Pitch bends are a channel property in MIDI 1.0, so a voice owns its
/// channel until note-off. The score's note id disambiguates stale releases.
#[derive(Clone, Copy)]
struct Voice {
    note: RtNote,
    switch: Option<u8>,
}

#[derive(Clone, Copy, Default)]
struct Channel {
    voice: Option<Voice>,
    pitch: Option<u16>,
}

impl Channel {
    fn set_pitch(
        &mut self,
        channel: u8,
        pitch: u16,
        frame: u32,
        send: &mut impl FnMut(u32, [u8; 3]),
    ) {
        if self.pitch != Some(pitch) {
            send(
                frame,
                [0xe0 | channel, (pitch & 127) as u8, (pitch >> 7) as u8],
            );
            self.pitch = Some(pitch);
        }
    }

    fn release(&mut self, channel: u8, send: &mut impl FnMut(u32, [u8; 3])) {
        if let Some(voice) = self.voice.take() {
            send(0, [0x80 | channel, voice.note.key, 0]);
            if let Some(key) = voice.switch {
                send(0, [0x80 | channel, key, 0]);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Guitar,
    Bass,
    Drums,
}

pub struct Mapper {
    routes: Vec<Route>,
    guitar_lanes: usize,
    switches: Switches,
    bend_range: u8,
    lanes: [Channel; MELODIC.len()],
    drum_notes: [Option<u32>; 128],
    drums_used: bool,
    pitch_step: usize,
    next_tick: usize,
}

impl Mapper {
    pub fn new(prepare: &Prepare, config: &Config) -> Result<Self, String> {
        if !(1..=127).contains(&config.bend_range_semitones) {
            return Err("bend_range_semitones must be between 1 and 127".into());
        }
        let mut switches = [None; Articulation::Normal as usize + 1];
        for (&kind, &key) in &config.keyswitches {
            if key > 127 {
                return Err(format!(
                    "keyswitch {kind:?} must be a MIDI key from 0 to 127"
                ));
            }
            switches[kind as usize] = Some(key);
        }
        Ok(Self {
            routes: prepare
                .tracks
                .iter()
                .map(|track| {
                    if track.percussion {
                        Route::Drums
                    } else if config.dedicated_bass && (32..=37).contains(&track.program) {
                        Route::Bass
                    } else {
                        Route::Guitar
                    }
                })
                .collect(),
            guitar_lanes: MELODIC.len() - usize::from(config.dedicated_bass),
            switches,
            bend_range: config.bend_range_semitones,
            lanes: [Channel::default(); MELODIC.len()],
            drum_notes: [None; 128],
            drums_used: false,
            pitch_step: prepare.rate.div_ceil(250).max(1) as usize,
            next_tick: 0,
        })
    }

    /// The output has already panicked (e.g. on queue overflow).
    pub fn reset(&mut self) {
        self.lanes.fill(Channel::default());
        self.drum_notes.fill(None);
        self.drums_used = false;
        self.next_tick = 0;
    }

    /// Offsets are physical frames from this piece's first frame. Never store
    /// borrowed pitch points, send from a MIDI driver or allocate in this path.
    pub fn render(&mut self, piece: &Piece<'_, '_>, mut send: impl FnMut(u32, [u8; 3])) {
        for event in piece.events() {
            if event.kind == RtEventKind::ALL_OFF {
                self.silence(&mut send);
                continue;
            }
            let note = event.note;
            let Some(&route) = self.routes.get(note.track as usize) else {
                continue;
            };
            if note.key > 127 {
                continue;
            }
            if route == Route::Drums {
                self.drum_event(event.kind, &note, &mut send);
            } else if event.kind == RtEventKind::NOTE_ON {
                self.start(note, route, piece, &mut send);
            } else if event.kind == RtEventKind::NOTE_OFF
                && let Some(lane) = self
                    .lanes
                    .iter()
                    .position(|lane| lane.voice.is_some_and(|voice| voice.note.id == note.id))
            {
                self.lanes[lane].release(MELODIC[lane], &mut send);
            }
        }

        // Keep the modulation clock continuous even if the host splits a
        // device buffer into many small pieces around other tracks' notes.
        let mut frame = self.next_tick;
        while frame < piece.frames() {
            let time = piece.time() + frame as f64 * piece.step();
            for (lane, channel) in self.lanes.iter_mut().zip(MELODIC) {
                if let Some(voice) = lane.voice {
                    let note = voice.note;
                    if note.pitch_len != 0
                        || note.flags & (flags::VIBRATO | flags::WIDE_VIBRATO) != 0
                    {
                        let range = if self.routes[note.track as usize] == Route::Bass {
                            2
                        } else {
                            self.bend_range
                        };
                        let pitch = pitch_value(piece.pitch_of(&note), &note, time, range);
                        lane.set_pitch(channel, pitch, frame as u32, &mut send);
                    }
                }
            }
            frame += self.pitch_step;
        }
        self.next_tick = frame - piece.frames();
    }

    fn guitar_lane(&self, note: &RtNote) -> Option<usize> {
        let lanes = &self.lanes[..self.guitar_lanes];
        // A new fret on an already sounding physical string replaces its
        // predecessor, including when that string used a fallback channel.
        let used_string = lanes.iter().position(|lane| {
            lane.voice.is_some_and(|voice| {
                note.string != 0
                    && voice.note.track == note.track
                    && voice.note.string == note.string
            })
        });
        let preferred = usize::from(note.string.saturating_sub(1)) % lanes.len();
        used_string.or_else(|| {
            if lanes[preferred].voice.is_none() {
                Some(preferred)
            } else {
                lanes.iter().position(|lane| lane.voice.is_none())
            }
        })
    }

    fn start(
        &mut self,
        note: RtNote,
        route: Route,
        piece: &Piece<'_, '_>,
        send: &mut impl FnMut(u32, [u8; 3]),
    ) {
        let bass = route == Route::Bass;
        let (index, range) = if bass {
            (BASS_LANE, 2)
        } else {
            let Some(index) = self.guitar_lane(&note) else {
                return;
            };
            (index, self.bend_range)
        };
        let channel = MELODIC[index];
        let lane = &mut self.lanes[index];
        lane.release(channel, send);
        if lane.pitch.is_none() {
            // RPN 0 sets semitones & cents. Deselect it so unrelated Data
            // Entry messages at the receiver cannot change the sensitivity.
            for (cc, value) in [
                (101, 0),
                (100, 0),
                (6, range),
                (38, 0),
                (101, 127),
                (100, 127),
            ] {
                send(0, [0xb0 | channel, cc, value]);
            }
        }
        let switch = if bass {
            None
        } else {
            keyswitch(&self.switches, &note).filter(|key| *key != note.key)
        };
        if let Some(key) = switch {
            send(0, [0x90 | channel, key, 100]);
        }
        let pitch = pitch_value(piece.pitch_of(&note), &note, piece.time(), range);
        lane.set_pitch(channel, pitch, 0, send);
        send(0, [0x90 | channel, note.key, note.velocity.clamp(1, 127)]);
        lane.voice = Some(Voice { note, switch });
    }

    fn drum_event(&mut self, kind: u32, note: &RtNote, send: &mut impl FnMut(u32, [u8; 3])) {
        let active = &mut self.drum_notes[usize::from(note.key)];
        if kind == RtEventKind::NOTE_ON {
            if active.is_some() {
                send(0, [0x80 | DRUMS, note.key, 0]);
            }
            *active = Some(note.id);
            self.drums_used = true;
            send(0, [0x90 | DRUMS, note.key, note.velocity.clamp(1, 127)]);
        } else if kind == RtEventKind::NOTE_OFF && *active == Some(note.id) {
            send(0, [0x80 | DRUMS, note.key, 0]);
            *active = None;
        }
    }

    fn silence(&mut self, send: &mut impl FnMut(u32, [u8; 3])) {
        for (lane, channel) in self.lanes.iter_mut().zip(MELODIC) {
            if lane.pitch.is_some() {
                lane.release(channel, send);
                send(0, [0xb0 | channel, 123, 0]);
                send(0, [0xb0 | channel, 120, 0]);
                lane.set_pitch(channel, CENTER, 0, send);
            }
        }
        if self.drums_used {
            for (key, owner) in self.drum_notes.iter().enumerate() {
                if owner.is_some() {
                    send(0, [0x80 | DRUMS, key as u8, 0]);
                }
            }
            send(0, [0xb0 | DRUMS, 123, 0]);
            send(0, [0xb0 | DRUMS, 120, 0]);
        }
        self.reset();
    }
}

fn pitch_value(points: &[PitchPoint], note: &RtNote, time: f64, range: u8) -> u16 {
    // OxiGuitar supplies a sorted curve in score seconds. Binary search
    // keeps dense slides cheap even when the host resumes halfway through.
    let index = points.partition_point(|p| p.time <= time);
    let mut cents = match (index.checked_sub(1).map(|i| points[i]), points.get(index)) {
        (Some(a), Some(b)) => {
            let position = (time - a.time) / (b.time - a.time);
            f64::from(a.cents) * (1.0 - position) + f64::from(b.cents) * position
        }
        (Some(last), None) => f64::from(last.cents),
        (None, Some(first)) => f64::from(first.cents),
        (None, None) => 0.0,
    };
    if note.flags & (flags::VIBRATO | flags::WIDE_VIBRATO) != 0 {
        let (hz, depth) = if note.flags & flags::WIDE_VIBRATO != 0 {
            (4.5, 60.0)
        } else {
            (5.5, 30.0)
        };
        let age = (time - note.start).max(0.0);
        let rise = (age / 0.1).min(1.0);
        cents += (age * hz * std::f64::consts::TAU).sin() * depth * rise;
    }
    let fraction = (cents / (100.0 * f64::from(range))).clamp(-1.0, 1.0);
    // The asymmetric endpoints are 0, 8192 (centre) and 16383.
    (f64::from(CENTER) + fraction * if fraction < 0.0 { 8192.0 } else { 8191.0 }).round() as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxiguitar_plugin::{
        InstrumentClass,
        api::message::{PreparedTrack, TrackInfo},
        api::realtime::RtEvent,
    };

    type Message = (u32, [u8; 3]);

    fn prepare() -> Prepare {
        let tracks = [false, true, false]
            .into_iter()
            .enumerate()
            .map(|(i, percussion)| PreparedTrack {
                info: TrackInfo {
                    index: i as u32,
                    name: format!("Track {i}"),
                    class: InstrumentClass::of(30, percussion),
                },
                program: 30,
                percussion,
                capo: 0,
                tuning: Vec::new(),
                settings: "{}".into(),
            })
            .collect();
        Prepare {
            instrument: "midi-out".into(),
            rate: 1000,
            frames: 1024,
            tracks,
        }
    }

    fn note(id: u32, track: u32, string: u8, key: u8) -> RtNote {
        RtNote {
            id,
            track,
            string,
            key,
            velocity: 78,
            ..Default::default()
        }
    }

    fn on(note: RtNote) -> RtEvent {
        RtEvent {
            kind: RtEventKind::NOTE_ON,
            note,
        }
    }
    fn off(note: RtNote) -> RtEvent {
        RtEvent {
            kind: RtEventKind::NOTE_OFF,
            note,
        }
    }
    fn stop() -> RtEvent {
        RtEvent {
            kind: RtEventKind::ALL_OFF,
            note: RtNote::default(),
        }
    }

    fn play(mapper: &mut Mapper, events: &[RtEvent]) -> Vec<Message> {
        let mut out = Vec::new();
        mapper.render(&Piece::new(events, &[], 0.0, 0.001, 0, &mut []), |f, b| {
            out.push((f, b))
        });
        out
    }

    #[test]
    fn bends_follow_independent_channels_and_score_time_across_pieces() {
        let mut mapper = Mapper::new(&prepare(), &Config::default()).unwrap();
        let a = RtNote {
            pitch_len: 2,
            ..note(1, 0, 9, 30)
        };
        let b = RtNote {
            pitch_start: 2,
            pitch_len: 2,
            ..note(2, 0, 3, 54)
        };
        let points = [
            PitchPoint {
                time: 0.0,
                cents: 0,
            },
            PitchPoint {
                time: 0.008,
                cents: 200,
            },
            PitchPoint {
                time: 0.0,
                cents: 0,
            },
            PitchPoint {
                time: 0.008,
                cents: -100,
            },
        ];
        let mut out = Vec::new();
        // 50% playback. A score position of 8 ms takes 16 physical frames.
        let events = [on(a), on(b)];
        let piece = Piece::new(&events, &points, 0.0, 0.0005, 6, &mut []);
        mapper.render(&piece, |f, m| out.push((f, m)));
        mapper.render(
            &Piece::new(&[], &points, 0.003, 0.0005, 11, &mut []),
            |f, m| out.push((6 + f, m)),
        );
        assert!(out.contains(&(0, [0x98, 30, 78])));
        assert!(out.contains(&(0, [0x92, 54, 78])));
        assert!(out.contains(&(8, [0xe8, 0, 96]))); // +1 semitone
        assert!(out.contains(&(16, [0xe8, 127, 127])));
        assert!(out.contains(&(16, [0xe2, 0, 32])));
        assert!(!out.iter().any(|(_, m)| m[0] == 0xe9));
    }

    #[test]
    fn config_sets_pitch_sensitivity_before_the_note() {
        let config = Config {
            bend_range_semitones: 12,
            ..Default::default()
        };
        let mut mapper = Mapper::new(&prepare(), &config).unwrap();
        let on_first = play(&mut mapper, &[on(note(1, 0, 1, 69))]);
        assert_eq!(
            on_first,
            [
                (0, [0xb0, 101, 0]),
                (0, [0xb0, 100, 0]),
                (0, [0xb0, 6, 12]),
                (0, [0xb0, 38, 0]),
                (0, [0xb0, 101, 127]),
                (0, [0xb0, 100, 127]),
                (0, [0xe0, 0, 64]),
                (0, [0x90, 69, 78]),
            ]
        );
    }

    #[test]
    fn repeated_strings_and_overlapping_drums_ignore_old_releases() {
        let mut mapper = Mapper::new(&prepare(), &Config::default()).unwrap();
        let old = note(1, 0, 3, 42);
        let next = note(2, 0, 3, 43);
        let kick = note(3, 1, 0, 36);
        let kick2 = note(4, 1, 0, 36);
        play(&mut mapper, &[on(old), on(kick)]);
        let retrigger = play(&mut mapper, &[on(next), on(kick2), off(old), off(kick)]);
        assert_eq!(
            retrigger,
            [
                (0, [0x82, 42, 0]),
                (0, [0x92, 43, 78]),
                (0, [0x89, 36, 0]),
                (0, [0x99, 36, 78])
            ]
        );
        assert_eq!(
            play(&mut mapper, &[off(next), off(kick2)]),
            [(0, [0x82, 43, 0]), (0, [0x89, 36, 0])]
        );
    }

    #[test]
    fn all_off_in_a_zero_frame_piece_releases_switches_and_reinitializes_bend() {
        let config: Config =
            toml::from_str("bend_range_semitones=12\n[keyswitches]\npalm_mute=20").unwrap();
        let mut mapper = Mapper::new(&prepare(), &config).unwrap();
        let guitar = RtNote {
            sound: sound::PALM_MUTE,
            pitch_len: 1,
            ..note(1, 0, 4, 50)
        };
        let kick = note(9, 1, 0, 36);
        let mut out = Vec::new();
        mapper.render(
            &Piece::new(
                &[on(guitar), on(kick)],
                &[PitchPoint {
                    time: 0.0,
                    cents: 100,
                }],
                0.0,
                0.001,
                0,
                &mut [],
            ),
            |f, m| out.push((f, m)),
        );
        let ks = out.iter().position(|v| v.1 == [0x93, 20, 100]).unwrap();
        let key = out.iter().position(|v| v.1 == [0x93, 50, 78]).unwrap();
        assert!(ks < key);
        let stopped = play(&mut mapper, &[stop()]);
        for msg in [
            [0x83, 50, 0],
            [0x83, 20, 0],
            [0xe3, 0, 64],
            [0xb3, 120, 0],
            [0x89, 36, 0],
            [0xb9, 120, 0],
        ] {
            assert!(stopped.contains(&(0, msg)));
        }
        assert!(play(&mut mapper, &[stop(), off(guitar), off(kick)]).is_empty());
        assert!(play(&mut mapper, &[on(guitar)]).contains(&(0, [0xb3, 6, 12])));
    }

    #[test]
    fn real_profile_chooses_specific_switches_and_leaves_drums_alone() {
        let config: Config =
            toml::from_str(include_str!("../examples/articulations.toml")).unwrap();
        let mut mapper = Mapper::new(&prepare(), &config).unwrap();
        let mut n = note(5, 0, 1, 60);
        let kick = note(6, 1, 0, 36);
        n.flags = flags::UPSTROKE;
        n.sound = sound::PALM_MUTE;
        assert!(play(&mut mapper, &[on(n)]).contains(&(0, [0x90, 21, 100])));
        n.sound = sound::NORMAL;
        n.attack = attack::LEGATO;
        assert!(play(&mut mapper, &[on(n)]).contains(&(0, [0x90, 29, 100])));
        n.pitch_len = 2;
        assert!(play(&mut mapper, &[on(n)]).contains(&(0, [0x90, 97, 100])));
        assert_eq!(play(&mut mapper, &[on(kick)]), [(0, [0x99, 36, 78])]);
    }

    #[test]
    fn two_tracks_sharing_a_string_do_not_share_a_pitch_wheel() {
        let mut mapper = Mapper::new(&prepare(), &Config::default()).unwrap();
        let a = note(1, 0, 2, 43);
        let b = note(2, 2, 2, 45);
        let out = play(&mut mapper, &[on(a), on(b)]);
        assert!(out.contains(&(0, [0x91, 43, 78])));
        assert!(out.contains(&(0, [0x90, 45, 78])));
        assert_eq!(play(&mut mapper, &[off(a)]), [(0, [0x81, 43, 0])]);
        assert_eq!(play(&mut mapper, &[off(b)]), [(0, [0x80, 45, 0])]);
    }

    #[test]
    fn channel_exhaustion_preserves_all_existing_voices_and_drums() {
        let mut mapper = Mapper::new(&prepare(), &Config::default()).unwrap();
        let voices: Vec<_> = (0..15).map(|i| note(i, 0, 0, i as u8 + 48)).collect();
        for v in &voices {
            assert!(!play(&mut mapper, &[on(*v)]).is_empty());
        }
        let extra = note(16, 0, 0, 69);
        assert!(play(&mut mapper, &[on(extra), off(extra)]).is_empty());
        assert!(play(&mut mapper, &[on(note(17, 1, 0, 38))]).contains(&(0, [0x99, 38, 78])));
        assert_eq!(play(&mut mapper, &[off(voices[12])]), [(0, [0x8d, 60, 0])]);
        assert!(play(&mut mapper, &[on(extra)]).contains(&(0, [0x9d, 69, 78])));
    }

    #[test]
    fn dedicated_bass_reserves_channel_sixteen_and_skips_guitar_keyswitches() {
        let mut prep = prepare();
        prep.tracks[2].program = 33;
        let config = toml::from_str(
            "dedicated_bass=true\nbend_range_semitones=12\n[keyswitches]\nnormal=19",
        )
        .unwrap();
        let mut mapper = Mapper::new(&prep, &config).unwrap();
        let bass = note(41, 2, 1, 25);
        let result = play(&mut mapper, &[on(bass)]);
        assert!(result.contains(&(0, [0xbf, 6, 2])));
        assert!(result.contains(&(0, [0x9f, 25, 78])));
        assert!(!result.contains(&(0, [0x9f, 19, 100])));
        for key in 48..62 {
            let result = play(&mut mapper, &[on(note(u32::from(key), 0, 0, key))]);
            assert!(!result.is_empty() && result.iter().all(|(_, msg)| msg[0] & 15 != 15));
        }
        assert!(play(&mut mapper, &[on(note(43, 0, 0, 62))]).is_empty());
        assert_eq!(play(&mut mapper, &[off(bass)]), [(0, [0x8f, 25, 0])]);
    }

    #[test]
    fn vibrato_flags_move_the_wheel_without_an_explicit_curve() {
        let mut mapper = Mapper::new(&prepare(), &Config::default()).unwrap();
        let n = RtNote {
            flags: flags::VIBRATO,
            ..note(1, 0, 1, 72)
        };
        let mut bends = Vec::new();
        mapper.render(
            &Piece::new(&[on(n)], &[], 0.0, 0.001, 300, &mut []),
            |f, m| {
                if m[0] == 0xe0 {
                    bends.push((f, u16::from(m[1]) + (u16::from(m[2]) << 7)));
                }
            },
        );
        assert!(bends.iter().any(|(_, v)| *v > CENTER + 100));
        assert!(bends.iter().any(|(_, v)| *v < CENTER - 100));
    }

    #[test]
    fn malformed_profiles_are_rejected_before_render() {
        for input in [
            "bend_range_semitones=0",
            "bend_range_semitones=128",
            "[keyswitches]\nnormal=128",
        ] {
            let config = toml::from_str(input).unwrap();
            assert!(Mapper::new(&prepare(), &config).is_err());
        }
        assert!(toml::from_str::<Config>("[keyswitches]\nmissing=12").is_err());
    }
}
