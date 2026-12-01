#!/usr/bin/env bash
# Regenerates the region detection fixtures from page.html.
# Needs Google Chrome and ImageMagick 7. Output depends on the local font
# stack, so regenerate all files together and re-check the tests' expectations.
set -euo pipefail

cd "$(dirname "$0")"
chrome="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
page="file://$PWD/page.html"

render() {
  local name=$1 query=$2
  "$chrome" --headless --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
    --window-size=1280,1400 --screenshot="$PWD/$name.png" "$page$query" 2>/dev/null
  magick "$name.png" -strip "$name.png"
}

render base ""
render base_again ""
render border "?v=border"
render ring "?v=ring"
render shadow "?v=shadow"
render text "?v=text"
render layout "?v=layout"
render two "?v=two-a&v=two-b"

if ! magick compare -metric AE base.png base_again.png null: 2>/dev/null; then
  echo "Chrome rendering is not deterministic; fixtures would be unreliable" >&2
  exit 1
fi
rm base_again.png

# Low-amplitude jitter (|delta| <= 2 per channel) over the heading, lede and
# buttons, plus isolated 1-2px speckles across the page: the kind of rendering
# noise that must not produce regions. Jitter is confined to one band because
# random pixels do not compress and would bloat the fixture.
magick base.png \
  \( +clone -crop 700x170+80+105 +repage -channel RGB -fx "u + (floor(rand()*5) - 2) / 255" +channel \) \
  -geometry +80+105 -composite \
  -fill "#7f7f7f" \
  -draw "point 101,203" -draw "point 640,90" -draw "point 1203,377" \
  -draw "point 333,1111" -draw "point 334,1111" -draw "point 900,700" \
  -draw "point 15,1290" -draw "point 1270,20" -draw "point 512,512" \
  -draw "point 777,1333" -draw "point 778,1334" -draw "point 60,640" \
  -strip noise.png

"$chrome" --headless --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
  --window-size=1280,1400 --dump-dom "$page" 2>/dev/null |
  sed -n '/<pre id="rects">/,/<\/pre>/p' | sed -e 's/.*<pre id="rects">//' -e 's:</pre>.*::' |
  sed -e 's/&gt;/>/g' > rects.exs

ls -la ./*.png rects.exs
