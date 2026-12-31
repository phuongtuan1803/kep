"""Starts Kep and reads its state through its test interface."""
import os, subprocess, time
from lib import *
KEP = os.environ.get('KEP_BIN', f'{ROOT}/target/release/kep')
DATA = os.environ['XDG_DATA_HOME'] + '/kep'

class Kep:
    def __init__(self, *prefix, args=('--service',), env=None):
        self.p = subprocess.Popen([*prefix, KEP, *args], env=dict(os.environ, **(env or {})))
        wait(lambda: self._up(), 'Kep answers', 10); time.sleep(.2)
        owner = call('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus', 'GetConnectionUnixProcessID', GLib.Variant('(s)', ('io.github.kep.Kep',)))
        assert os.path.samefile(f'/proc/{owner}/exe', KEP), 'another Kep answers'
    def _up(self):
        assert self.p.poll() is None, f'Kep exited with {self.p.returncode}'
        try: return self.health()
        except GLib.Error: return None
    def ask(self, method, sig=None, *a): return call('io.github.kep.Kep', '/io/github/kep/Test', 'io.github.kep.AppTest1', method, GLib.Variant(sig, a) if sig else None)
    def health(self): return self.ask('Health')
    def items(self): return [dict(zip(('id', 'kind', 'preview', 'size', 'pinned', 'width'), i)) for i in self.ask('Items')]
    def previews(self): return [i['preview'] for i in self.items()]
    def has(self, text): return wait(lambda: text in self.previews(), f'{text!r} recorded')
    def state(self): return dict(self.ask('State'))
    def until(self, what, limit=5, **want):
        def ok():
            s = self.state(); return s if all((v(s[k]) if callable(v) else s[k] == v) for k, v in want.items()) else None
        try: return wait(ok, what, limit)
        except AssertionError as e: raise AssertionError(f'{e}; state {self.state()}')
    def open(self):
        press(SUPER, ord('v')); return self.until('popup open', visible='true', active='true')
    def cpu(self):
        f = open(f'/proc/{self.p.pid}/stat').read().split(); return (int(f[13]) + int(f[14])) / os.sysconf('SC_CLK_TCK')
    def stop(self): self.p.kill(); self.p.wait(); time.sleep(.2)

def on_disk(needle):
    found = []
    for d, _, names in os.walk(DATA):
        for n in names:
            if needle.encode() in open(f'{d}/{n}', 'rb').read(): found.append(n)
    return found

def png(w, h, seed=0):
    import struct, zlib
    chunk = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(b''.join(b'\0' + bytes([seed * 40 % 256, 80, 90]) * w for _ in range(h)))) + chunk(b'IEND', b'')

def typed(text):
    for c in text: press(ord(c))
