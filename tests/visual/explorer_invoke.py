"""Opens an Explorer window on a file, opens its context menu and clicks our entry (UI Automation).

usage: python tests/visual/explorer_invoke.py <file> [--classic] [--caption text]
Prints the entries found whose text contains 'Locksmith' and whether the click launched the UI.
"""
import subprocess, sys, time, ctypes
from pywinauto import Desktop
from pywinauto.keyboard import send_keys

path = sys.argv[1]
caption = sys.argv[sys.argv.index("--caption") + 1] if "--caption" in sys.argv else "Unlock with File Locksmith RS"
subprocess.Popen(["explorer.exe", f"/select,{path}"])
time.sleep(4)
if "--classic" in sys.argv:
    send_keys("+{F10}")
else:
    send_keys("{VK_APPS}")
time.sleep(1.5)
d = Desktop(backend="uia")
items = []
for w in d.windows():
    try:
        for it in w.descendants(control_type="MenuItem"):
            t = it.window_text()
            if "locksmith" in t.lower():
                items.append((t, it))
    except Exception:
        pass
print("entries:", [t for t, _ in items])
hit = [it for t, it in items if t == caption]
if not hit:
    send_keys("{ESC}{ESC}")
    sys.exit(3)
hit[0].invoke()
print("clicked", caption)
