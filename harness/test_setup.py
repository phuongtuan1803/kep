import os, shutil, subprocess, time
from lib import *
from app import Kep, KEP, png, DATA

EXT = os.environ['XDG_DATA_HOME'] + '/gnome-shell/extensions/kep@kep.github.io/schemas'
MEDIA = 'org.gnome.settings-daemon.plugins.media-keys'; PATH = '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/copyq/'
def gs(*a): return subprocess.run(['gsettings', *a], capture_output=True, text=True, check=True).stdout.strip()
def cfg(cmd, *a): return gs('--schemadir', EXT, cmd, 'org.gnome.shell.extensions.kep', *a)
def tray(): return gs('get', 'org.gnome.shell.keybindings', 'toggle-message-tray')
def copyq(): return gs('get', f'{MEDIA}.custom-keybinding:{PATH}', 'binding')
def before():
    """A new user: Kep off, and Super+V used twice."""
    shutil.rmtree(DATA, ignore_errors=True)
    gs('set', 'org.gnome.shell', 'enabled-extensions', "['other@example.com']"); time.sleep(.3)
    gs('reset', 'org.gnome.shell.keybindings', 'toggle-message-tray'); cfg('reset', 'turned-on'); cfg('reset', 'taken-shortcuts'); cfg('reset', 'open-history')
    gs('set', MEDIA, 'custom-keybindings', f"['{PATH}']")
    for k, v in (('name', 'CopyQ'), ('command', 'true'), ('binding', '<Super>v')): gs('set', f'{MEDIA}.custom-keybinding:{PATH}', k, v)
import app
app.CLEANUP = [lambda: subprocess.run(['pkill', '-9', '-g', '0', '-f', '^' + KEP]), lambda: time.sleep(.3)]
def says(kep, text):
    try: return wait(lambda: any(text in t for t in kep.ask('Texts')), f'{text!r} in window')
    except AssertionError as e: raise AssertionError(f"{e}: {kep.ask('Texts')} focus {focus()!r}")
def do(kep, name): wait(lambda: kep.ask('Press', '(s)', name), f'press {name}')
def on(kep, args=('--settings',)):
    subprocess.run([KEP, *args], check=True)
def ready():
    """Kep on, with an empty history."""
    shutil.rmtree(DATA, ignore_errors=True)
    gs('set', 'org.gnome.shell', 'enabled-extensions', "['kep@kep.github.io']"); cfg('set', 'turned-on', 'true'); cfg('reset', 'open-history')
    gs('set', 'org.gnome.shell.keybindings', 'toggle-message-tray', "['<Super>m']")
    k = Kep(); wait(lambda: k.health() == 'Ok', 'ok'); return k

def test_first_start_turn_on_and_turn_off():
    before(); first = tray(); assert '<Super>v' in first, first
    kep = Kep(args=()); says(kep, 'CopyQ'); shown = kep.ask('Texts')
    assert any('Super+M' in t and 'keeps' in t for t in shown), shown; assert any('log in' in t for t in shown), shown
    assert tray() == first and copyq() == "'<Super>v'" and 'kep@' not in gs('get', 'org.gnome.shell', 'enabled-extensions')
    do(kep, 'turn-on'); says(kep, 'Kep is on')
    assert tray() == "['<Super>m']" and copyq() == "''", (tray(), copyq()); en = gs('get', 'org.gnome.shell', 'enabled-extensions'); assert 'kep@' in en and 'other@' in en, en
    auto = os.environ['XDG_CONFIG_HOME'] + '/autostart/io.github.kep.Kep.desktop'; assert 'kep --service' in open(auto).read()
    do(kep, 'close'); client = Client(); client.copy('bật rồi'); kep.has('bật rồi'); kep.open(); press(ESC)
    on(kep); says(kep, 'Colour'); do(kep, 'power'); wait(lambda: kep.health() == 'ExtensionOff', 'off'); says(kep, 'Kep is off')
    assert tray() == first and copyq() == "'<Super>v'" and cfg('get', 'turned-on') == 'false', (tray(), copyq())
    assert gs('get', 'org.gnome.shell', 'enabled-extensions') == "['other@example.com']" and not os.path.exists(auto); client.kill(); kep.stop()
