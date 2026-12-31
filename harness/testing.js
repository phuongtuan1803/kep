// Test control. Copied in by the harness only; never part of a package.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

const XML = `<node><interface name="io.github.kep.Test1">
<method name="Key"><arg type="u" direction="in"/><arg type="b" direction="in"/></method>
<method name="Pointer"><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
<method name="Click"/>
<method name="Lock"/>
<method name="Mark"/>
<method name="Focus"><arg type="s" direction="out"/></method>
<method name="Windows"><arg type="s" direction="out"/></method>
<method name="FirstFrames"><arg type="s" direction="out"/></method>
<method name="Shot"><arg type="s" direction="in"/></method>
</interface></node>`;
const now = () => GLib.get_monotonic_time();

export class Testing {
    constructor(ext) {
        this._ext = ext; this._frames = [];
        const seat = Clutter.get_default_backend().get_default_seat();
        this._kbd = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._mouse = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        this._id = global.display.connect('window-created', (_d, w) => {
            const actor = w.get_compositor_private();
            const id = actor.connect('first-frame', () => {
                actor.disconnect(id);
                const r = w.get_frame_rect(), t0 = ext.requestedAt;
                const row = {title: w.title, x: r.x, y: r.y, w: r.width, h: r.height, frame: (now() - t0) / 1000};
                const p = global.stage.connect('after-paint', () => {
                    global.stage.disconnect(p); row.painted = (now() - t0) / 1000; this._frames.push(row);
                });
                global.stage.queue_redraw();
            });
        });
        this._dbus = Gio.DBusExportedObject.wrapJSObject(XML, this);
        this._dbus.export(Gio.DBus.session, '/io/github/kep/Shell');
    }
    destroy() { global.display.disconnect(this._id); this._dbus.unexport(); }
    Key(k, down) { this._kbd.notify_keyval(now(), k, down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED); }
    Pointer(x, y) { this._mouse.notify_absolute_motion(now(), x, y); }
    Click() {
        this._mouse.notify_button(now(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.PRESSED);
        this._mouse.notify_button(now(), Clutter.BUTTON_PRIMARY, Clutter.ButtonState.RELEASED);
    }
    // What GNOME does to every extension around a screen lock.
    Lock() {
        const ext = this._ext;
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 50, () => { ext.disable(); return GLib.SOURCE_REMOVE; });
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 900, () => { ext.enable(); return GLib.SOURCE_REMOVE; });
    }
    Mark() { this._ext.requestedAt = now(); }
    Focus() { return global.display.focus_window?.title ?? ''; }
    Windows() {
        return JSON.stringify(global.display.list_all_windows().map(w => {
            const r = w.get_frame_rect(); return {title: w.title, x: r.x, y: r.y, w: r.width, h: r.height};
        }));
    }
    FirstFrames() { return JSON.stringify(this._frames.splice(0)); }
    Shot(path) {
        const st = Gio.File.new_for_path(path).replace(null, false, 0, null);
        new Shell.Screenshot().screenshot(false, st, (o, r) => { o.screenshot_finish(r); st.close(null); });
    }
}
