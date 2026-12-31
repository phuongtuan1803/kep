import gc, os, subprocess, threading, time
from lib import *

IFACE = 'io.github.kep.Shell1'
signals = []
loop = GLib.MainLoop()
bus.signal_subscribe(None, IFACE, None, '/io/github/kep/Shell', None, 0, lambda c, s, p, i, n, a: signals.append((n, a.unpack())))
threading.Thread(target=loop.run, daemon=True).start()
def own(name='io.github.kep.Kep'):
    assert bus.call_sync('org.freedesktop.DBus', '/', 'org.freedesktop.DBus', 'RequestName', GLib.Variant('(su)', (name, 0)), None, 0, -1, None).unpack()[0] in (1, 4)
own(); time.sleep(.3)
client = Client()

def clear(): time.sleep(.3); signals.clear()
def changed(fmt): return wait(lambda: next((a for n, a in reversed(signals) if n == 'ClipboardChanged' and fmt in a[1]), None), f'{fmt} announced')
def read(serial, fmt, conn=bus):
    r, w = os.pipe(); fds = Gio.UnixFDList.new(); i = fds.append(w); os.close(w); got = []
    t = threading.Thread(target=lambda: [got.append(c) for c in iter(lambda: os.read(r, 1 << 20), b'')]); t.start()
    try: conn.call_with_unix_fd_list_sync(*SHELL, IFACE, 'Read', GLib.Variant('(tsh)', (serial, fmt, i)), None, 0, 60000, fds, None)
    finally: del fds; gc.collect(); t.join(2); assert not t.is_alive(), 'the pipe was left open'; os.close(r)
    return b''.join(got)
def error(f):
    try: f()
    except GLib.Error as e: return Gio.dbus_error_get_remote_error(e)
    raise AssertionError('no error')

def test_announces_formats_and_reads_one():
    clear(); client.copy('Xin chào', formats={'text/html': '<b>Xin chào</b>'})
    serial, formats, _app, _by_shell = changed('text/html')
    assert read(serial, 'text/html') == b'<b>Xin ch\xc3\xa0o</b>'
def test_old_serial_and_unknown_format_are_refused():
    clear(); client.copy('one'); a = changed('text/plain;charset=utf-8'); clear(); client.copy('two')
    b = changed('text/plain;charset=utf-8')
    assert error(lambda: read(a[0], a[1][0])).endswith('.Stale')
    assert error(lambda: read(b[0], 'image/png')).endswith('.NoFormat')
def test_other_programs_are_refused():
    other = Gio.DBusConnection.new_for_address_sync(os.environ['DBUS_SESSION_BUS_ADDRESS'], 9, None, None)
    clear(); client.copy('private'); s = changed('text/plain;charset=utf-8')
    assert error(lambda: read(s[0], s[1][0], other)) == 'org.freedesktop.DBus.Error.AccessDenied'
    assert error(lambda: other.call_sync(*SHELL, IFACE, 'WindowReady', None, None, 0, -1, None)) == 'org.freedesktop.DBus.Error.AccessDenied'
def test_signals_are_not_broadcast():
    other = Gio.DBusConnection.new_for_address_sync(os.environ['DBUS_SESSION_BUS_ADDRESS'], 9, None, None); heard = []
    other.signal_subscribe(None, IFACE, None, None, None, 0, lambda *a: heard.append(a))
    clear(); client.copy('quiet'); changed('text/plain;charset=utf-8'); time.sleep(.3)
    assert not heard
def test_large_content_does_not_block_the_desktop():
    path = os.environ['OUT'] + '/big'; data = os.urandom(40_000_000); open(path, 'wb').write(data)
    clear(); client.copy(formats={'image/png': '@' + path}); s = changed('image/png'); got = []
    t = threading.Thread(target=lambda: got.append(read(s[0], 'image/png'))); t.start(); worst = 0; n = 0
    while t.is_alive():
        a = time.time(); focus(); worst = max(worst, time.time() - a); n += 1; time.sleep(.003)
    assert got[0] == data and n > 5 and worst < .1, (len(got[0]), n, worst)
def test_shortcut_asks_for_the_popup():
    clear(); press(SUPER, ord('v')); wait(lambda: any(n == 'ShowRequested' for n, _ in signals), 'ShowRequested')
def test_popup_is_inside_the_screen_on_its_first_frame():
    # This process owns Kep's name, so its child window must come from this process too: use GTK here.
    code = 'import gi,sys;gi.require_version("Gtk","4.0");from gi.repository import Gtk,Gio,GLib\nb=Gio.bus_get_sync(2)\n' \
           'b.call_sync("org.freedesktop.DBus","/","org.freedesktop.DBus","RequestName",GLib.Variant("(su)",("io.github.kep.Kep",0)),None,0,-1,None);GLib.usleep(200000)\n' \
           'def a(p):\n b.call_sync("io.github.kep.Shell","/io/github/kep/Shell","io.github.kep.Shell1","WindowReady",None,None,0,-1,None);w=Gtk.Window(application=p,title="popup",default_width=940,default_height=600,decorated=False);w.present()\n' \
           'p=Gtk.Application(flags=32);p.connect("activate",a);p.run([])'
    bus.call_sync('org.freedesktop.DBus', '/', 'org.freedesktop.DBus', 'ReleaseName', GLib.Variant('(s)', ('io.github.kep.Kep',)), None, 0, -1, None)
    try:
        for x, y in ((0, 0), (1919, 0), (0, 1079), (1919, 1079), (500, 300)):
            test('Pointer', '(ii)', x, y); time.sleep(.1); first_frames()
            p = subprocess.Popen(['python3', '-c', code])
            try: f = wait(lambda: next((f for f in first_frames() if f['title'] == 'popup'), None), 'popup')
            finally: p.kill(); p.wait(); time.sleep(.2)
            assert f['x'] >= 0 and f['y'] >= 32 and f['x'] + f['w'] <= 1920 and f['y'] + f['h'] <= 1080, ((x, y), f)
            if (x, y) == (500, 300): assert abs(f['x'] - 500) < 40 and abs(f['y'] - 300) < 40, f
    finally: own(); time.sleep(.3)
def test_restarting_the_extension_leaves_one_listener():
    for on in ('false', 'true', 'false', 'true'):
        subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disable-user-extensions', 'false' if on == 'true' else 'true'], check=True); time.sleep(.5)
    client.do(focus=1); clear(); client.copy('once'); changed('text/plain;charset=utf-8'); time.sleep(.3)
    serials = [a[0] for n, a in signals if n == 'ClipboardChanged']
    assert len(serials) == len(set(serials)) and serials, serials
run(globals())
