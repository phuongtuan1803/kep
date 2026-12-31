import os, struct, subprocess, time, zlib
from lib import *
from app import Kep, on_disk, DATA

SECRET = {'x-kde-passwordManagerHint': 'secret'}
kep = Kep(); client = Client()
def png(w, h, seed=0):
    chunk = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(b''.join(b'\0' + bytes([seed % 256, 80, 90]) * w for _ in range(h)))) + chunk(b'IEND', b'')
def kinds(): return [i['kind'] for i in kep.items()]
def settle(): time.sleep(.5)

def test_text_html_image_and_files_are_recorded():
    client.copy('Xin chào'); kep.has('Xin chào')
    client.copy('đậm', formats={'text/html': '<b>đậm</b>'}); kep.has('đậm'); assert kinds()[0] == 'RichText'
    client.copy(formats={'image/png': png(640, 480)}); wait(lambda: kinds()[0] == 'Image', 'image'); assert kep.items()[0]['width'] == 640
    client.copy(formats={'text/uri-list': 'file:///tmp/a%20b.pdf\r\n'}); kep.has('/tmp/a b.pdf'); assert kinds()[0] == 'Files'
def test_a_password_stays_out_when_something_else_is_copied():
    for n in range(3):
        client.copy(f'MATKHAU-{n}', formats=SECRET); time.sleep(.3); client.copy(f'sau {n}'); kep.has(f'sau {n}'); settle()
        assert not on_disk(f'MATKHAU-{n}'), kep.previews()
def test_a_password_stays_out_when_its_program_closes():
    for n in range(3):
        c = Client('keeper'); c.copy(f'DONGAPP-{n}', formats=SECRET); time.sleep(.3); c.kill(); time.sleep(1)
        assert not on_disk(f'DONGAPP-{n}'), kep.previews()
    client.do(focus=1); wait(lambda: focus() == 'target', 'focus back')
def test_a_password_copied_and_replaced_at_once_stays_out():
    for n in range(5):
        client.copy(f'NHANH-{n}', formats=SECRET); client.copy(f'kế {n}'); kep.has(f'kế {n}')
    settle(); assert not on_disk('NHANH-')
def test_a_marked_image_stays_out():
    n = len(kep.items()); client.copy(formats={'image/png': png(33, 44), **SECRET}); time.sleep(.3); client.copy('sau ảnh'); kep.has('sau ảnh'); settle()
    assert not any(i['width'] == 33 for i in kep.items())
def test_a_password_stays_out_when_an_item_is_picked_right_after():
    client.copy('chọn cái này'); kep.has('chọn cái này')
    for n in range(5):
        c = Client('vault'); c.copy(f'BI-MAT-{n}', formats=SECRET); kep.open(); press(ENTER); kep.until('closed', visible='false'); c.kill(); time.sleep(.3)
    client.do(focus=1); wait(lambda: focus() == 'target', 'focus back'); press(SHIFT); time.sleep(.5)
    assert not [p for p in kep.previews() if 'BI-MAT' in p] and not on_disk('BI-MAT'), kep.previews()
def test_a_deleted_item_does_not_come_back():
    client.copy('XOA-TOI'); kep.has('XOA-TOI'); kep.ask('Delete', '(x)', kep.items()[0]['id']); client.copy('sau xoá'); kep.has('sau xoá'); settle()
    assert 'XOA-TOI' not in kep.previews()
    wait(lambda: not on_disk('XOA-TOI'), 'gone from disk', 10)
def test_nothing_from_a_pause_is_kept():
    kep.ask('Pause', '(b)', True); assert kep.health() == 'Paused'
    client.copy('LUC-TAM-DUNG'); settle(); kep.ask('Pause', '(b)', False); client.copy('sau tạm dừng'); kep.has('sau tạm dừng'); settle()
    assert not on_disk('LUC-TAM-DUNG')
