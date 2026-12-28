#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-only
# Download MuPDF and libwebp in the versions KOReader v2026.07.1 uses, check
# them and put what is compiled into source/, with KOReader's patches applied
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"

fetch() {
    local file="download/$1" url="$2" sum="$3"
    [[ -f $file ]] || curl --fail --location --silent --show-error --output "$file" "$url"
    echo "$sum  $file" | shasum -a 256 -c - >/dev/null || {
        echo "$file has the wrong checksum, delete it and try again" >&2
        exit 1
    }
}

mkdir -p download
fetch mupdf.tar.gz https://mupdf.com/downloads/archive/mupdf-1.27.2-source.tar.gz \
    553867b135303dc4c25ab67c5f234d8e900a0e36e66e8484d99adc05fe1e8737
fetch libwebp.tar.gz https://storage.googleapis.com/downloads.webmproject.org/releases/webp/libwebp-1.6.0.tar.gz \
    e4ab7009bf0629fd11982d4c2aa83964cf244cffba7347ecd39019a9e38c4564

rm -rf source
mkdir -p source/mupdf source/libwebp
m=mupdf-1.27.2-source
tar -xzf download/mupdf.tar.gz -C source/mupdf --strip-components=1 \
    $m/COPYING $m/README $m/include $m/source/fitz $m/source/pdf \
    $m/thirdparty/jbig2dec $m/thirdparty/openjpeg $m/thirdparty/libjpeg \
    $m/thirdparty/mujs $m/scripts/libjpeg $m/generated/resources/fonts/urw
mv source/mupdf/scripts/libjpeg source/mupdf/libjpeg-config
rm -rf source/mupdf/scripts
w=libwebp-1.6.0
tar -xzf download/libwebp.tar.gz -C source/libwebp --strip-components=1 $w/COPYING $w/PATENTS $w/src

for p in patches/*.patch; do
    patch -p1 --forward --fuzz=0 --no-backup-if-mismatch -d source/mupdf -i "$PWD/$p" >/dev/null || {
        echo "$p no longer applies" >&2
        exit 1
    }
done
echo "MuPDF 1.27.2 and libwebp 1.6.0 are in $PWD/source"
