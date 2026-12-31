"""Shortcut to painted with 10,000 items, in one session: latency.py [opens]"""
import os, sqlite3, statistics, sys, time
from lib import *
from app import Kep, DATA, png
kep = Kep(); client = Client(); client.copy(formats={'image/png': png(1600, 900)}); wait(lambda: kep.items(), 'one'); kep.stop()
db = sqlite3.connect(DATA + '/history.db')
db.executemany('INSERT INTO items(hash,kind,preview,size,used_at,seq) VALUES(?,?,?,?,?,?)', [(os.urandom(32), 0, f'Mục mẫu số {n}: cargo build --release, họp nhóm lúc 9 giờ sáng', 60, 1_700_000_000 + n, n + 10) for n in range(10_000)])
db.executemany("INSERT INTO formats VALUES(?,0,'text/plain;charset=utf-8',?,NULL)", [(r[0], b'x') for r in db.execute('SELECT id FROM items WHERE kind=0')]); db.commit(); db.close()
kep = Kep(); wait(lambda: len(kep.items()) > 10_000, 'seeded', 10); time.sleep(1); first_frames(); ms = []
for n in range(int(os.environ.get('OPENS', 50)) + 1):
    press(SUPER, ord('v')); f = wait(lambda: next((f for f in first_frames() if f['title'] == 'Kep'), None), 'frame'); ms.append(f['painted']); os.environ.get('MEM') and n % 10 == 0 and print('ok     n', n, kep.state()['rows'], 'rows', next(l for l in open(f'/proc/{kep.p.pid}/status') if l.startswith('RssAnon')).split()[1], 'kB'); time.sleep(.15); press(ESC); kep.until('closed', visible='false'); time.sleep(.12)
warm = sorted(ms[1:]); anon = next(l for l in open(f'/proc/{kep.p.pid}/status') if l.startswith('RssAnon')).split()[1]
print(f'ok   first {ms[0]:.0f} ms, median {statistics.median(warm):.1f}, p95 {warm[int(len(warm) * .95) - 1]:.1f}, max {warm[-1]:.1f}, under 50 ms {sum(m < 50 for m in warm)}/{len(warm)}, RssAnon {int(anon) // 1024} MB')
os._exit(0)
