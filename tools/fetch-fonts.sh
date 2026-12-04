#!/usr/bin/env bash
# Downloads the bundled OFL fonts (Literata, DM Sans) from google/fonts at a pinned
# commit into the app and web asset folders. Fonts are committed; re-run only to update.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REV="${FONTS_REV:-06bfe0d62a98375cb09c942fa18e68bd32cff057}"
BASE="https://raw.githubusercontent.com/google/fonts/$REV/ofl"
FILES=(
  "literata/Literata[opsz,wght].ttf:Literata.ttf"
  "literata/Literata-Italic[opsz,wght].ttf:Literata-Italic.ttf"
  "literata/OFL.txt:Literata-OFL.txt"
  "dmsans/DMSans[opsz,wght].ttf:DMSans.ttf"
  "dmsans/DMSans-Italic[opsz,wght].ttf:DMSans-Italic.ttf"
  "dmsans/OFL.txt:DMSans-OFL.txt"
  # Reading-font choices in the settings sheet (plan S5.1.1).
  "newsreader/Newsreader[opsz,wght].ttf:Newsreader.ttf"
  "newsreader/Newsreader-Italic[opsz,wght].ttf:Newsreader-Italic.ttf"
  "newsreader/OFL.txt:Newsreader-OFL.txt"
  "sourceserif4/SourceSerif4[opsz,wght].ttf:SourceSerif4.ttf"
  "sourceserif4/SourceSerif4-Italic[opsz,wght].ttf:SourceSerif4-Italic.ttf"
  "sourceserif4/OFL.txt:SourceSerif4-OFL.txt"
  "atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext[wght].ttf:AtkinsonHyperlegibleNext.ttf"
  "atkinsonhyperlegiblenext/AtkinsonHyperlegibleNext-Italic[wght].ttf:AtkinsonHyperlegibleNext-Italic.ttf"
  "atkinsonhyperlegiblenext/OFL.txt:AtkinsonHyperlegibleNext-OFL.txt"
)
for dest in "$ROOT/app/assets/fonts" "$ROOT/web/public/fonts"; do mkdir -p "$dest"; done
for entry in "${FILES[@]}"; do
  src="${entry%%:*}"; name="${entry##*:}"
  url="$BASE/$(printf '%s' "$src" | sed 's/\[/%5B/g; s/\]/%5D/g')"
  curl -fsSL "$url" -o "$ROOT/app/assets/fonts/$name"
  cp "$ROOT/app/assets/fonts/$name" "$ROOT/web/public/fonts/$name"
  echo "fetched $name"
done
