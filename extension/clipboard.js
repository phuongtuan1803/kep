// Announces clipboard changes and streams one format at a time. Knows nothing about what the content means.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import GioUnix from 'gi://GioUnix';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

const CLIPBOARD = Meta.SelectionType.SELECTION_CLIPBOARD;

export class ClipboardWatcher {
    constructor(onChange) {
        // Never repeats, not even after the extension was switched off and on.
        this._serial = GLib.get_monotonic_time();
        this._byShell = true;
        this._reads = new Set();
        this._selection = global.display.get_selection();
        this._id = this._selection.connect('owner-changed', (_s, type, source) => {
            if (type !== CLIPBOARD) return;
            this._serial++;
            // Mutter gives back lost content from a memory source; a copy made by a program never is one.
            this._byShell = source instanceof Meta.SelectionSourceMemory;
            onChange(...this.current());
        });
    }

    current() {
        const app = Shell.WindowTracker.get_default().focus_app;
        return [this._serial, this._selection.get_mimetypes(CLIPBOARD), app?.get_id() ?? '', this._byShell];
    }

    destroy() {
        this._selection.disconnect(this._id);
        for (const c of this._reads) c.cancel();
    }

    // Takes over fd. Calls done(null) or done(error name, message).
    read(serial, format, fd, done) {
        const out = GioUnix.OutputStream.new(fd, true);
        const end = (...result) => { out.close_async(0, null, null); done(...result); };
        if (serial !== this._serial) return end('Stale', 'The clipboard has changed');
        if (!this._selection.get_mimetypes(CLIPBOARD).includes(format)) return end('NoFormat', 'Not offered');
        const cancel = new Gio.Cancellable();
        this._reads.add(cancel);
        this._selection.transfer_async(CLIPBOARD, format, -1, out, cancel, (s, r) => {
            this._reads.delete(cancel);
            try { s.transfer_finish(r); end(null); } catch (e) { end('Failed', e.message); }
        });
    }
}