def test_a_shortcut_the_user_changed_meanwhile_is_left_alone():
    before(); kep = Kep(args=()); do(kep, 'turn-on'); says(kep, 'Kep is on')
    gs('set', 'org.gnome.shell.keybindings', 'toggle-message-tray', "['<Super>n']"); time.sleep(.3); do(kep, 'close'); on(kep); do(kep, 'power'); wait(lambda: copyq() == "'<Super>v'", 'given back'); assert tray() == "['<Super>n']", tray(); kep.stop()
def test_not_now_changes_nothing_and_ends():
    before(); first = tray(); kep = Kep(args=()); do(kep, 'later'); wait(lambda: kep.p.poll() is not None, 'ended'); assert tray() == first and copyq() == "'<Super>v'"
def test_a_screen_lock_is_not_turning_off():
    kep = ready(); client = Client(); client.copy('trước khi khoá'); kep.has('trước khi khoá'); test('Lock'); wait(lambda: kep.health() == 'ExtensionOff', 'locked')
    def back():
        try: return kep.health() == 'Ok' and focus() == 'target'
        except GLib.Error: return False
    wait(back, 'back'); assert cfg('get', 'turned-on') == 'true' and tray() == "['<Super>m']"; client.copy('sau khi khoá'); kep.has('sau khi khoá'); client.kill(); kep.stop()
def test_the_extension_starts_the_app_and_starts_it_again():
    gs('set', 'org.gnome.shell', 'enabled-extensions', '[]'); time.sleep(.3)
    d = os.environ['XDG_DATA_HOME'] + '/dbus-1/services'; os.makedirs(d, exist_ok=True); open(d + '/io.github.kep.Kep.service', 'w').write(f'[D-BUS Service]\nName=io.github.kep.Kep\nExec={KEP} --service\n')
    subprocess.run(['dbus-update-activation-environment', 'WAYLAND_DISPLAY', 'GDK_BACKEND', 'KEP_TEST'], check=True); subprocess.run(['gdbus', 'call', '--session', '-d', 'org.freedesktop.DBus', '-o', '/org/freedesktop/DBus', '-m', 'org.freedesktop.DBus.ReloadConfig'], check=True, capture_output=True)
    pid = lambda: subprocess.run(['gdbus', 'call', '--session', '-d', 'org.freedesktop.DBus', '-o', '/org/freedesktop/DBus', '-m', 'org.freedesktop.DBus.GetConnectionUnixProcessID', 'io.github.kep.Kep'], capture_output=True, text=True).stdout.strip('(),\n').replace('uint32 ', '')
    assert not pid(); gs('set', 'org.gnome.shell', 'enabled-extensions', "['kep@kep.github.io']"); one = wait(pid, 'started'); os.kill(int(one), 9); two = wait(lambda: pid() not in ('', one) and pid(), 'started again')
    open(d + '/io.github.kep.Kep.service', 'w').write('[D-BUS Service]\nName=io.github.kep.Kep\nExec=/bin/false\n'); gs('set', 'org.gnome.shell', 'enabled-extensions', '[]'); time.sleep(.3); os.kill(int(two), 9); time.sleep(.3)
