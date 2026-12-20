#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

app=io.github.mateusrdp.OxiGuitar
profile="$HOME/.var/app/$app/data/midi-live"
share_dir="${XDG_DATA_HOME:-$HOME/.local/share}/oxiguitar-midi-out"
backend=direct
receiver=false
usage() {
    echo 'Usage / Uso: open-flatpak.sh [--bridge | --reaper] [--] [FILE]'
    echo 'Default: direct ALSA. --bridge: persistent ALSA port. --reaper: connect the prepared REAPER project.'
    echo 'Por defecto: ALSA directo. --bridge: puerto persistente. --reaper: conecta el proyecto de REAPER preparado.'
}
case "${1:-}" in
    --reaper) receiver=true; backend=bridge; shift ;;
    --bridge) backend=bridge; shift ;;
    --help|-h) usage; exit 0 ;;
esac
if [[ "${1:-}" == -- ]]; then shift; fi
if (( $# > 1 )); then usage >&2; exit 2; fi
if [[ ! -r "$profile/plugins/oxiguitar-midi-out.oxp" ]]; then
    echo 'Build and install MIDI Out first. / Compila e instala MIDI Out primero.' >&2
    exit 1
fi
score=()
sync_args=()
playback_args=()
# OxiGuitar 0.29.4 ships the Playback events and export barrier. Older
# releases keep the legacy behavior unless explicitly opted in.
version=$(LC_ALL=C flatpak info "$app" | awk '$1 == "Version:" { print $2 }')
if [[ -v OXIGUITAR_MIDI_PLAYBACK_EVENTS ]]; then
    playback_args+=(--env="OXIGUITAR_MIDI_PLAYBACK_EVENTS=$OXIGUITAR_MIDI_PLAYBACK_EVENTS")
elif [[ -n "$version" ]] && printf '%s\n' 0.29.4 "$version" | sort -V -C; then
    playback_args+=(--env=OXIGUITAR_MIDI_PLAYBACK_EVENTS=1)
fi
if "$receiver" && [[ -r "$share_dir/reaper/backing-score" ]]; then
    mapfile -t backing < "$share_dir/reaper/backing-score"
    if (( ${#backing[@]} == 3 )) && [[ -r "${backing[0]}" ]]; then
        if (( $# == 0 )); then set -- "${backing[0]}"; fi
        sync_args+=(--env="OXIGUITAR_SYNC_SCORE=${backing[1]}"$'\t'"${backing[2]}")
    fi
fi
if "$receiver" && (( $# == 0 )); then
    set -- "$profile/two-strings-and-kit.gp5"
fi
if (( $# )); then
    path=$(realpath -e -- "$1")
    score=(@@ "$path" @@)
fi

if [[ "$backend" == bridge ]]; then
    socket_dir="${XDG_RUNTIME_DIR:?}/app/$app"
    socket="$socket_dir/midi-out.sock"
    unit=oxiguitar-midi-out-bridge
    umask 077
    mkdir -p -- "$socket_dir"
    if ! systemctl --user is-active --quiet "$unit.service"; then
        systemd-run --user --quiet --collect --unit="$unit" "$share_dir/oxiguitar-midi-bridge" "$socket" ||
            systemctl --user is-active --quiet "$unit.service"
    fi
    for ((attempt=0; attempt<100; attempt++)); do
        [[ -S "$socket" ]] && break
        sleep 0.05
    done
    if [[ ! -S "$socket" ]]; then
        echo "MIDI bridge unavailable / Puente MIDI no disponible ($unit)." >&2; exit 1
    fi
fi
if "$receiver"; then
    OXI_MIDI_PORT_NAME='OxiGuitar MIDI Out' "$share_dir/tools/reaper-receiver.sh"
fi
exec flatpak run --env=OXIGUITAR_HOME="$profile" --env=OXIGUITAR_MIDI_BACKEND="$backend" \
    "${sync_args[@]}" "${playback_args[@]}" \
    --file-forwarding "$app" "${score[@]}"
