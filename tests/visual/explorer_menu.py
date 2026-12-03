"""Opens an Explorer window with a file selected, opens its context menu (Menu key) and screenshots the screen.

usage: python tests/visual/explorer_menu.py <file> <out.png> [--shift]   (--shift = classic menu via Shift+F10)
"""
import ctypes, subprocess, sys, time
from PIL import ImageGrab
user32 = ctypes.windll.user32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
VK_APPS, VK_SHIFT, VK_F10, VK_ESCAPE = 0x5D, 0x10, 0x79, 0x1B

def key(vk, up=True):
    user32.keybd_event(vk, 0, 0, 0)
    if up: user32.keybd_event(vk, 0, 2, 0)

path, out = sys.argv[1], sys.argv[2]
subprocess.Popen(["explorer.exe", f"/select,{path}"])
time.sleep(4)
if "--shift" in sys.argv:
    key(VK_SHIFT, up=False); key(VK_F10); user32.keybd_event(VK_SHIFT, 0, 2, 0)
else:
    key(VK_APPS)
time.sleep(1.5)
ImageGrab.grab(all_screens=True).save(out)
key(VK_ESCAPE); key(VK_ESCAPE)
print("saved", out)
