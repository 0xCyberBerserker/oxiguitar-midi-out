"""Verify real, wall-timed ALSA MIDI events for the two-bar GP5 fixture."""

import argparse
import re
import sys
import time
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path


BEAT = 60 / 90
TOLERANCE = 0.13
PREFIX = re.compile(r"^\d+:\s*\d+\s+")
NOTE = re.compile(r"Note (on|off)\s+(\d+), note (\d+)(?:, velocity (\d+))?$")
CONTROL = re.compile(r"Control change\s+(\d+), controller (\d+), value (\d+)$")
PITCH = re.compile(r"Pitch bend\s+(\d+), value (-?\d+)$")


@dataclass(frozen=True)
class Event:
    time: float
    kind: str
    channel: int
    number: int
    value: int = 0


def parse(lines):
    events = []
    for line in lines:
        stamp, separator, raw = line.rstrip().partition("\t")
        if not separator:
            raise ValueError("Missing timestamp. Capture with the stamp command.")
        text = PREFIX.sub("", raw.strip())
        if match := NOTE.fullmatch(text):
            kind, channel, key, velocity = match.groups()
            events.append(Event(float(stamp), kind, int(channel), int(key), int(velocity or 0)))
        elif match := PITCH.fullmatch(text):
            channel, value = match.groups()
            events.append(Event(float(stamp), "bend", int(channel), int(value)))
        elif match := CONTROL.fullmatch(text):
            channel, cc, value = match.groups()
            events.append(Event(float(stamp), "cc", int(channel), int(cc), int(value)))
    return events


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(events, loop_stop, metal_gtx=False):
    """ALSA raw channels are zero-based. The METAL-GTX profile adds keyswitch notes."""
    starts = [e for e in events if e.kind == "on" and e.number == 62]
    require(bool(starts), "No D4 onset. Capture from the bridge before pressing Play.")
    if loop_stop:
        require(len(starts) >= 2, "The first bar must restart before the stop.")
    else:
        require(len(starts) == 1, "Expected one complete playthrough.")

    active = {}
    ends = {}
    bend = defaultdict(int)
    bend_at_start = {}
    rpn = defaultdict(lambda: [127, 127])
    ranges = {}
    range_at_start = {}
    switches = {19, 22, 29, 97} if metal_gtx else set()
    switch_at_start = {}
    notes = []
    for event in events:
        ch, key = event.channel, event.number
        if event.kind == "cc":
            if key in (100, 101):
                rpn[ch][key - 100] = event.value
            elif key == 6 and rpn[ch] == [0, 0]:
                ranges[ch] = event.value
            elif key in (120, 123):
                for pair in [p for p in active if p[0] == ch]:
                    ends[active.pop(pair)] = event.time
        elif event.kind == "bend":
            bend[ch] = key
        elif event.kind == "on":
            require((ch, key) not in active, f"Note {key} on ch {ch + 1} retriggered without a release.")
            active[ch, key] = event
            if ch != 9 and key in switches:
                continue
            if metal_gtx and ch != 9:
                selected = [k for k in switches if (ch, k) in active]
                require(len(selected) == 1, f"Expected one keyswitch before note {key} on ch {ch + 1}.")
                switch_at_start[event] = selected[0]
            notes.append(event)
            bend_at_start[event] = bend[ch]
            range_at_start[event] = ranges.get(ch)
        elif event.kind == "off" and (ch, key) in active:
            ends[active.pop((ch, key))] = event.time
    require(not active, f"Unreleased (raw channel, note) pairs at capture end: {list(active)}")

    def onset(key, start, percussion=False, switch=19):
        candidates = [
            e for e in notes if e.number == key and (e.channel == 9) == percussion
            and abs(e.time - start) <= TOLERANCE
        ]
        require(len(candidates) == 1, f"Expected exactly one note {key} at {start:.3f}s (drums={percussion}).")
        e = candidates[0]
        require(e.value == 95, f"Wrong velocity for note {key}: {e.value}")
        if metal_gtx and not percussion:
            require(switch_at_start[e] == switch, f"Expected METAL-GTX switch {switch} before {key}.")
        return e

    def bar(start, last_incomplete):
        high = onset(62, start, switch=97)
        low = onset(59, start)
        onset(36, start, percussion=True)
        require(high.channel != low.channel, "The bent and steady strings share a channel.")
        require(bend_at_start[high] == bend_at_start[low] == 0, "A string began with stale pitch bend.")
        for e in events:
            if e.kind == "bend" and e.channel == low.channel and low.time <= e.time < ends[low]:
                require(e.number == 0, "The held B3 moved with the bent D4.")
        if last_incomplete:
            duration = ends[high] - high.time
            require(0.10 <= duration <= 2 * BEAT - TOLERANCE, f"Stop must interrupt the chord, got {duration:.3f}s.")
            require(abs(ends[high] - ends[low]) <= TOLERANCE, "Stop did not release both strings together.")
            return
        require(abs(ends[high] - start - 2 * BEAT) <= TOLERANCE, "D4 ended early or late.")
        require(abs(ends[low] - start - 2 * BEAT) <= TOLERANCE, "B3 ended early or late.")
        semitones = range_at_start[high]
        require(semitones and semitones >= 2, "Missing pitch range RPN 0 at note-on or range below 2 semitones.")
        full_bend = round(8191 * 2 / semitones)
        curve = [e for e in events if e.kind == "bend" and e.channel == high.channel
                 and high.time <= e.time < ends[high]]
        require(any(0.25 * full_bend <= e.number <= 0.75 * full_bend for e in curve),
                "Missing intermediate pitch bend values.")
        require(any(e.number >= full_bend - 2 and abs(e.time - start - BEAT) <= TOLERANCE for e in curve),
                "D4 failed to reach +200 cents on the second beat.")
        for beat, key in enumerate([36, 42, 38, 42]):
            onset(key, start + beat * BEAT, percussion=True)
        onset(30, start + 2 * BEAT, switch=22)
        onset(32, start + 3 * BEAT)

    for index, event in enumerate(starts):
        if index:
            require(abs(event.time - starts[index - 1].time - 4 * BEAT) <= TOLERANCE,
                    "Unexpected loop duration. Select only bar 1 at 100%.")
        bar(event.time, loop_stop and index == len(starts) - 1)
    if not loop_stop:
        start = starts[0].time + 4 * BEAT
        for beat, key in enumerate([36, 38, 42, 38]):
            onset(key, start + beat * BEAT, percussion=True)
        onset(57, start)
        onset(59, start + BEAT, switch=29)
        final = onset(30, start + 2 * BEAT)
        require(abs(ends[final] - start - 4 * BEAT) <= TOLERANCE, "The final sustained F♯1 has the wrong duration.")
        require(len(notes) == 15, f"Expected 7 melodic and 8 drum notes, got {len(notes)} in total.")
    return len(notes), len(starts)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["stamp", "full", "loop-stop"])
    parser.add_argument("capture", type=Path, nargs="?")
    parser.add_argument("--metal-gtx", action="store_true", help="Check METAL-GTX keyswitches before each guitar note.")
    args = parser.parse_args()
    if args.mode == "stamp":
        if args.capture:
            parser.error("stamp reads aseqdump from stdin")
        epoch = time.monotonic()
        for line in sys.stdin:
            print(f"{time.monotonic() - epoch:.6f}\t{line.rstrip()}", flush=True)
        return
    if not args.capture:
        parser.error("specify a timestamped aseqdump log")
    events = parse(args.capture.read_text().splitlines())
    notes, passes = verify(events, args.mode == "loop-stop", args.metal_gtx)
    print(f"PASS {args.mode}: {notes} note-ons, {passes} bar-1 starts, independent bend, drum channel 10, all released.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL: {error}")
