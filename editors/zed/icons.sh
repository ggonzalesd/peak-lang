#!/bin/sh
# Adds the icons of Peak to a copy of the Material Icon Theme, because Zed uses
# one icon theme at a time.
# Usage: icons.sh <folder of the SVG files> <installed extensions of Zed> <extension>
set -eu

icons=$1
material=$2/material-icon-theme
extension=$3

rm -rf "$extension/icons" "$extension/icon_themes"
if [ ! -f "$material/icon_themes/material-icon-theme.json" ]; then
    echo "The Material Icon Theme is not installed in Zed, so there are no icons for Peak"
    exit 0
fi
if ! command -v jq > /dev/null; then
    echo "The icons for Zed need jq" >&2
    exit 1
fi
mkdir -p "$extension/icon_themes" "$extension/icons"
cp -R "$material/icons/." "$extension/icons/"
for icon in "$icons"/file-*.svg "$icons"/folder*.svg; do
    cp "$icon" "$extension/icons/peak-$(basename "$icon")"
done
jq '
  def files(shade): [["code", "test", "bytecode", "config", "lock"][]
    | {key: "peak-\(.)", value: {path: "./icons/peak-file-\(.)\(shade).svg"}}] | from_entries;
  def peak(shade): .file_icons += files(shade)
    | .file_suffixes += {peak: "peak-code", "test.peak": "peak-test", "spec.peak": "peak-test",
        peakc: "peak-bytecode"}
    | .file_stems += {"peak.toml": "peak-config", "peak.lock": "peak-lock"}
    | .named_directory_icons += {peak: {collapsed: "./icons/peak-folder.svg",
        expanded: "./icons/peak-folder-open.svg"}};
  .name = "Material Icon Theme with Peak"
  | .author = "The Peak project"
  | .themes = [.themes[]
      | (peak("-dark") | .name = "Material Icon Theme with Peak"),
        (peak("") | .name = "Material Icon Theme with Peak Light" | .appearance = "light")]
' "$material/icon_themes/material-icon-theme.json" > "$extension/icon_themes/peak.json"
