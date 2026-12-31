import os, subprocess, time
from lib import *
from app import Kep, png

kep = Kep(); client = Client(); TMP = os.environ['OUT']
def shut():
    if kep.state()['visible'] == 'true': press(ESC)
    kep.until('closed', visible='false'); wait(lambda: focus() == 'target', 'focus back')
# Wayland takes a copy only after a newer key press than the last one, as with a real Ctrl+C.
def copy(preview=None, **k): shut(); client.do(reset=1); press(SHIFT); wait(lambda: 'shift_l' in client.state()['keys'], 'key arrived'); client.do(reset=1); client.copy(**k); wait(lambda: kep.items() and (preview is None or kep.previews()[0] == preview), 'recorded'); time.sleep(.25)
def got(**want):
    def ok():
        s = client.state(); return s if all((v(s[k]) if callable(v) else s[k] == v) for k, v in want.items()) else None
    try: return wait(ok, 'target got it')
    except AssertionError as e: raise AssertionError(f"{e}; target {client.state()}; notice {kep.ask('LastNotice')!r}; focus {focus()!r}")
def hold(key, down): test('Key', '(ub)', key, down)

def test_enter_pastes_with_every_format():
    copy('đậm', text='đậm', formats={'text/html': '<b>đậm</b>'}); kep.open(); press(ENTER)
    s = got(text='đậm'); assert 'text/html' in s['formats'] and s['keys'][-1] == 'Ctrl+v', s
def test_shift_enter_held_for_long_pastes_plain_text_with_ctrl_v():
    copy('thường', text='thường', formats={'text/html': '<b>thường</b>'}); kep.open(); hold(SHIFT, True); hold(ENTER, True); hold(ENTER, False); time.sleep(.4)
    assert client.state()['text'] == ''; hold(SHIFT, False); s = got(text='thường'); assert 'text/html' not in s['formats'] and 'Ctrl+Shift+v' not in s['keys'], s
def test_an_image_pastes():
    copy(formats={'image/png': png(321, 200)}); wait(lambda: kep.items()[0]['width'] == 321, 'image'); kep.open(); press(ENTER); got(pasted=321)
def test_a_cut_file_pastes_as_a_copy_and_as_a_path():
    p = TMP + '/a b.txt'; open(p, 'w').write('x'); uri = f'file://{TMP}/a%20b.txt'
    copy(p, formats={'text/uri-list': uri + '\r\n', 'x-special/gnome-copied-files': f'cut\n{uri}'}); kep.open(); press(ENTER)
    s = got(formats=lambda f: 'x-special/gnome-copied-files' in f); assert client.do(read='x-special/gnome-copied-files')['data'].startswith('copy\n')
    client.do(reset=1); kep.open(); press(SHIFT, ENTER); got(text=p)
def test_a_terminal_gets_ctrl_shift_v():
    copy('ls -la', text='ls -la'); term = Client('term', 'org.gnome.Ptyxis'); kep.open(); press(ENTER)
    s = wait(lambda: (lambda s: s if s['keys'] else None)(term.state()), 'keys'); time.sleep(.1); assert 'Ctrl+Shift+v' in term.state()['keys'], term.state(); term.kill(); time.sleep(.3)
def test_a_program_added_to_the_terminals_counts():
    subprocess.run(['gsettings', '--schemadir', os.environ['XDG_DATA_HOME'] + '/gnome-shell/extensions/kep@kep.github.io/schemas', 'set', 'org.gnome.shell.extensions.kep', 'terminals', "['my.Term']"], check=True); time.sleep(.3)
    copy('pwd', text='pwd'); term = Client('mine', 'my.Term'); kep.open(); press(ENTER); wait(lambda: 'Ctrl+Shift+v' in term.state()['keys'], 'ctrl shift v'); term.kill(); time.sleep(.3)
def test_a_closed_target_gets_nothing_and_the_user_is_told():
    copy('mất cửa sổ', text='mất cửa sổ'); gone = Client('gone'); kep.open(); gone.kill(); time.sleep(.1)
    if kep.state()['visible'] == 'false': kep.open()
    kep.ask('Pick'); wait(lambda: kep.ask('LastNotice') == 'no-window', 'told'); wait(lambda: focus() == 'target', 'focus'); time.sleep(.3); assert not [k for k in client.state()['keys'] if 'v' in k], client.state()
def test_keys_held_too_long_press_nothing():
    copy('giữ phím', text='giữ phím'); kep.open(); hold(SHIFT, True); hold(ENTER, True); hold(ENTER, False); time.sleep(1.3); hold(SHIFT, False)
    wait(lambda: kep.ask('LastNotice') == 'keys-held', 'told'); time.sleep(.3); assert client.state()['text'] == ''
def test_super_v_twice_at_once_ends_closed():
    shut(); press(SUPER, ord('v')); press(SUPER, ord('v')); time.sleep(.6); assert kep.state()['visible'] == 'false', kep.state()
def test_enter_twice_pastes_once_and_moves_the_item_up():
    copy('một', text='một'); copy('hai', text='hai'); n = len(kep.items()); kep.open(); press(DOWN); kep.until('second', text='một'); press(ENTER); press(ENTER)
    got(text=lambda t: 'một' in t); time.sleep(.3); assert client.state()['text'].count('một') == 1, client.state(); assert kep.previews()[0] == 'một' and len(kep.items()) == n
def test_pasting_twenty_times_in_a_row():
    copy('lặp', text='lặp ')
    for n in range(20): kep.open(); press(ENTER); got(text='lặp ' * (n + 1)); kep.until('closed', visible='false')
def test_alternating_items_never_paste_the_previous_one():
    copy('A;', text='A;'); copy('B;', text='B;'); want = ''
    for n in range(40):
        t = {'A;': 'B;', 'B;': 'A;'}[kep.previews()[0]]; kep.open(); press(DOWN); kep.until('second', text=t); press(ENTER); want += t; got(text=want); kep.until('closed', visible='false'); wait(lambda: kep.previews()[0] == t, 'moved up')
run(globals())
