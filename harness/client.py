"""A small GTK window driven over stdin/stdout, standing in for any other program."""
import base64, json, sys, gi
gi.require_version('Gtk', '4.0'); gi.require_version('Gdk', '4.0')
from gi.repository import Gdk, GLib, Gtk

seen = {'keys': [], 'formats': [], 'pasted': None}

def activate(app):
    win = Gtk.Window(application=app, title=sys.argv[1], default_width=500, default_height=300)
    view = Gtk.TextView(); win.set_child(view)
    clip, buf = win.get_clipboard(), view.get_buffer()

    def key(_c, val, _code, mods):
        names = [n for n, m in (('Ctrl', Gdk.ModifierType.CONTROL_MASK), ('Shift', Gdk.ModifierType.SHIFT_MASK)) if mods & m]
        name = '+'.join(names + [(Gdk.keyval_name(val) or '?').lower()])
        seen['keys'].append(name)
        if name in ('Ctrl+v', 'Ctrl+Shift+v'):
            seen['formats'] = [m for m in clip.get_formats().to_string().split() if '/' in m]
            if 'image/png' in seen['formats']:
                clip.read_texture_async(None, lambda c, r: seen.update(pasted=c.read_texture_finish(r).get_width()))
        return False
    keys = Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE)
    keys.connect('key-pressed', key); win.add_controller(keys)

    def command(*_):
        line = sys.stdin.readline()
        if not line: app.quit(); return False
        cmd, out = json.loads(line), {}
        if 'copy' in cmd:
            parts = []
            for mime, value in cmd['copy'].items():
                data = open(value[1:], 'rb').read() if value.startswith('@') else base64.b64decode(value)
                parts.append(Gdk.ContentProvider.new_for_bytes(mime, GLib.Bytes.new(data)))
            out['ok'] = clip.set_content(Gdk.ContentProvider.new_union(parts))
        if 'state' in cmd:
            out = dict(seen, text=buf.get_text(*buf.get_bounds(), False))
        if 'read' in cmd:
            loop, got = GLib.MainLoop(), []
            def opened(c, r):
                stream, _ = c.read_finish(r); got.append(stream.read_bytes(1 << 20, None).get_data().decode()); loop.quit()
            clip.read_async([cmd['read']], 0, None, opened); loop.run(); out['data'] = got[0]
        if 'reset' in cmd:
            buf.set_text(''); seen.update(keys=[], formats=[], pasted=None)
        if 'focus' in cmd: win.present()
        print(json.dumps(out), flush=True); return True
    GLib.io_add_watch(sys.stdin, GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, command)
    win.connect('close-request', lambda *_: app.quit())
    win.present(); print('ready', flush=True)

app = Gtk.Application(application_id=sys.argv[2] if len(sys.argv) > 2 else None, flags=1 << 5)
app.connect('activate', activate); app.run([])
