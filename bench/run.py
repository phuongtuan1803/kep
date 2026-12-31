"""Kep and CopyQ in the same kind of isolated session, each with its own temporary configuration."""
import os, statistics as st, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE + '/../harness')
from lib import *
import sqlite3
from app import Kep, DATA
N, OPENS = 5000, 40
LINES = [f'Item {n}: cargo build --release, team meeting at 9 on Monday' for n in range(N)]

def tree(pid):
    kids = subprocess.run(['pgrep', '-P', str(pid)], capture_output=True, text=True).stdout.split()
    return [pid] + [p for k in kids for p in tree(int(k))]
def memory(pids): return sum(int(l.split()[1]) for p in pids for l in open(f'/proc/{p}/smaps_rollup') if l.startswith(('Private_Clean', 'Private_Dirty'))) / 1024
def cpu(pids): return sum(sum(map(int, open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()[11:13])) for p in pids) / os.sysconf('SC_CLK_TCK')
def report(name, pids, trigger, close):
    time.sleep(4); a = cpu(pids()); time.sleep(10); idle = (cpu(pids()) - a) * 10; first_frames(); ms = []
    for _ in range(OPENS + 1):
        trigger(); ms.append(wait(lambda: [f for f in first_frames() if f['title'] != 'target'], 'window painted', 10)[0]['painted']); time.sleep(.15); close(); time.sleep(.25)
    first, rest = ms[0], sorted(ms[1:])
    print(f'ok   {name:6} first {first:.0f} ms, median {st.median(rest):.0f}, p95 {rest[int(len(rest) * .95) - 1]:.0f}, max {rest[-1]:.0f}; idle CPU {idle:.2f}% of a core; private memory {memory(pids()):.0f} MB')

def test_kep():
    kep = Kep(); client = Client(); client.copy('x'); kep.has('x'); kep.stop()
    db = sqlite3.connect(DATA + '/history.db')
    db.executemany('INSERT INTO items(hash,kind,preview,size,used_at,seq) VALUES(?,?,?,?,?,?)', [(os.urandom(32), 0, t, len(t), 1_700_000_000 + n, n + 10) for n, t in enumerate(LINES)]); db.commit(); db.close()
    kep = Kep(); wait(lambda: len(kep.items()) >= N, 'loaded')
    def close(): press(ESC); kep.until('closed', visible='false')
    report('Kep', lambda: tree(kep.p.pid), lambda: press(SUPER, ord('v')), close)
def test_copyq():
    # Its own session name and settings folder: it can never reach the copy of the person running this.
    env = dict(os.environ, COPYQ_SETTINGS_PATH=os.environ['OUT'] + '/copyq', COPYQ_ITEM_DATA_PATH=os.environ['OUT'] + '/copyq-items', QT_QPA_PLATFORM='wayland')
    q = lambda *a, **k: subprocess.run(['copyq', '-s', 'kepbench', *a], env=env, capture_output=True, text=True, timeout=60, **k).stdout.strip()
    client = Client(); server = subprocess.Popen(['copyq', '-s', 'kepbench'], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); wait(lambda: q('size').isdigit(), 'CopyQ answers', 15)
    q('config', 'maxitems', str(N)); q('eval', '-', input='var a=[]; for (var i=0;i<%d;++i) a.push("Item "+i+": cargo build --release, team meeting at 9 on Monday"); add.apply(this, a)' % N); print('ok   CopyQ items', q('size'))
    # What a custom shortcut in GNOME does: start this command.
    report('CopyQ', lambda: tree(server.pid), lambda: (test('Mark'), subprocess.Popen(['copyq', '-s', 'kepbench', 'show'], env=env)), lambda: q('hide'))
run(globals())
