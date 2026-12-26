#!/bin/bash
set -euo pipefail
# Use GitHub's asset digest; never execute an unchecked archive.
download() {
  local repo=$1 tag=$2 name=$3 path=$4 digest
  digest=$(gh api "repos/$repo/releases/tags/$tag" --jq ".assets[] | select(.name == \"$name\") | .digest" | tr -d '\r')
  [[ "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || { echo "Missing digest: $name"; exit 1; }
  gh release download "$tag" -R "$repo" -p "$name" -O "$path"
  python -c 'import hashlib, sys
with open(sys.argv[1], "rb") as f:
    if hashlib.file_digest(f, "sha256").hexdigest() != sys.argv[2]:
        sys.exit("Asset checksum mismatch")' "$path" "${digest#sha256:}"
}
dir=target/runtime
suffix=
ext=tar.gz
case "$RUNNER_OS" in
  macOS)
    dir=target
    case "$(uname -m)" in
      arm64) triple=aarch64-apple-darwin ;;
      x86_64) triple=x86_64-apple-darwin ;;
      *) echo "Unsupported macOS architecture" >&2; exit 1 ;;
    esac
    ;;
  Windows) pdfium=pdfium.dll; suffix=.exe; ext=zip; triple=x86_64-pc-windows-msvc ;;
  Linux) pdfium=libpdfium.so; triple=x86_64-unknown-linux-musl ;;
  *) exit 1 ;;
esac
mkdir -p "$dir/tex-cache"
version=0.17.0
download tectonic-typesetting/tectonic "tectonic@$version" "tectonic-$version-$triple.$ext" "target/tool.$ext"
if [[ "$ext" == zip ]]; then
  python -c 'from pathlib import Path
from zipfile import ZipFile
import sys
with ZipFile("target/tool.zip") as archive:
    entry, = (name for name in archive.namelist() if Path(name).name == "tectonic.exe")
    (Path(sys.argv[1]) / "tectonic.exe").write_bytes(archive.read(entry))' "$dir"
else
  tar -xzf target/tool.tar.gz -C "$dir" tectonic
fi
engine="$dir/tectonic$suffix"
chmod +x "$engine"
export TECTONIC_CACHE_DIR="$(python -c 'from pathlib import Path; import sys; print(Path(sys.argv[1]).resolve().as_posix())' "$dir/tex-cache" | tr -d '\r')"
"$engine" --untrusted -r 0 -o target tests/fixtures/latex/smoke.tex
if [[ "$RUNNER_OS" == Linux ]]; then
  download AppImage/appimagetool continuous appimagetool-x86_64.AppImage target/appimagetool
  chmod +x target/appimagetool
fi
if [[ "$RUNNER_OS" != macOS ]]; then
  python packaging/pdfium.py
  for var in "INKSTONE_TECTONIC=$engine" "INKSTONE_TEX_CACHE=$dir/tex-cache" "INKSTONE_PDFIUM=$dir/$pdfium"; do
    path=$(realpath "${var#*=}")
    if [[ "$RUNNER_OS" == Windows ]]; then path=$(cygpath -m "$path"); fi
    echo "${var%%=*}=$path" >> "$GITHUB_ENV"
  done
fi
