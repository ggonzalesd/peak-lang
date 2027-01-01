#!/bin/sh
# Renders the scene into design/onsen.webp. Needs node, chromium with a GPU, ffmpeg and magick.
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
node render.js 2160 1080 "$work" 48
magick -size 1080x540 xc:black -fill white -draw "roundrectangle 0,0 1079,539 28,28" "$work/mask.png"
ffmpeg -v error -y -framerate 12 -i "$work/%03d.png" -loop 1 -i "$work/mask.png" -filter_complex \
    "[0]scale=1080:540:flags=area,format=rgba[a];[1]format=gray[m];[a][m]alphamerge=shortest=1,format=yuva420p" \
    -frames:v 48 -c:v libwebp_anim -quality 60 -compression_level 4 -loop 0 ../onsen.webp
