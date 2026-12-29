#!/usr/bin/env bash
# Run after cargo tauri icon. Its legacy Android masks crop the default icon
# down to the centre, cutting off the first and last steps of this mark.
set -euo pipefail
cd "$(dirname "$0")"
res=../gen/android/app/src/main/res
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT

render_legacy_icons() {
    local name=$1 radius=$2
    local density pixels
    # The cells already fit inside the central 66 dp circle.
    {
        cat <<SVG
<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="16 16 76 76">
SVG
        sed -n '/<defs>/,/<\/defs>/p' iron.svg
        echo "<rect x=\"18\" y=\"18\" width=\"72\" height=\"72\" rx=\"$radius\" fill=\"url(#ember)\"/>"
        sed -n '/<g transform=/,$p' cells.svg
    } > "$temp/icon.svg"
    cargo tauri icon "$temp/icon.svg" -p 48 -p 72 -p 96 -p 144 -p 192 -o "$temp"
    while read -r density pixels; do
        cp "$temp/${pixels}x${pixels}.png" "$res/mipmap-$density/$name.png"
    done <<'SIZES'
mdpi 48
hdpi 72
xhdpi 96
xxhdpi 144
xxxhdpi 192
SIZES
}
render_legacy_icons ic_launcher 14
render_legacy_icons ic_launcher_round 36
