#!/bin/bash
# Builds target/kep_<version>_<arch>.deb. Needs cargo, libgtk-4-dev, libglib2.0-dev-bin and dpkg-dev.
set -euo pipefail
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1); A=$(dpkg --print-architecture); D=target/deb/kep
# Keeps the folders of the person who builds it out of the program.
RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/kep" \
    cargo build --release --locked -p kep --target-dir target/package
rm -rf target/deb; mkdir -p target/deb/debian
E=$D/usr/share/gnome-shell/extensions/kep@kep.github.io
install -Dm755 target/package/release/kep "$D/usr/bin/kep"; strip "$D/usr/bin/kep"
install -Dm644 -t "$E" extension/*.js extension/metadata.json
install -Dm644 -t "$E/schemas" extension/schemas/*.gschema.xml
glib-compile-schemas --strict "$E/schemas"
install -Dm644 -t "$D/usr/share/dbus-1/services" packaging/io.github.kep.Kep.service
install -Dm644 -t "$D/usr/share/applications" packaging/io.github.kep.Kep.desktop
for i in packaging/icons/*.png; do
    n=$(basename "$i" .png); install -Dm644 "$i" "$D/usr/share/icons/hicolor/${n}x$n/apps/io.github.kep.Kep.png"
done
install -dm755 "$D/usr/share/doc" "$D/usr/share/doc/kep"
cat > "$D/usr/share/doc/kep/copyright" <<C
Kep, clipboard history for GNOME
Source: https://github.com/phuongtuan1803/kep
Copyright: 2026-2027 the Kep authors
Licence: GPL-3.0-or-later, see /usr/share/common-licenses/GPL-3
The libraries built into the program have their own licences, see third-party.gz.
C
python3 packaging/third-party.py | gzip -9n > "$D/usr/share/doc/kep/third-party.gz"
chmod 644 "$D/usr/share/doc/kep/"* "$E/schemas/gschemas.compiled"
printf 'Source: kep\n\nPackage: kep\nArchitecture: any\n' > target/deb/debian/control
LIBS=$(cd target/deb && dpkg-shlibdeps -O kep/usr/bin/kep 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
mkdir "$D/DEBIAN"
cat > "$D/DEBIAN/control" <<C
Package: kep
Version: $V
Architecture: $A
Maintainer: Kep developers <kep@localhost>
Installed-Size: $(du -sk "$D/usr" | cut -f1)
Depends: $LIBS, gnome-shell (>= 50~)
Section: utils
Priority: optional
Description: Clipboard history for GNOME
 Super+V shows the texts, images and files you copied. Pick one and it is
 pasted into the window you came from. After installing, log out and in once,
 then open Kep and press Turn on.
C
dpkg-deb --root-owner-group -Zxz --build "$D" "target/kep_${V}_$A.deb" >/dev/null
echo "target/kep_${V}_$A.deb"
