"""Starts Kep and reads its state through its test interface."""
import os, subprocess, time
from lib import *
KEP = os.environ.get('KEP_BIN', f'{ROOT}/target/release/kep')
DATA = os.environ['XDG_DATA_HOME'] + '/kep'

class Kep:
    def __init__(self, *prefix, args=('--service',), env=None):
        self.p = subprocess.Popen([*prefix, KEP, *args], env=dict(os.environ, **(env or {})))
        wait(lambda: self._up(), 'Kep answers', 10); time.sleep(.2)
    def _up(self):
        assert self.p.poll() is None, f'Kep exited with {self.p.returncode}'
        try: return self.health()
        except GLib.Error: return None
    def ask(self, method, sig=None, *a): return call('io.github.kep.Kep', '/io/github/kep/Test', 'io.github.kep.AppTest1', method, GLib.Variant(sig, a) if sig else None)
    def health(self): return self.ask('Health')
    def items(self): return [dict(zip(('id', 'kind', 'preview', 'size', 'pinned', 'width'), i)) for i in self.ask('Items')]
    def previews(self): return [i['preview'] for i in self.items()]
    def has(self, text): return wait(lambda: text in self.previews(), f'{text!r} recorded')
    def cpu(self):
        f = open(f'/proc/{self.p.pid}/stat').read().split(); return (int(f[13]) + int(f[14])) / os.sysconf('SC_CLK_TCK')
    def stop(self): self.p.kill(); self.p.wait(); time.sleep(.2)

def on_disk(needle):
    found = []
    for d, _, names in os.walk(DATA):
        for n in names:
            if needle.encode() in open(f'{d}/{n}', 'rb').read(): found.append(n)
    return found
