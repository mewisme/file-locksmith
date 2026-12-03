"""Captures a top-level window of a process to PNG (DWM frame bounds, per-monitor DPI aware).

usage: python capture.py <pid|exe-name> <out.png> [--wait seconds] [--title substring]
"""
import ctypes, sys, time
from ctypes import wintypes
from PIL import ImageGrab

user32 = ctypes.windll.user32
dwm = ctypes.windll.dwmapi
kernel32 = ctypes.windll.kernel32
ctypes.windll.shcore.SetProcessDpiAwareness(2)

def pids_for(name):
    import subprocess
    out = subprocess.run(["tasklist", "/FI", f"IMAGENAME eq {name}", "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout
    return {int(l.split(",")[1].strip('"')) for l in out.splitlines() if l.startswith('"') and name.lower() in l.lower()}

def windows_of(pids):
    found = []
    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(h, _):
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
        if pid.value in pids and user32.IsWindowVisible(h):
            n = user32.GetWindowTextLengthW(h)
            buf = ctypes.create_unicode_buffer(n + 1)
            user32.GetWindowTextW(h, buf, n + 1)
            r = wintypes.RECT()
            dwm.DwmGetWindowAttribute(h, 9, ctypes.byref(r), ctypes.sizeof(r))
            if (r.right - r.left) > 200 and (r.bottom - r.top) > 100:
                found.append((h, buf.value, (r.left, r.top, r.right, r.bottom)))
        return True
    user32.EnumWindows(cb, 0)
    return found

def main():
    target, out = sys.argv[1], sys.argv[2]
    wait = float(sys.argv[sys.argv.index("--wait") + 1]) if "--wait" in sys.argv else 15
    title = sys.argv[sys.argv.index("--title") + 1] if "--title" in sys.argv else None
    deadline = time.time() + wait
    while time.time() < deadline:
        pids = {int(target)} if target.isdigit() else pids_for(target)
        wins = [w for w in windows_of(pids) if not title or title.lower() in w[1].lower()]
        if wins:
            h, t, rect = wins[0]
            user32.ShowWindow(h, 9)
            user32.SetForegroundWindow(h)
            time.sleep(1.2)
            r = wintypes.RECT()
            dwm.DwmGetWindowAttribute(h, 9, ctypes.byref(r), ctypes.sizeof(r))
            for i, a in enumerate(sys.argv):
                if a == "--click":
                    x, y = (int(v) for v in sys.argv[i + 1].split(","))
                    user32.SetCursorPos(r.left + x, r.top + y)
                    time.sleep(0.15)
                    user32.mouse_event(2, 0, 0, 0, 0); user32.mouse_event(4, 0, 0, 0, 0)
                    time.sleep(0.8)
            r = wintypes.RECT()
            dwm.DwmGetWindowAttribute(h, 9, ctypes.byref(r), ctypes.sizeof(r))
            ImageGrab.grab(bbox=(r.left, r.top, r.right, r.bottom), all_screens=True).save(out)
            print(f"captured '{t}' {r.right-r.left}x{r.bottom-r.top} -> {out}")
            return
        time.sleep(0.3)
    print("window not found"); sys.exit(1)

main()
