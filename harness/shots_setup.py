"""Pictures of the first start and the settings, for looking at."""
import os, subprocess, time
from lib import *
from test_setup import before, ready, on, says, do, gs, Kep
def shot(n): time.sleep(.5); test('Shot', '(s)', f"{os.environ['OUT']}/{n}.png"); time.sleep(.6)
def test_shots():
    vi = {'LANGUAGE': 'vi', 'LANG': 'vi_VN.UTF-8'}
    before(); gs('set', 'org.gnome.shell', 'enabled-extensions', "['kep@kep.github.io']"); time.sleep(.6); kep = Kep(args=(), env=vi); says(kep, 'CopyQ'); shot('first'); do(kep, 'turn-on'); says(kep, 'Kep đã bật'); shot('done'); kep.stop()
    for look in ('default', 'prefer-dark'):
        gs('set', 'org.gnome.desktop.interface', 'color-scheme', look); k = ready(); k.stop(); k = Kep(args=('--service',), env=vi); on(k); says(k, 'Phím tắt'); shot('settings-' + look); do(k, 'clear'); shot('clear-' + look); k.stop()
run({'test_shots': test_shots})
