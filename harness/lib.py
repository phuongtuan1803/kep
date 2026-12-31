"""Shared by the end-to-end tests. Each test file runs itself inside an isolated session."""
import base64, json, os, subprocess, sys, time, traceback
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(HERE)
SUPER, SHIFT, CTRL, ENTER, ESC, TAB, SPACE = 65515, 65505, 65507, 65293, 65307, 65289, 32
LEFT, UP, RIGHT, DOWN, DELETE, BACKSPACE = 65361, 65362, 65363, 65364, 65535, 65288

def inside():
    """Restarts the calling script inside the session. Returns only there."""
    if os.environ.get('KEP_INSIDE'): return
    tag = os.path.splitext(os.path.basename(sys.argv[0]))[0] + os.environ.get('TAG_SUFFIX', '')
    cmd = ['systemd-run', '--user', '--scope', '-q', '-p', 'MemoryMax=4G']
    env = dict(os.environ, TAG=tag)
    if os.environ.get('KEP_CPU'):
        env.update(LIBGL_ALWAYS_SOFTWARE='1', __EGL_VENDOR_LIBRARY_FILENAMES='/usr/share/glvnd/egl_vendor.d/50_mesa.json')
        cmd += ['bwrap', '--dev-bind', '/', '/', '--tmpfs', '/dev/dri', '--die-with-parent']
    sys.exit(subprocess.run(cmd + [f'{HERE}/session.sh', sys.executable, '-u', *map(os.path.abspath, sys.argv[:1]), *sys.argv[1:]], env=env).returncode)

inside()
import gi
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
SHELL = ('io.github.kep.Shell', '/io/github/kep/Shell')

def call(dest, path, iface, method, args=None, timeout=20000):
    r = bus.call_sync(dest, path, iface, method, args, None, 0, timeout, None).unpack()
    return r[0] if len(r) == 1 else r
def test(method, sig=None, *args): return call(*SHELL, 'io.github.kep.Test1', method, GLib.Variant(sig, args) if sig else None)
def press(*keys, hold=0):
    for k in keys: test('Key', '(ub)', k, True)
    if hold: time.sleep(hold)
    for k in reversed(keys): test('Key', '(ub)', k, False)
def focus(): return test('Focus')
def windows(): return json.loads(test('Windows'))
def first_frames(): return json.loads(test('FirstFrames'))
def wait(cond, what, limit=5):
    end = time.time() + limit
    while time.time() < end:
        v = cond()
        if v: return v
        time.sleep(.02)
    raise AssertionError(f'timed out: {what}')

class Client:
    def __init__(self, title='target', app_id=None):
        self.title = title
        self.p = subprocess.Popen([sys.executable, f'{HERE}/client.py', title] + ([app_id] if app_id else []), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
        assert self.p.stdout.readline().strip() == 'ready'
        wait(lambda: focus() == title, f'{title} focused')
    def do(self, **cmd):
        self.p.stdin.write(json.dumps(cmd) + '\n'); self.p.stdin.flush()
        return json.loads(self.p.stdout.readline())
    def copy(self, text=None, **formats):
        f = {'text/plain;charset=utf-8': text} if text is not None else {}
        f.update(formats.pop('formats', {}))
        enc = {m: v if isinstance(v, str) and v.startswith('@') else base64.b64encode(v.encode() if isinstance(v, str) else v).decode() for m, v in f.items()}
        assert self.do(copy=enc)['ok']
    def state(self): return self.do(state=1)
    def kill(self): self.p.kill(); self.p.wait()

def run(scope):
    """Runs every test_ function, or only those named on the command line."""
    tests = [(n, f) for n, f in scope.items() if n.startswith('test_') and callable(f) and (len(sys.argv) < 2 or n in sys.argv[1:])]
    bad = 0
    for name, f in tests:
        t = time.time()
        try: f(); print(f'ok   {name} ({time.time() - t:.1f}s)')
        except Exception as e:
            bad += 1; print(f'FAIL {name}: {e}'); traceback.print_exc(limit=-3, file=sys.stdout)
            for f in getattr(sys.modules.get('app'), 'CLEANUP', []): f()
    print(f'{len(tests) - bad} passed, {bad} failed')
    sys.stdout.flush(); os._exit(1 if bad or not tests else 0)
