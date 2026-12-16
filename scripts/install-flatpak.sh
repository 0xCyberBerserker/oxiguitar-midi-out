#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")/.." && pwd)
app=io.github.mateusrdp.OxiGuitar
profile="$HOME/.var/app/$app/data/midi-live"
share_dir="${XDG_DATA_HOME:-$HOME/.local/share}/oxiguitar-midi-out"
map_dir="$profile/data/barcelonacity.midi-out"
case "${1:-}" in
    --metal-gtx|'') ;;
    --help|-h) echo 'Usage / Uso: install-flatpak.sh [--metal-gtx]'; exit 0 ;;
    *) echo 'Usage / Uso: install-flatpak.sh [--metal-gtx]' >&2; exit 2 ;;
esac
if (( $# > 1 )); then echo 'Expected at most one option.' >&2; exit 2; fi

flatpak info "$app" >/dev/null
(cd "$root/dist" && sha256sum --strict -c SHA256SUMS)
umask 077
mkdir -p -- "$profile/plugins" "$map_dir" "$share_dir/tools"
# Rename complete files, including when rebuilding while a bridge is running.
stage=$(mktemp -- "$profile/plugins/.midi-out.XXXXXXXX")
bridge=$(mktemp -- "$share_dir/.bridge.XXXXXXXX")
trap 'rm -f -- "$stage" "$bridge"' EXIT
install -m 0600 "$root/dist/oxiguitar-midi-out.oxp" "$stage"
install -m 0700 "$root/dist/oxiguitar-midi-bridge" "$bridge"
mv -f -- "$stage" "$profile/plugins/oxiguitar-midi-out.oxp"
mv -f -- "$bridge" "$share_dir/oxiguitar-midi-bridge"
install -m 0700 "$root/scripts/open-flatpak.sh" "$share_dir/open-flatpak.sh"
install -m 0700 "$root/tools/reaper-receiver.sh" "$share_dir/tools/reaper-receiver.sh"
install -m 0600 "$root/tools/reaper-probe.lua" "$share_dir/tools/reaper-probe.lua"
install -m 0600 "$root/tools/reaper-ready.lua" "$share_dir/tools/reaper-ready.lua"
install -m 0600 "$root/tools/reaper-backing.lua" "$share_dir/tools/reaper-backing.lua"
if [[ ! -e "$profile/two-strings-and-kit.gp5" ]]; then
    install -m 0600 "$root/fixtures/two-strings-and-kit.gp5" "$profile/two-strings-and-kit.gp5"
fi
if [[ "${1:-}" == --metal-gtx && ! -e "$map_dir/articulations.toml" ]]; then
    install -m 0600 "$root/examples/articulations.toml" "$map_dir/articulations.toml"
fi

# OxiGuitar 0.29 takes the first matching instrument. Give the DAW its
# own profile and only the playback and score-reader extensions it needs.
if [[ ! -e "$profile/settings.json" ]]; then
    python3 - "$profile" <<'PY'
import json
import sys
from pathlib import Path
profile = Path(sys.argv[1])
settings = {"plugin_folders": [str(profile / "plugins"), "/app/lib/oxiguitar/guitarpro/plugins", "/app/lib/oxiguitar/pipewire/plugins"]}
with (profile / "settings.json").open("x", encoding="utf-8") as output:
    json.dump(settings, output, indent=2)
    output.write("\n")
PY
fi
printf 'MIDI Out profile: %s\n' "$profile"
