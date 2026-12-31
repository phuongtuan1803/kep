"""Files copied in the real VS Code and pasted there and in Files. Needs both programs; they run with empty temporary settings."""
from lib import *
from app import Kep
TMP = os.environ['OUT']; W = TMP + '/work'; os.makedirs(W + '/a-sub'); open(W + '/b file.txt', 'w').write('hello')
kep = Kep(); os.makedirs(TMP + '/code/User')
open(TMP + '/code/User/settings.json', 'w').write('{"telemetry.telemetryLevel":"off","update.mode":"none","workbench.startupEditor":"none","chat.disableAIFeatures":true,"workbench.enableExperiments":false}')
code = subprocess.Popen(['/usr/share/code/code', '--user-data-dir', TMP + '/code', '--extensions-dir', TMP + '/ext', '--disable-extensions', '--disable-workspace-trust', '--skip-welcome', '--password-store=basic', '--ozone-platform=wayland', '--disable-gpu', W], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
wait(lambda: 'work' in focus(), 'VS Code opened', 30); time.sleep(5); MAIN = focus()

def test_a_file_copied_in_vs_code_pastes_there_and_in_files():
    press(CTRL, SHIFT, ord('e')); time.sleep(1); press(65360); time.sleep(.3); press(DOWN); time.sleep(.3); press(CTRL, ord('c'))
    kep.has(W + '/b file.txt'); assert kep.items()[0]['kind'] == 'Files'
    other = Client(); press(SHIFT); time.sleep(.2); other.copy('something else'); kep.has('something else'); other.kill(); wait(lambda: focus() == MAIN, 'VS Code has the focus')
    press(65360); time.sleep(.3); kep.open()
    if 'b file' not in kep.state()['text']: press(RIGHT); time.sleep(.2)
    press(ENTER); wait(lambda: os.path.exists(W + '/a-sub/b file.txt'), f"pasted in VS Code; {kep.ask('LastNotice')}; {os.listdir(W)}")
def test_it_pastes_in_files():
    os.makedirs(TMP + '/dest'); files = subprocess.Popen(['nautilus', '--new-window', TMP + '/dest'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait(lambda: focus() not in (MAIN, ''), 'Files opened', 15); time.sleep(2); kep.open()
    if 'b file' not in kep.state()['text']: press(RIGHT); time.sleep(.2)
    press(ENTER); wait(lambda: os.path.exists(TMP + '/dest/b file.txt'), f"pasted in Files; {kep.ask('LastNotice')}; {focus()}")
run(globals())
