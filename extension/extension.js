// SPDX-License-Identifier: GPL-3.0-or-later
// The part of Kep that only GNOME Shell can do. All decisions about content are made in the app.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {ClipboardWatcher} from './clipboard.js';
import {Paster} from './paste.js';
import {PopupPlacer} from './window.js';

const APP = 'io.github.kep.Kep';
const NAME = 'io.github.kep.Shell';
const PATH = '/io/github/kep/Shell';
const IFACE = 'io.github.kep.Shell1';
const XML = `<node><interface name="${IFACE}">
<signal name="ClipboardChanged"><arg type="t"/><arg type="as"/><arg type="s"/><arg type="b"/></signal>
<signal name="ShowRequested"><arg type="x"/></signal>
<method name="Read"><arg type="t" direction="in"/><arg type="s" direction="in"/><arg type="h" direction="in"/></method>
<method name="Current"><arg type="t" direction="out"/><arg type="as" direction="out"/><arg type="s" direction="out"/><arg type="b" direction="out"/></method>
<method name="WindowReady"/>
<method name="Paste"><arg type="s" direction="out"/></method>
<method name="Capture"><arg type="b" direction="in"/></method>
<property name="Version" type="u" access="read"/>
</interface></node>`;
const DBUS = ['org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus'];

export default class KepExtension extends Extension {
    enable() {
        this.requestedAt = 0;
        this._capture = 0;
        this._app = null;
        this._appPid = 0;
        this._starts = [];
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, APP, Gio.BusNameWatcherFlags.NONE,
            (_c, _n, owner) => this._appAppeared(owner), () => this._appVanished());
        this._clipboard = new ClipboardWatcher((...change) =>
            this._emit('ClipboardChanged', new GLib.Variant('(tassb)', change)));
        const settings = this.getSettings();
        this._placer = new PopupPlacer();
        this._paster = new Paster(settings);
        this._dbus = Gio.DBusExportedObject.wrapJSObject(XML, this);
        this._dbus.export(Gio.DBus.session, PATH);
        this._name = Gio.bus_own_name(Gio.BusType.SESSION, NAME, Gio.BusNameOwnerFlags.NONE, null, null, null);
        Main.wm.addKeybinding('open-history', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this._show());
        if (GLib.getenv('KEP_TEST')) {
            import('./testing.js').then(m => { if (this._dbus) this._testing = new m.Testing(this); })
                .catch(e => console.error(`Kep: ${e.message}`));
        }
    }

    // GNOME calls this on every screen lock too, so it must not undo anything the user has set up.
    disable() {
        this._endCapture();
        Main.wm.removeKeybinding('open-history');
        this._testing?.destroy();
        this._placer.destroy();
        this._paster.destroy();
        this._clipboard.destroy();
        this._dbus.unexport();
        Gio.bus_unown_name(this._name);
        Gio.bus_unwatch_name(this._watch);
        this._testing = this._placer = this._paster = this._clipboard = this._dbus = this._app = null;
    }

    get Version() { return 1; }

    ReadAsync([serial, format, index], invocation) {
        // Taken out of the message: a copy left in there would keep the pipe open until garbage collection.
        const fds = invocation.get_message().get_unix_fd_list()?.steal_fds() ?? [];
        const fd = this._allowed(invocation) ? fds[index] ?? -1 : null;
        for (const f of fds) if (f !== fd) GLib.close(f);
        if (fd === null) return;
        if (fd < 0) return invocation.return_dbus_error(`${IFACE}.Failed`, 'No pipe');
        this._clipboard.read(serial, format, fd, (error, message) => {
            if (error) invocation.return_dbus_error(`${IFACE}.${error}`, message);
            else invocation.return_value(null);
        });
    }

    CurrentAsync(_args, invocation) {
        if (this._allowed(invocation)) invocation.return_value(new GLib.Variant('(tassb)', this._clipboard.current()));
    }

    WindowReadyAsync(_args, invocation) {
        if (!this._allowed(invocation)) return;
        this._expectPopup();
        invocation.return_value(null);
    }

    PasteAsync(_args, invocation) {
        if (this._allowed(invocation)) this._paster.paste(result => invocation.return_value(new GLib.Variant('(s)', [result])));
    }

    // While the settings wait for a new shortcut, GNOME's own shortcuts reach the settings window too.
    CaptureAsync([on], invocation) {
        if (!this._allowed(invocation)) return;
        this._endCapture();
        if (on) {
            this._filter = global.window_manager.connect('filter-keybinding', () => true);
            this._capture = GLib.timeout_add_seconds(GLib.PRIORITY_DEFAULT, 10, () => { this._endCapture(); return GLib.SOURCE_REMOVE; });
        }
        invocation.return_value(null);
    }

    _endCapture() {
        if (!this._capture) return;
        GLib.source_remove(this._capture);
        this._capture = 0;
        global.window_manager.disconnect(this._filter);
    }

    _expectPopup() {
        this._paster.remember(this._appPid);
        this._placer.expect(this._appPid);
    }

    _show() {
        this.requestedAt = GLib.get_monotonic_time();
        if (this._app) { this._emitShow(); return; }
        // Not running: start it, and show the popup as soon as it answers.
        this._showWhenReady = true;
        this._startApp();
    }

    _emitShow() {
        this._expectPopup();
        this._emit('ShowRequested', new GLib.Variant('(x)', [this.requestedAt]));
    }

    // Also called at login, when the app has not started yet. Without the app nothing is recorded, so it is started
    // again if it ever stops, but not for ever if it cannot run.
    _appVanished() {
        this._endCapture();
        this._app = null;
        this._appPid = 0;
        const now = GLib.get_monotonic_time();
        this._starts = this._starts.filter(t => now - t < 60e6);
        if (this._starts.length >= 3) {
            Main.notify('Kep', 'Kep keeps stopping. New copies are not saved. Open Kep to start it again.');
            return;
        }
        this._starts.push(now);
        this._startApp();
    }

    _startApp() {
        Gio.DBus.session.call(...DBUS, 'StartServiceByName', new GLib.Variant('(su)', [APP, 0]), null,
            Gio.DBusCallFlags.NONE, -1, null, (c, r) => {
                try { c.call_finish(r); } catch (e) { this._showWhenReady = false; console.warn(`Kep: ${e.message}`); }
            });
    }

    _appAppeared(owner) {
        this._app = owner;
        Gio.DBus.session.call(...DBUS, 'GetConnectionUnixProcessID', new GLib.Variant('(s)', [owner]), null,
            Gio.DBusCallFlags.NONE, -1, null, (c, r) => {
                try { if (this._app === owner) [this._appPid] = c.call_finish(r).deepUnpack(); } catch { /* It has gone again. */ }
            });
        if (this._showWhenReady) { this._showWhenReady = false; this._emitShow(); }
    }

    // Formats and app names are private as well, so signals go to Kep alone.
    _emit(signal, args) {
        if (this._app) Gio.DBus.session.emit_signal(this._app, PATH, IFACE, signal, args);
    }

    _allowed(invocation) {
        if (this._app && invocation.get_sender() === this._app) return true;
        invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', 'Only Kep may use this');
        return false;
    }
}
