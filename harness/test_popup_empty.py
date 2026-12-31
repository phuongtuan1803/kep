from lib import *
from app import Kep
kep = Kep(); client = Client()
def test_empty_history_says_what_to_do():
    s = kep.open(); assert s['empty'].startswith('Nothing copied yet'), s
def test_the_first_copy_replaces_the_sentence():
    press(ESC); kep.until('closed', visible='false'); wait(lambda: focus() == 'target', 'focus back')
    client.copy('đầu tiên'); kep.has('đầu tiên'); s = kep.open(); assert s['empty'] == '' and s['text'] == 'đầu tiên', s
def test_vietnamese():
    global kep
    press(ESC); kep.stop(); kep = Kep(env={'LANGUAGE': 'vi', 'LANG': 'vi_VN.UTF-8'}); kep.ask('Pause', '(b)', True); s = kep.open(); assert s['notice'].startswith('Đang tạm dừng'), s
run(globals())
