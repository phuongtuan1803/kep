// Gives the focus back to the window the user came from and presses the paste keys there.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

const FOCUS_LIMIT = 300;
const KEYS_LIMIT = 1000;
const STEP = 8;
const OWN = 'application/x-kep-item';
const HELD = Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.CONTROL_MASK | Clutter.ModifierType.MOD1_MASK |
    Clutter.ModifierType.MOD4_MASK | Clutter.ModifierType.SUPER_MASK;

export class Paster {
    constructor(settings) {
        this._settings = settings;
        this._target = null;
        this._timer = 0;
        this._keyboard = Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    }

    destroy() {
        if (this._timer) GLib.source_remove(this._timer);
        this._target = this._keyboard = null;
    }

    // Call before the popup of this process appears.
    remember(pid) {
        const w = global.display.focus_window;
        if (w?.get_pid() !== pid) this._target = w;
    }

    // Calls done('ok' | 'no-window' | 'keys-held' | 'not-taken' | 'busy'). Presses nothing unless it is 'ok'.
    paste(done) {
        if (this._timer) return done('busy');
        const target = this._target;
        if (!target || !global.display.list_all_windows().includes(target)) return done('no-window');
        target.activate(global.get_current_time());
        const start = GLib.get_monotonic_time();
        const step = () => {
            const waited = (GLib.get_monotonic_time() - start) / 1000;
            const focused = global.display.focus_window === target;
            // With Shift still down, Ctrl+V would arrive as Ctrl+Shift+V.
            const held = global.get_pointer()[2] & HELD;
            // Until the item really is on the clipboard, the keys would paste whatever was there before.
            const taken = global.display.get_selection().get_mimetypes(Meta.SelectionType.SELECTION_CLIPBOARD).includes(OWN);
            let result = null;
            if (focused && !held && taken) result = 'ok';
            else if (!taken && waited > FOCUS_LIMIT) result = 'not-taken';
            else if (!focused && waited > FOCUS_LIMIT) result = 'no-window';
            else if (held && waited > KEYS_LIMIT) result = 'keys-held';
            if (!result) return GLib.SOURCE_CONTINUE;
            this._timer = 0;
            if (result === 'ok') this._press(this._isTerminal(target));
            done(result);
            return GLib.SOURCE_REMOVE;
        };
        if (step()) this._timer = GLib.timeout_add(GLib.PRIORITY_HIGH, STEP, step);
    }

    _press(shift) {
        const keys = [Clutter.KEY_Control_L, ...shift ? [Clutter.KEY_Shift_L] : [], Clutter.KEY_v];
        const send = (key, state) => this._keyboard.notify_keyval(GLib.get_monotonic_time(), key, state);
        for (const k of keys) send(k, Clutter.KeyState.PRESSED);
        for (const k of keys.reverse()) send(k, Clutter.KeyState.RELEASED);
    }

    _isTerminal(w) {
        const names = [Shell.WindowTracker.get_default().get_window_app(w)?.get_id(), w.get_wm_class(), w.get_gtk_application_id()]
            .filter(n => n).map(n => n.toLowerCase().replace(/\.desktop$/, ''));
        return this._settings.get_strv('terminals').some(t => names.includes(t.toLowerCase().replace(/\.desktop$/, '')));
    }
}
