#!/usr/bin/env bash
# Builds the sample library in tools/sample-library/books (gitignored):
#  - public-domain EPUBs from Standard Ebooks (the titles used in the mockups)
#  - generated edge-case EPUBs and CBZs (make_fixtures.py)
# Usage: tools/sample-library/fetch.sh [dest]
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEST="${1:-$HERE/books}"
mkdir -p "$DEST/Books" "$DEST/Comics"

BOOKS=(
  george-eliot/middlemarch
  herman-melville/moby-dick
  jane-austen/persuasion
  henry-david-thoreau/walden
  charlotte-bronte/jane-eyre
  edith-wharton/the-age-of-innocence
  elizabeth-gaskell/north-and-south
  charles-dickens/bleak-house
  willa-cather/my-antonia
)

for slug in "${BOOKS[@]}"; do
  file="$(echo "$slug" | tr '/' '_').epub"
  out="$DEST/Books/$file"
  if [[ -s "$out" ]]; then echo "have  $file"; continue; fi
  url="https://standardebooks.org/ebooks/$slug/downloads/$file?source=download"
  curl -fsSL -A "monterrey-sample-library" -o "$out.part" "$url"
  # Standard Ebooks returns an HTML page instead of a 404 for bad slugs; check it is a zip.
  if [[ "$(head -c 2 "$out.part")" != "PK" ]]; then
    echo "skip  $file (not an EPUB at $url)" >&2; rm -f "$out.part"; continue
  fi
  mv "$out.part" "$out"
  echo "fetch $file"
  sleep 1 # be polite
done

python3 "$HERE/make_fixtures.py" "$DEST"
echo "sample library ready in $DEST"