def test_settings_pause_limits_and_clear():
    kep = ready(); client = Client()
    for n in range(4): client.copy(f'mục {n}'); kep.has(f'mục {n}')
    kep.ask('Pin', '(xb)', next(i['id'] for i in kep.items() if i['preview'] == 'mục 0'), True); wait(lambda: kep.items()[0]['pinned'], 'pinned')
    on(kep); do(kep, 'pause'); says(kep, 'Paused'); assert kep.health() == 'Paused'; do(kep, 'pause'); wait(lambda: kep.health() == 'Ok', 'resumed')
    do(kep, 'max-items'); time.sleep(.5); assert cfg('get', 'max-items') == 'uint32 5000'; wait(lambda: cfg('get', 'max-items') == 'uint32 4900', 'saved')
    do(kep, 'clear'); says(kep, 'Delete 3 items?'); assert len(kep.items()) == 4; do(kep, 'clear-no'); time.sleep(.2); assert len(kep.items()) == 4
    do(kep, 'clear'); do(kep, 'clear-yes'); wait(lambda: kep.previews() == ['mục 0'], 'pinned stays'); do(kep, 'clear'); do(kep, 'clear-pinned'); says(kep, 'Delete 1 item?'); do(kep, 'clear-yes'); wait(lambda: not kep.items(), 'all gone')
    time.sleep(.5); assert not kep.items(); client.kill(); kep.stop()
def test_the_look_changes_at_once_and_follows_the_system_without_moving_items():
    kep = ready(); client = Client(); client.copy('a'); kep.has('a'); client.copy(formats={'image/png': png(300, 200)}); wait(lambda: any(i['kind'] == 'Image' for i in kep.items()), 'image'); s = kep.open(); w = s['widths']
    assert s['dark'] == 'false'; gs('set', 'org.gnome.desktop.interface', 'color-scheme', 'prefer-dark'); s = kep.until('dark', dark='true'); assert s['widths'] == w
    press(ESC); on(kep); do(kep, 'color-light'); kep.until('light', dark='false'); do(kep, 'image-column-large'); time.sleep(.2); assert cfg('get', 'image-column') == "'large'"
    gs('set', 'org.gnome.desktop.interface', 'color-scheme', 'default'); cfg('reset', 'color'); cfg('reset', 'image-column'); client.kill(); kep.stop()
def test_changing_the_shortcut():
    kep = ready(); client = Client(); client.copy('phím'); kep.has('phím'); on(kep); wait(lambda: focus() == 'Kep settings', 'settings focused')
    def keys(*k): do(kep, 'shortcut'); says(kep, 'Press the keys'); press(*k)
    keys(ord('b')); says(kep, 'Use a combination'); keys(CTRL, ord('v')); says(kep, 'stay free'); keys(65513, CTRL, ord('k')); wait(lambda: 'k' in cfg('get', 'open-history'), 'saved')
    assert cfg('get', 'open-history') == "['<Control><Alt>k']", cfg('get', 'open-history')
    gs('set', 'org.gnome.desktop.wm.keybindings', 'minimize', "['<Control><Alt>j']"); time.sleep(.3); keys(65513, CTRL, ord('j')); says(kep, 'loses this shortcut'); press(ESC); wait(lambda: focus() == 'target', 'closed')
    press(65513, CTRL, ord('k')); kep.until('opens with the new keys', visible='true', active='true'); press(ESC); kep.until('closed', visible='false'); press(SUPER, ord('v')); time.sleep(.3); assert kep.state()['visible'] == 'false'
    gs('reset', 'org.gnome.desktop.wm.keybindings', 'minimize'); client.kill(); kep.stop()
def test_problems_come_with_a_remedy():
    kep = ready(); client = Client(); client.copy('x'); kep.has('x'); kep.ask('Pause', '(b)', True); assert 'Paused' in kep.open()['notice']; press(ESC); kep.until('closed', visible='false'); kep.ask('Pause', '(b)', False)
    gs('set', 'org.gnome.shell', 'enabled-extensions', '[]'); wait(lambda: kep.health() == 'ExtensionOff', 'off'); on(kep, ()); s = kep.until('open', visible='true'); assert 'Turn it on' in s['notice'], s; client.kill(); kep.stop()
def test_vietnamese():
    before(); kep = Kep(args=(), env={'LANGUAGE': 'vi', 'LANG': 'vi_VN.UTF-8'}); says(kep, 'Khi bật, Kep sẽ thay đổi'); assert not [t for t in kep.ask('Texts') if 'loses' in t or 'opens' in t]; kep.stop()
if __name__ == "__main__": run(globals())
