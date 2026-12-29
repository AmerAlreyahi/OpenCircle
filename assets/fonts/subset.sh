#!/bin/sh
# Rebuilds NotoSansKR.ttf and NotoSansBengali.ttf (OFL, see OFL-*.txt).
# Korean: the syllables of the app's string table plus the 2,350 common ones of
# KS X 1001, and the compatibility jamo. Bengali: the whole block, the dandas and
# the joiners, with all shaping tables. Both: weights 400-700.
# Run it again after adding Korean strings (a test fails on a missing syllable).
# Needs uv.
set -eu
cd "$(dirname "$0")"
REV=d50d12f162efc7bde4ce60f64b03949c56c9f317
R=https://raw.githubusercontent.com/google/fonts/$REV/ofl
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -sfL "$R/notosanskr/NotoSansKR%5Bwght%5D.ttf" -o "$tmp/kr.ttf"
curl -sfL "$R/notosansbengali/NotoSansBengali%5Bwdth%2Cwght%5D.ttf" -o "$tmp/bn.ttf"
python3 - ../../src/shared/app_language/strings.rs "$tmp/kr.txt" <<'PY'
import sys
table = open(sys.argv[1], encoding="utf-8").read()
want = {c for c in table if "\uac00" <= c <= "\ud7a3"}
# KS X 1001: the syllables euc-kr writes in two bytes
want |= {c for c in map(chr, range(0xAC00, 0xD7A4)) if len(c.encode("euc_kr")) == 2}
open(sys.argv[2], "w", encoding="utf-8").write("".join(sorted(want)))
PY
ft() { uvx --from fonttools "$@"; }
ft fonttools varLib.instancer "$tmp/kr.ttf" wght=400:700 -o "$tmp/kr-w.ttf" -q
ft fonttools varLib.instancer "$tmp/bn.ttf" wdth=100 wght=400:700 -o "$tmp/bn-w.ttf" -q
ft pyftsubset "$tmp/kr-w.ttf" --text-file="$tmp/kr.txt" --unicodes=U+0020,U+3131-318E \
  --output-file=NotoSansKR.ttf --no-hinting
ft pyftsubset "$tmp/bn-w.ttf" --unicodes=U+0020,U+0964-0965,U+0980-09FF,U+200C-200D,U+25CC \
  --output-file=NotoSansBengali.ttf --no-hinting
