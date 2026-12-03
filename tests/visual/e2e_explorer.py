"""End-to-end: installed build + real Explorer. Holds a file in a fixture, clicks our context menu entry,
verifies the UI started with the file and screenshots it.

usage: python tests/visual/e2e_explorer.py [--classic]
"""
import pathlib, subprocess, sys, time, os
root = pathlib.Path(__file__).resolve().parents[2]
f = root / "target" / "vis" / "exp" / "locked-file.txt"
f.parent.mkdir(parents=True, exist_ok=True); f.write_text("x")
fx = subprocess.Popen([str(root / "target" / "release" / "locksmith-fixture.exe"), "hold", str(f)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
fx.stdout.readline()
log = pathlib.Path(os.environ["LOCALAPPDATA"]) / "FileLocksmithRS" / "Logs" / "ui.log"
before = log.read_text() if log.exists() else ""
subprocess.run(["taskkill", "/IM", "file-locksmith-ui.exe", "/F"], capture_output=True)
args = [sys.executable, str(root / "tests" / "visual" / "explorer_invoke.py"), str(f)] + (["--classic"] if "--classic" in sys.argv else [])
r = subprocess.run(args, capture_output=True, text=True)
print(r.stdout.strip(), r.stderr[-300:])
time.sleep(4)
after = log.read_text() if log.exists() else ""
new = after[len(before):]
print("ui.log new lines:", new.strip() or "(none)")
out = root / "target" / "vis" / ("from-explorer-classic.png" if "--classic" in sys.argv else "from-explorer.png")
c = subprocess.run([sys.executable, str(root / "tests" / "visual" / "capture.py"), "file-locksmith-ui.exe", str(out), "--wait", "10"], capture_output=True, text=True)
print(c.stdout.strip())
subprocess.run(["taskkill", "/IM", "file-locksmith-ui.exe", "/F"], capture_output=True)
fx.stdin.close()
subprocess.run(["taskkill", "/IM", "explorer.exe", "/FI", "WINDOWTITLE eq locked-file*"], capture_output=True)
