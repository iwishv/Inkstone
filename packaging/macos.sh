#!/bin/bash
set -euo pipefail
case "$(uname -m)" in
  arm64) arch=arm64 ;;
  x86_64) arch=x64 ;;
  *) exit 1 ;;
esac
mkdir -p target/dist
stage=$(mktemp -d target/dmg.XXXXXXXX)
trap 'rm -rf "$stage"' EXIT
app="$stage/墨页.app"
make app APP="$app"
for bin in inkstone tectonic; do
  lipo "$app/Contents/MacOS/$bin" -verify_arch "$(uname -m)"
done
codesign --verify --deep --strict "$app"
ln -s /Applications "$stage/Applications"
out="target/dist/Inkstone-$1-macOS-$arch.dmg"
hdiutil create -ov -volname Inkstone -srcfolder "$stage" -format UDZO "$out"
hdiutil verify "$out"
