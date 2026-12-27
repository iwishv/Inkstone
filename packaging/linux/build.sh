#!/bin/bash
set -euo pipefail
version=$1
out="$PWD/target/dist/Moyink-$version-Linux-x64"
mkdir -p target/dist
work=$(mktemp -d target/linux.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
root="$work/deb"
app="$root/opt/moyink"
mkdir -p "$root/DEBIAN" "$root/usr/share/applications" "$root/usr/share/icons/hicolor/256x256/apps"
mkdir -p "$app"
cp -a target/runtime/. "$app/"
install -m755 target/release/moyink "$app/"
convert assets/icons/Moyink.png -resize 256x256 "$root/usr/share/icons/hicolor/256x256/apps/moyink.png"
install -m644 packaging/linux/moyink.desktop "$root/usr/share/applications/"
sed -i 's|^Exec=moyink$|Exec=/opt/moyink/moyink|' "$root/usr/share/applications/moyink.desktop"
sed "s/@VERSION@/$version/" packaging/linux/control > "$root/DEBIAN/control"
dpkg-deb --root-owner-group --build "$root" "$out.deb"
dpkg-deb --info "$out.deb"
cp packaging/linux/moyink.desktop "$app/"
cp "$root/usr/share/icons/hicolor/256x256/apps/moyink.png" "$app/"
ln -s moyink "$app/AppRun"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 target/appimagetool "$app" "$out.AppImage"
chmod +x "$out.AppImage"
(cd "$work" && "$out.AppImage" --appimage-extract)
test -x "$work/squashfs-root/AppRun"
test -s "$work/squashfs-root/libpdfium.so"
