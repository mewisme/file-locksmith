"""UI startup latency (process start -> top-level window visible) and idle memory. usage: python benchmarks/ui_startup.py [runs]"""
import ctypes, subprocess, sys, time, pathlib, statistics
from ctypes import wintypes
root = pathlib.Path(__file__).resolve().parents[1]
exe = root / "target" / "release" / "file-locksmith-ui.exe"
user32 = ctypes.windll.user32
def visible_window(pid):
    found = []
    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def cb(h, _):
        p = wintypes.DWORD(); user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(h):
            r = wintypes.RECT(); user32.GetWindowRect(h, ctypes.byref(r))
            if r.right - r.left > 300: found.append(h)
        return True
    user32.EnumWindows(cb, 0); return bool(found)
def working_set(pid):
    out = subprocess.run(["powershell", "-NoProfile", "-c", f"(Get-Process -Id {pid}).WorkingSet64/1MB"], capture_output=True, text=True).stdout
    return float(out.strip())
runs = int(sys.argv[1]) if len(sys.argv) > 1 else 6
f = root / "target" / "vis" / "a.txt"; f.parent.mkdir(parents=True, exist_ok=True); f.write_text("x")
times, mem = [], []
for i in range(runs):
    t = time.perf_counter(); p = subprocess.Popen([str(exe), str(f)])
    while not visible_window(p.pid):
        time.sleep(0.005)
        if time.perf_counter() - t > 20: break
    times.append((time.perf_counter() - t) * 1000)
    time.sleep(3); mem.append(working_set(p.pid)); p.kill(); p.wait()
print(f"window visible: first(cold-ish) {times[0]:.0f} ms, warm p50 {statistics.median(times[1:]):.0f} ms, min {min(times):.0f}, max {max(times):.0f}")
print(f"idle working set after 3 s: median {statistics.median(mem):.0f} MB")
