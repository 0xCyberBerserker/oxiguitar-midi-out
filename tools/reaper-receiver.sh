#!/usr/bin/env bash
# Start (or reconnect) the local REAPER receiver. See reaper.md.
set -euo pipefail

receiver_dir="${OXI_REAPER_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/oxiguitar-midi-out/reaper}"
project="$receiver_dir/OxiGuitar MIDI Out.RPP"
config="$receiver_dir/profile/reaper.ini"
client=OxiGuitar-REAPER
unit=oxiguitar-reaper-receiver
silent=false
port_name="${OXI_MIDI_PORT_NAME:-OxiGuitar MIDI Out}"
case "${1:-}" in
    --silent)
        silent=true
        shift
        project="$receiver_dir/QA/OxiGuitar MIDI Out - silent.RPP"
        config="$receiver_dir/QA/profile/reaper.ini"
        client=OxiGuitar-REAPER-QA
        unit=oxiguitar-reaper-qa
        ;;
    --help|-h)
        echo "Usage: reaper-receiver.sh [--silent] [startup.lua]"
        echo "Details: tools/reaper.md"
        exit 0
        ;;
esac
if (( $# > 1 )); then echo 'Expected at most one startup ReaScript.' >&2; exit 2; fi
if [[ ! -r "$project" || ! -r "$config" ]]; then
    echo "Missing REAPER project or private profile in $receiver_dir (see tools/reaper.md)." >&2; exit 1
fi
project=$(realpath -- "$project")
scripts=$(dirname -- "$(realpath -- "${BASH_SOURCE[0]}")")
ready_script="$scripts/reaper-ready.lua"
if [[ ! -r "$ready_script" ]]; then echo "Missing ReaScript: $ready_script" >&2; exit 1; fi
if ! grep -Fxq "jack_client=$client" "$config"; then
    echo "The receiver profile needs jack_client=$client." >&2; exit 1
fi
if (( $# )) && [[ ! -r "$1" ]]; then echo "Missing startup script: $1" >&2; exit 1; fi
timeout="${OXI_REAPER_READY_TIMEOUT:-300}"
if [[ ! "$timeout" =~ ^[1-9][0-9]*$ ]]; then echo 'Invalid OXI_REAPER_READY_TIMEOUT.' >&2; exit 2; fi

# Only this JACK client's links may be changed.
inputs_to() {
    pw-link -l | awk -v port="$1" 'substr($0,1,1)!=" " {matched=($0==port); next} matched && /\|<-/ {sub(/^.*\|<- /,""); print}'
}
outputs_from() {
    pw-link -l | awk -v port="$1" 'substr($0,1,1)!=" " {matched=($0==port); next} matched && /\|->/ {sub(/^.*\|-> /,""); print}'
}
ensure_link() {
    if ! outputs_from "$1" | grep -Fx -- "$2" >/dev/null; then pw-link -w "$1" "$2"; fi
}
midi_sources() {
    pw-link -o | awk -v name="$port_name" '
        index($0, "Midi-Bridge:" name ":")==1 && /\(capture\)$/ { print; next }
        index($0, name ":")==1 { print }
    '
}

guitar_source=""
if ! "$silent" && [[ -r "$receiver_dir/guitar-input" ]]; then
    IFS= read -r guitar_source < "$receiver_dir/guitar-input"
fi

if ! systemctl --user is-active --quiet "$unit"; then
    if pw-link -i | grep -Fx -- "$client:MIDI Input 1" >/dev/null; then
        echo "An unmanaged receiver already owns the JACK name $client." >&2; exit 1
    fi
    if "$silent" && (( $# == 0 )); then
        set -- "$scripts/reaper-probe.lua"
    fi
    if ! executable=$(command -v -- "${REAPER_BIN:-reaper}"); then
        echo 'REAPER executable unavailable. Set REAPER_BIN to its executable or wrapper.' >&2; exit 1
    fi
    expected_tracks=$(awk '
        depth == 1 && /^[[:blank:]]*<TRACK([[:space:]>]|$)/ { count++ }
        /^[[:blank:]]*</ { depth++ }
        /^[[:blank:]]*>[[:space:]]*$/ { depth-- }
        END { print count+0 }
    ' "$project")
    if (( expected_tracks < 1 )); then echo "No receiver tracks in $project." >&2; exit 1; fi
    prime_empty=0
    if [[ -f "$receiver_dir/prime-empty" ]]; then
        prime_empty=1
        if ! "$silent" && [[ -f "$receiver_dir/keep-transport-running" ]]; then prime_empty=2; fi
    fi
    backing_args=()
    if (( prime_empty == 2 )) && [[ -r "$receiver_dir/backing-source" ]]; then
        IFS= read -r backing_source < "$receiver_dir/backing-source"
        [[ -r "$backing_source" && -r "$scripts/reaper-backing.lua" ]] || {
            echo 'Missing backing audio or playback sync script.' >&2; exit 1;
        }
        backing_args=(
            --setenv="OXI_REAPER_BACKING_SOURCE=$backing_source"
            --setenv="OXI_REAPER_BACKING_SCRIPT=$scripts/reaper-backing.lua"
            --setenv="OXI_REAPER_PLAYBACK_CLOCK=${XDG_RUNTIME_DIR:?}/app/io.github.mateusrdp.OxiGuitar/playback-clock"
        )
    fi
    command=( "$executable" -newinst -nosplash -cfgfile "$config" "$project" "$@" "$ready_script" )
    if "$silent"; then
        # The QA project also has its master hardware send set to zero.
        command=( /usr/bin/env WAYLAND_DISPLAY=wayland-unused nice -n 10 ionice -c 3 xvfb-run -a "${command[@]}" )
    fi
    systemd-run --user --quiet --collect --unit="$unit" \
        --property="RuntimeDirectory=$unit" --property=RuntimeDirectoryMode=0700 \
        --setenv="OXI_REAPER_PROJECT=$project" --setenv="OXI_REAPER_TRACKS=$expected_tracks" \
        --setenv="OXI_REAPER_PRIME_EMPTY=$prime_empty" --setenv="OXI_REAPER_READY_TIMEOUT=$timeout" \
        --setenv="OXI_REAPER_GUITAR_INPUT=$guitar_source" \
        "${backing_args[@]}" \
        "${command[@]}"
elif (( $# )); then
    echo 'The receiver is already open. Startup scripts run on a fresh instance.' >&2; exit 1
fi

# A JACK port appears before the project, sample libraries and amp have loaded.
invocation=$(systemctl --user show --property=InvocationID --value "$unit")
if [[ ! "$invocation" =~ ^[0-9a-f]{32}$ ]]; then echo "No active invocation for $unit." >&2; exit 1; fi
ready_dir="${XDG_RUNTIME_DIR:?Missing XDG_RUNTIME_DIR}/$unit"
deadline=$((SECONDS + timeout))
wait_for_phase() {
    local phase=$1 file="$ready_dir/$1-$invocation" error="$ready_dir/error-$invocation"
    local -a reply
    while [[ ! -f "$file" ]]; do
        if [[ -f "$error" ]]; then
            mapfile -t reply < "$error"
            printf 'REAPER receiver unavailable: %s\n' "${reply[1]:-unknown error}" >&2; exit 1
        fi
        if (( SECONDS >= deadline )); then
            echo "REAPER timed out waiting for $phase. Check journalctl --user -u $unit." >&2; exit 1
        fi
        if [[ "$(systemctl --user show --property=InvocationID --value "$unit")" != "$invocation" ]]; then
            echo "REAPER exited or restarted during startup. Check journalctl --user -u $unit." >&2; exit 1
        fi
        sleep 0.25
    done
    mapfile -t reply < "$file"
    if [[ "${reply[0]:-}" != "$phase" || "${reply[1]:-}" != "$project" ]]; then
        echo "Invalid REAPER $phase acknowledgment." >&2; exit 1
    fi
}
wait_for_phase loaded

midi_in="$client:MIDI Input 1"
for (( attempt=0; attempt<300; attempt++ )); do
    if pw-link -i | grep -Fx -- "$midi_in" >/dev/null; then break; fi
    if ! systemctl --user is-active --quiet "$unit"; then
        echo "REAPER exited. Check journalctl --user -u $unit." >&2; exit 1
    fi
    sleep 0.1
done
if ! pw-link -i | grep -Fx -- "$midi_in" >/dev/null; then echo "Missing JACK input: $midi_in" >&2; exit 1; fi

sink="${OXI_REAPER_SINK:-}"
if [[ -z "$sink" && -r "$receiver_dir/speaker-node" ]]; then
    IFS= read -r sink < "$receiver_dir/speaker-node"
fi
channels=(FL FR)
for n in 1 2; do
    guitar=""
    if (( n == 2 )) && [[ -n "$guitar_source" ]] &&
        pw-link -o | grep -Fx -- "$guitar_source" >/dev/null; then
        guitar="$guitar_source"
    fi
    while IFS= read -r source; do
        if [[ -n "$source" && "$source" != "$guitar" ]]; then pw-link -d "$source" "$client:in$n"; fi
    done < <(inputs_to "$client:in$n")
    if [[ -n "$guitar" ]]; then ensure_link "$guitar" "$client:in$n"; fi
    out="$client:out$n"
    wanted=""
    if ! "$silent" && [[ -n "$sink" ]]; then wanted="$sink:playback_${channels[n-1]}"; fi
    if "$silent" || [[ -n "$wanted" ]]; then
        while IFS= read -r dest; do
            if [[ -n "$dest" && "$dest" != "$wanted" ]]; then pw-link -d "$out" "$dest"; fi
        done < <(outputs_from "$out")
        if [[ -n "$wanted" ]]; then ensure_link "$out" "$wanted"; fi
    fi
done

# JACK may autoconnect the generic Midi Through port on startup.
while IFS= read -r source; do
    if [[ "$source" == "Midi-Bridge:Midi Through:"* ]]; then pw-link -d "$source" "$midi_in"; fi
done < <(inputs_to "$midi_in")
for (( attempt=0; attempt<150; attempt++ )); do
    mapfile -t sources < <(midi_sources)
    if (( ${#sources[@]} )); then break; fi
    sleep 0.1
done
if (( ${#sources[@]} != 1 )); then
    echo "Expected one '$port_name' source. Start that MIDI output and rerun this launcher." >&2; exit 1
fi
ensure_link "${sources[0]}" "$midi_in"
while IFS= read -r source; do
    if [[ -n "$source" && "$source" != "${sources[0]}" ]]; then pw-link -d "$source" "$midi_in"; fi
done < <(inputs_to "$midi_in")
: > "$ready_dir/routed-$invocation"
wait_for_phase ready
printf '%s -> %s\n%s\n' "${sources[0]}" "$midi_in" "$project"
