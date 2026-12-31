#!/bin/bash
# Runs a command inside its own headless GNOME Shell: own home, bus, settings and runtime directory.
# usage: TAG=name session.sh <command...>     KEP_CPU=1 hides the GPU     KEP_OLD=30 pretends the extension is for GNOME 49     KEP_PKG=path tests an unpacked package
set -u
S=$(cd "$(dirname "$0")/.." && pwd); export KEP_SRC=$S OUT=$S/target/session/${TAG:-default}
rm -rf "$OUT"; mkdir -p -m700 "$OUT"/{home,rt,cfg,data/gnome-shell/extensions,cache,state}
E=$OUT/data/gnome-shell/extensions/kep@kep.github.io
if [ -n "${KEP_PKG:-}" ]; then export KEP_BIN=$KEP_PKG/usr/bin/kep; cp -r "$KEP_PKG/usr/share/gnome-shell/extensions/kep@kep.github.io" "$E"; else cp -r "$S/extension" "$E"; fi; cp "$S/harness/testing.js" "$E/"; glib-compile-schemas "$E/schemas"
[ -z "${KEP_OLD:-}" ] || sed -i 's/"50"/"49"/' "$E/metadata.json"
# Hides a Kep that is installed on this computer: the bus would start that one instead of the one under test.
mkdir -p "$OUT/data/dbus-1/services"; printf '[D-BUS Service]\nName=io.github.kep.Kep\nExec=/bin/false\n' > "$OUT/data/dbus-1/services/io.github.kep.Kep.service"
export HOME=$OUT/home XDG_RUNTIME_DIR=$OUT/rt XDG_CONFIG_HOME=$OUT/cfg XDG_DATA_HOME=$OUT/data XDG_CACHE_HOME=$OUT/cache \
  XDG_STATE_HOME=$OUT/state KEP_TEST=1 KEP_INSIDE=1 GIO_USE_VFS=local
# Settings go through a private dconf in $XDG_CONFIG_HOME, started on the private bus.
unset GSETTINGS_BACKEND DCONF_PROFILE DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS GNOME_SETUP_DISPLAY XAUTHORITY
exec timeout "${LIMIT:-100}" dbus-run-session -- bash -c '
gsettings set org.gnome.shell enabled-extensions "[\"kep@kep.github.io\"]"
gsettings --schemadir "$XDG_DATA_HOME/gnome-shell/extensions/kep@kep.github.io/schemas" set org.gnome.shell.extensions.kep turned-on true
gsettings set org.gnome.shell welcome-dialog-last-shown-version 99
gsettings set org.gnome.shell.keybindings toggle-message-tray "[\"<Super>m\"]"
gnome-shell --headless --wayland --no-x11 --wayland-display=wl-kep --virtual-monitor 1920x1080 >"$OUT/shell.log" 2>&1 & P=$!
for i in $(seq ${KEP_OLD:-150}); do
  gdbus call --session -d io.github.kep.Shell -o /io/github/kep/Shell -m io.github.kep.Test1.Focus >/dev/null 2>&1 && break
  kill -0 $P 2>/dev/null || { echo "GNOME Shell stopped"; tail -5 "$OUT/shell.log"; exit 3; }; sleep .1
done
export WAYLAND_DISPLAY=wl-kep GDK_BACKEND=wayland
"$@"; R=$?; kill $P; wait $P 2>/dev/null; exit $R' _ "$@" 2>"$OUT/stderr.log"
