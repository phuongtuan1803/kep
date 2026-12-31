import os
os.environ['KEP_OLD'] = '30'
from lib import *
from app import Kep
def test_an_extension_that_gnome_refuses_is_told_without_being_asked():
    kep = Kep(); wait(lambda: kep.health() == 'Unsupported', 'unsupported'); wait(lambda: kep.ask('LastNotice') == 'not-recording', 'notified', 6)
run(globals())
