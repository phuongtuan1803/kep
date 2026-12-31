import os, subprocess, time
from lib import *
from app import Kep, png, typed

kep = Kep(); client = Client()
TMP = os.environ['OUT']
open(TMP + '/bao-gia.pdf', 'wb').write(b'x' * 2048)
def image(n): shut(); client.copy(formats={'image/png': png(300 + n, 200, n)}); wait(lambda: any(i['width'] == 300 + n for i in kep.items()), 'image')
def text(t): shut(); client.copy(t); kep.has(t)
def shut():
    if kep.state()['visible'] == 'true':
        kep.state()['query'] and press(ESC); press(ESC)
    kep.until('closed', visible='false'); wait(lambda: focus() == 'target', 'focus back')
for t in ('Họp nhóm lúc 9 giờ', 'cargo build', 'https://docs.gtk.org', '#0F6E56'): text(t)
for n in range(5): image(n)
client.copy(formats={'text/uri-list': f'file://{TMP}/bao-gia.pdf\r\n'}); kep.has(f'{TMP}/bao-gia.pdf'); text('mới nhất')
def opened(): shut(); return kep.open()
def ids(): return {i['preview'] or i['width']: i['id'] for i in kep.items()}

def test_the_newest_item_is_selected_and_whole_after_many_copies():
    for n in range(30): text(f'dòng {n}')
    s = opened(); assert s['text'] == 'dòng 29' and s['whole'] == 'true', s
    for _ in range(20): press(DOWN)
    kep.until('moved', text='dòng 9'); kep.until('visible', whole='true'); shut(); text('sau khi cuộn')
    kep.open(); kep.until('newest whole', text='sau khi cuộn', whole='true')
def test_the_newest_is_selected_in_the_right_column_too():
    image(20); s = opened(); assert s['column'] == 'Images' and s['selected'] == str(ids()[320]), s; kep.until('whole', whole='true')
def test_up_and_down_stay_inside_the_list():
    text('đỉnh'); opened(); press(UP); s = kep.until('top', text='đỉnh'); press(DOWN); kep.until('second', text=lambda t: t != 'đỉnh')
    press(UP); kep.until('top again', text='đỉnh')
def test_left_right_and_tab_change_column():
    text('trái'); opened(); press(RIGHT); a = kep.until('images', column='Images')['selected']; press(RIGHT); b = kep.until('next image', selected=lambda v: v != a)['selected']
    press(LEFT); kep.until('back one', selected=a); press(LEFT); kep.until('texts', column='Texts', text='trái'); press(TAB); kep.until('tab', column='Images'); press(TAB); kep.until('tab', column='Texts')
def test_down_in_the_grid_moves_by_row():
    text('lưới'); opened(); right = kep.state()['right']; press(RIGHT); a = kep.until('images', column='Images')['selected']; press(DOWN)
    b = kep.until('row below', selected=lambda v: v != a)['selected']; order = [str(i['id']) for i in kep.items() if i['kind'] in ('Image', 'Files')]
    assert order.index(b) >= 1, (right, order, a, b); press(UP); kep.until('back', selected=a)
def test_search_without_accents_filters_both_columns():
    text('một dòng khác'); opened(); typed('hop nhom'); s = kep.until('found', nleft='1', nright='0'); assert s['text'] == 'Họp nhóm lúc 9 giờ'
    w = [int(x) for x in s['widths'].split(',')]; kep.until('one wide column', widths=lambda v: v.split(',')[1] == '0' and int(v.split(',')[0]) > 900)
    press(ESC); kep.until('cleared', query='', visible='true', nright=lambda n: int(n) > 0); press(ESC); kep.until('closed', visible='false')
def test_search_finds_files_by_name():
    opened(); typed('bao-gia'); s = kep.until('file', nright='1', nleft='0', column='Images'); kep.until('size shown', side=lambda t: '2.0' in t or '2,0' in t)
def test_no_result_says_so_and_enter_does_nothing():
    opened(); typed('zzqq'); kep.until('no results', empty='No results'); press(ENTER); time.sleep(.2); assert kep.state()['visible'] == 'true'
def test_space_previews_while_held_and_types_when_searching():
    shut(); long = 'Đầu ' + 'x' * 3000 + ' CUỐI'; client.copy(long); wait(lambda: kep.previews()[0].startswith('Đầu'), 'long'); opened()
    test('Key', '(ub)', SPACE, True); kep.until('whole text', previewing='true', preview=long); test('Key', '(ub)', SPACE, False); kep.until('gone', previewing='false')
    press(RIGHT); press(RIGHT); kep.until('images', column='Images'); test('Key', '(ub)', SPACE, True); kep.until('picture', previewing='true', picture=lambda w: int(w) >= 300); test('Key', '(ub)', SPACE, False)
    kep.until('gone', previewing='false'); typed('a b'); kep.until('typed', query='a b', previewing='false')
