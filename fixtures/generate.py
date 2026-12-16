"""Generate the original two-bar MIDI routing study. Requires PyGuitarPro 0.11."""

from pathlib import Path

import guitarpro
from guitarpro import models as gp


def beat(track, bar, duration):
    voice = track.measures[bar].voices[0]
    entry = gp.Beat(voice, duration=gp.Duration(value=duration), status=gp.BeatStatus.normal)
    voice.beats.append(entry)
    return entry


def note(entry, string, fret, **effects):
    entry.notes.append(
        gp.Note(
            entry,
            string=string,
            value=fret,
            type=gp.NoteType.normal,
            effect=gp.NoteEffect(**effects),
        )
    )


def main():
    song = gp.Song(title="Two strings and a kit", tempo=90)
    guitar = song.tracks[0]
    guitar.name = "Seven-string DI"
    guitar.channel.instrument = 27
    guitar.strings = [
        gp.GuitarString(index, key)
        for index, key in enumerate([59, 54, 50, 45, 40, 35, 30], 1)
    ]
    kit = gp.Track(
        song,
        number=2,
        name="GM kit",
        isPercussionTrack=True,
        channel=gp.MidiChannel(channel=9, effectChannel=9, instrument=0),
        strings=[gp.GuitarString(1, 0)],
    )
    song.tracks.append(kit)
    song.newMeasure()
    song.measureHeaders[1].number = 2
    song.measureHeaders[1].start = song.measureHeaders[0].end

    # Bend D4 towards E4 while the B3 on the other string stays still.
    chord = beat(guitar, 0, gp.Duration.half)
    whole_step = gp.BendEffect(
        type=gp.BendType.bend,
        value=100,
        points=[gp.BendPoint(0, 0), gp.BendPoint(6, 4), gp.BendPoint(12, 4)],
    )
    note(chord, 1, 3, bend=whole_step)
    note(chord, 2, 5)
    note(beat(guitar, 0, gp.Duration.quarter), 7, 0, palmMute=True)
    note(beat(guitar, 0, gp.Duration.quarter), 7, 2)

    # A hammer-on and a long note for manual stop/seek tests.
    note(beat(guitar, 1, gp.Duration.quarter), 2, 3, hammer=True)
    note(beat(guitar, 1, gp.Duration.quarter), 2, 5)
    note(beat(guitar, 1, gp.Duration.half), 7, 0)

    for bar, hits in enumerate(([36, 42, 38, 42], [36, 38, 42, 38])):
        for key in hits:
            note(beat(kit, bar, gp.Duration.quarter), 1, key)

    guitarpro.write(song, Path(__file__).with_name("two-strings-and-kit.gp5"), version=(5, 1, 0))


if __name__ == "__main__":
    main()
