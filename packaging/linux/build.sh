#!/bin/bash
set -euo pipefail
version=$1
out="$PWD/target/dist/Inkstone-$version-Linux-x64"
mkdir -p target/dist
work=$(mktemp -d target/linux.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
root="$work/deb"
app="$root/opt/inkstone"
mkdir -p "$root/DEBIAN" "$root/usr/share/applications" "$root/usr/share/icons/hicolor/256x256/apps"
mkdir -p "$app"
cp -a target/runtime/. "$app/"
install -m755 target/release/inkstone "$app/"
convert assets/icons/Inkstone.png -resize 256x256 "$root/usr/share/icons/hicolor/256x256/apps/inkstone.png"
install -m644 packaging/linux/inkstone.desktop "$root/usr/share/applications/"
sed -i 's|^Exec=inkstone$|Exec=/opt/inkstone/inkstone|' "$root/usr/share/applications/inkstone.desktop"
sed "s/@VERSION@/$version/" packaging/linux/control > "$root/DEBIAN/control"
dpkg-deb --root-owner-group --build "$root" "$out.deb"
dpkg-deb --info "$out.deb"
cp packaging/linux/inkstone.desktop "$app/"
cp "$root/usr/share/icons/hicolor/256x256/apps/inkstone.png" "$app/"
ln -s inkstone "$app/AppRun"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 target/appimagetool "$app" "$out.AppImage"
chmod +x "$out.AppImage"
(cd "$work" && "$out.AppImage" --appimage-extract)
test -x "$work/squashfs-root/AppRun"
test -s "$work/squashfs-root/libpdfium.so"