def test_pin_keeps_an_item_on_top_but_the_newest_stays_selected():
    text('ghim tôi'); opened(); press(CTRL, ord('p')); wait(lambda: any(i['pinned'] and i['preview'] == 'ghim tôi' for i in kep.items()), 'pinned'); shut(); text('mới hơn')
    s = kep.open(); assert s['left'].startswith('ghim tôi|mới hơn') and s['text'] == 'mới hơn', s
    press(UP); kep.until('pinned one', text='ghim tôi'); press(CTRL, ord('p')); wait(lambda: not any(i['pinned'] for i in kep.items()), 'unpinned')
def test_delete_and_undo():
    text('xoá thử'); opened(); press(SHIFT, DELETE); kep.until('deleted', notice='Item deleted', text=lambda t: t != 'xoá thử'); press(CTRL, ord('z')); kep.has('xoá thử'); kep.until('told off', notice='')
def test_losing_focus_closes():
    opened(); other = Client('khác'); kep.until('closed', visible='false'); other.kill(); time.sleep(.3)
def test_super_v_again_closes():
    opened(); press(SUPER, ord('v')); kep.until('closed', visible='false')
def test_enter_puts_the_item_on_the_clipboard_once_and_on_top():
    text('dán tôi'); text('trên cùng'); n = len(kep.items()); opened(); press(DOWN); kep.until('second', text='dán tôi'); press(ENTER); press(ENTER); kep.until('closed', visible='false')
    wait(lambda: kep.previews()[0] == 'dán tôi', 'moved up'); time.sleep(.3); assert len(kep.items()) == n
def test_a_huge_line_opens():
    shut(); client.copy('dài ' * 2_500_000); wait(lambda: kep.items()[0]['size'] > 9_000_000, 'stored', 10); s = opened(); assert len(s['text']) <= 500; kep.until('whole', whole='true')
def test_a_file_that_is_gone_is_marked():
    p = TMP + '/tam.txt'; open(p, 'w').write('x'); shut(); client.copy(formats={'text/uri-list': f'file://{p}\r\n'}); kep.has(p); opened(); kep.until('size', side=lambda t: 'missing' not in t and t); shut()
    os.remove(p); kep.open(); kep.until('missing', side=lambda t: t.startswith('missing'))
def test_a_skipped_large_copy_is_mentioned_once():
    p = TMP + '/huge'; open(p, 'wb').write(png(5, 5) + bytes(60_000_000)); shut(); client.copy(formats={'image/png': '@' + p}); time.sleep(1.5)
    s = opened(); assert '50 MB' in s['notice'], s; shut(); s = kep.open(); assert s['notice'] == '', s
def test_paused_shows():
    kep.ask('Pause', '(b)', True); s = opened(); assert s['notice'].startswith('Paused'); kep.ask('Pause', '(b)', False); kep.until('cleared', notice='')
def test_colour_follows_the_system_without_moving_items():
    s = opened(); subprocess.run(['gsettings', 'set', 'org.gnome.desktop.interface', 'color-scheme', 'prefer-dark'], check=True)
    d = kep.until('dark', dark='true'); assert d['left'] == s['left'] and d['widths'] == s['widths']; subprocess.run(['gsettings', 'reset', 'org.gnome.desktop.interface', 'color-scheme'], check=True); kep.until('light', dark='false')
def test_large_layout_moves_by_one_and_by_row():
    text('lớn'); kep.ask('Look', '(bb)', True, True); opened(); press(RIGHT); order = [str(i['id']) for i in kep.items() if i['kind'] in ('Image', 'Files')]
    kep.until('first', selected=order[0], whole='true'); press(RIGHT); kep.until('second', selected=order[1]); press(DOWN); kep.until('three on', selected=order[4]); press(UP); kep.until('back', selected=order[1])
    kep.ask('Look', '(bb)', False, False)
def test_without_the_extension_it_still_opens_searches_and_copies():
    from app import KEP
    text('không extension'); shut(); subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disable-user-extensions', 'true'], check=True); wait(lambda: kep.health() == 'ExtensionOff', 'off')
    subprocess.run([KEP], check=True); s = kep.until('open', visible='true'); assert 'extension is off' in s['notice'], s
    kep.ask('Pick'); kep.until('closed', visible='false')
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disable-user-extensions', 'false'], check=True); wait(lambda: kep.health() == 'Ok', 'on')
run(globals())
