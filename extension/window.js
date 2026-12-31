// Puts Kep's popup near the pointer before it is seen.
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export class PopupPlacer {
    constructor() {
        this._pid = 0;
        this._id = global.display.connect('window-created', (_d, w) => {
            if (!this._pid || w.get_pid() !== this._pid) return;
            this._pid = 0;
            Main.wm.skipNextEffect(w.get_compositor_private());
            const id = w.connect('shown', () => { w.disconnect(id); this._place(w); });
        });
    }

    destroy() { global.display.disconnect(this._id); }

    expect(pid) { this._pid = pid; }

    _place(w) {
        const [px, py] = global.get_pointer();
        const area = Main.layoutManager.getWorkAreaForMonitor(global.display.get_current_monitor());
        const r = w.get_frame_rect();
        const fit = (p, start, room, size) => Math.max(start, Math.min(p, start + room - size));
        w.move_frame(true, fit(px, area.x, area.width, r.width), fit(py, area.y, area.height, r.height));
        w.activate(global.get_current_time());
    }
}
