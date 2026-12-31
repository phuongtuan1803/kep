"""Screenshots of every look with realistic content: shots.py <output directory>"""
import glob, os, sqlite3, subprocess, time
from lib import *
from app import Kep, DATA
OUT = os.environ['OUT']; BG = '/usr/share/backgrounds/'
def pic(name, w=1920): 
    p = f'{OUT}/{os.path.basename(name)}'; subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', name, '-vf', f'scale={w}:-2', p + '.png'], check=True); return '@' + p + '.png'
def wall(name): subprocess.run(['gsettings', 'set', 'org.gnome.desktop.background', 'picture-uri', 'file://' + name], check=True); subprocess.run(['gsettings', 'set', 'org.gnome.desktop.background', 'picture-uri-dark', 'file://' + name], check=True)
os.makedirs(OUT + '/home/Tài liệu', exist_ok=True); pdf = OUT + '/home/Tài liệu/bao-gia-thang-1.pdf'; open(pdf, 'wb').write(b'x' * 248_000)
env = {'LANGUAGE': 'vi', 'LANG': 'vi_VN.UTF-8'}
kep = Kep(env=env); client = Client(); n = 0
T = {'mime': 'text/plain;charset=utf-8'}
bgs = sorted(glob.glob(BG + '*.jpg')) + sorted(glob.glob(BG + '*.png'))
want = ['mendhak-Red_Acer.jpg', 'jdituicha-raccoon1-light.jpg', 'manuej-Vor.jpg', 'mendhak-Bluebells_Suspended_In_Time.jpg']
pics = [pic(BG + w) for w in want if os.path.exists(BG + w)] or [pic(b) for b in bgs[:4]]
shot = '@' + os.path.join(ROOT, 'docs/superpowers/specs/mockups/f1-light-grid.png')
steps = [('0,8 × 1.250.000 = 1.000.000', 90000), ('Mã đơn hàng: DH-20418', 18200), ('git switch -c fix/paste-focus', 11000), (dict(files=1), 10900), (dict(pic=pics[2]), 7300), ('Họp nhóm lúc 9 giờ sáng thứ Hai, phòng tầng 4', 7250),
    (dict(pic=pics[1]), 3700), ('SELECT id, kind, created_at FROM clips ORDER BY created_at DESC LIMIT 50;', 3650), ('#0F6E56', 2460), ('Số 18, ngõ 45 Võng Thị, Tây Hồ, Hà Nội', 1560), (dict(pic=pics[0]), 1080),
    ('https://docs.gtk.org/gtk4/class.ListView.html', 720), ('cargo build --release', 240), (dict(pic=shot), 180), ('tuan.demo@example.com', 400), ('Chào anh Minh, em gửi lại báo giá bản cập nhật. Anh xem giúp em mục 3 trước chiều nay nhé.', 5)]
for what, _ in steps:
    n += 1
    if isinstance(what, str): client.copy(what)
    elif 'pic' in what: client.copy(formats={'image/png': what['pic']})
    else: client.copy(formats={'text/uri-list': 'file://' + pdf + '\r\n'})
    wait(lambda: len(kep.items()) == n, f'step {n}', 10)
ids = [i['id'] for i in reversed(kep.items())]; kep.stop()
db = sqlite3.connect(DATA + '/history.db')
for i, (what, ago) in zip(ids, steps): db.execute('UPDATE items SET used_at=?, pinned=?, source=? WHERE id=?', (int(time.time()) - ago, what == 'tuan.demo@example.com', {pics[0]: 'org.gnome.Loupe.desktop', pics[2]: 'firefox_firefox.desktop', shot: 'org.gnome.Screenshot.desktop'}.get(what.get('pic') if isinstance(what, dict) else None), i))
db.commit(); db.close(); kep = Kep(env=env)
def shoot(name): time.sleep(.5); test('Shot', '(s)', f'{OUT}/{name}.png'); wait(lambda: os.path.exists(f'{OUT}/{name}.png') and os.path.getsize(f'{OUT}/{name}.png') > 1000, name); time.sleep(.5); print('ok  ', name)
def close(): press(ESC); kep.until('closed', visible='false'); time.sleep(.2)
def scale(s):
    D = ('org.gnome.Mutter.DisplayConfig', '/org/gnome/Mutter/DisplayConfig', 'org.gnome.Mutter.DisplayConfig')
    serial, monitors, logical, props = call(*D, 'GetCurrentState'); m = monitors[0]; mode = next(x for x in m[1] if x[6].get('is-current', True)); best = min(mode[5], key=lambda v: abs(v - s))
    call(*D, 'ApplyMonitorsConfig', GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})', (serial, 1, [(0, 0, best, 0, True, [(m[0][0], mode[0], {})])], {}))); time.sleep(1); return best
wall(BG + want[3] if os.path.exists(BG + want[3]) else bgs[0]); time.sleep(1)
def series(tag):
    for look, dark, large in (('light-grid', False, False), ('dark-large', True, True), ('light-large', False, True), ('dark-grid', True, False)):
        test('Pointer', '(ii)', 300, 150) if tag == '100' else test('Pointer', '(ii)', 150, 60)
        kep.ask('Look', '(bb)', dark, large); kep.open()
        if large: press(RIGHT); press(RIGHT)
        shoot(f'{look}-{tag}'); close()
series('100')
kep.ask('Look', '(bb)', False, False); kep.open(); [press(ord(c)) for c in 'hop nhom']; shoot('search-100'); press(ESC); close()
print('ok   scale', scale(1.5)); series('150')
os._exit(0)