def test_a_large_copy_and_a_small_one_right_after():
    path = os.environ['OUT'] + '/big.png'; open(path, 'wb').write(png(300, 300) + os.urandom(40_000_000))
    size = os.path.getsize(path)
    client.copy(formats={'image/png': '@' + path}); client.copy('nhỏ ngay sau')
    kep.has('nhỏ ngay sau'); settle(); assert all(i['size'] for i in kep.items())
    client.copy(formats={'image/png': '@' + path}); time.sleep(.15); client.copy('nhỏ kế tiếp')
    kep.has('nhỏ kế tiếp'); settle(); top = [(i['kind'], i['size']) for i in kep.items()[:2]]
    assert top == [('Text', len('nhỏ kế tiếp'.encode())), ('Image', size)], top
def test_a_copy_over_the_limit_is_skipped_and_the_desktop_survives():
    path = os.environ['OUT'] + '/huge.png'; open(path, 'wb').write(png(10, 10) + bytes(60_000_000)); n = len(kep.items())
    client.copy(formats={'image/png': '@' + path}); wait(lambda: kep.ask('SkippedTooLarge'), 'told', 10)
    client.copy('sau cái quá lớn'); kep.has('sau cái quá lớn'); assert len(kep.items()) == n + 1
def test_a_restart_keeps_items_and_recording():
    global kep
    client.copy('trước khi chết'); kep.has('trước khi chết'); kep.stop(); kep = Kep()
    assert 'trước khi chết' in kep.previews(); client.copy('sau khi sống lại'); kep.has('sau khi sống lại')
def test_a_password_that_outlives_a_restart_of_kep_stays_out():
    global kep
    c = Client('keeper'); c.copy('QUA-RESTART', formats=SECRET); time.sleep(.3); kep.stop(); kep = Kep(); time.sleep(.3); c.kill(); time.sleep(1)
    assert 'QUA-RESTART' not in kep.previews() and not on_disk('QUA-RESTART')
    client.do(focus=1); wait(lambda: focus() == 'target', 'focus back')
def test_undo_brings_an_item_back_and_it_can_be_found():
    client.copy('hoàn tác'); kep.has('hoàn tác'); i = kep.items()[0]['id']; kep.ask('Delete', '(x)', i); wait(lambda: 'hoàn tác' not in kep.previews(), 'deleted')
    kep.ask('Undo', '(x)', i); kep.has('hoàn tác'); time.sleep(7); assert 'hoàn tác' in kep.previews()
def test_health_names_the_problem():
    ext = lambda on: subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'enabled-extensions', '["kep@kep.github.io"]' if on else '[]'], check=True)
    assert kep.health() == 'Ok'; ext(False); wait(lambda: kep.health() == 'ExtensionOff', 'off'); ext(True); wait(lambda: kep.health() == 'Ok', 'back')
def test_a_full_disk_is_told_and_old_items_still_open():
    global kep
    kep.stop()
    d = os.environ['OUT'] + '/small'; os.makedirs(d); kep = Kep('bwrap', '--dev-bind', '/', '/', '--size', '3000000', '--tmpfs', d, env={'XDG_DATA_HOME': d})
    client.copy('còn chỗ'); kep.has('còn chỗ')
    path = os.environ['OUT'] + '/fill.png'; open(path, 'wb').write(png(10, 10) + os.urandom(5_000_000)); client.copy(formats={'image/png': '@' + path})
    wait(lambda: kep.health() == 'DiskFull', 'DiskFull'); assert 'còn chỗ' in kep.previews(); client.copy('vẫn ghi được'); kep.has('vẫn ghi được'); assert kep.health() == 'Ok'
def test_idle_costs_nothing():
    # Drawn by the CPU, so only Kep's own threads are measured. With the GPU, NVIDIA's driver adds a thread that wakes 100 times a second.
    global kep
    kep.stop(); kep = Kep(env={'GSK_RENDERER': 'cairo'}); time.sleep(4); a = kep.cpu(); time.sleep(12); used = kep.cpu() - a; assert used <= .01, used
def test_idle_with_the_gpu_costs_under_half_a_percent():
    global kep
    kep.stop(); kep = Kep(); time.sleep(4); a = kep.cpu(); time.sleep(12); used = kep.cpu() - a; assert used <= .06, used
run(globals())
