"""Screenshots the reference (PowerToys) and our File Locksmith UI against identical fixture state.

usage: python tests/visual/shot.py <ref|ours> <out.png> [--profile release|debug] [--wait s]
Both apps are pointed at a.txt/b.txt held by two fixture processes.
"""
import os, subprocess, sys, time, pathlib

root = pathlib.Path(__file__).resolve().parents[2]
mode, out = sys.argv[1], sys.argv[2]
profile = sys.argv[sys.argv.index("--profile") + 1] if "--profile" in sys.argv else "release"
extra = []
for i, a in enumerate(sys.argv):
    if a == "--click":
        extra += ["--click", sys.argv[i + 1]]
empty = "--empty" in sys.argv
wait = float(sys.argv[sys.argv.index("--wait") + 1]) if "--wait" in sys.argv else 4

vis = root / "target" / "vis"; vis.mkdir(parents=True, exist_ok=True)
a, b = vis / "a.txt", vis / "b.txt"
a.write_text("x"); b.write_text("x")
if empty:
    c = vis / "free.txt"; c.write_text("x")
fx = root / "target" / profile / "locksmith-fixture.exe"
procs = [] if empty else [subprocess.Popen([str(fx), "hold", str(a), str(b)], stdin=subprocess.PIPE, stdout=subprocess.PIPE),
         subprocess.Popen([str(fx), "hold", str(a)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)]
for p in procs:
    p.stdout.readline()

if mode == "ref":
    state = pathlib.Path(os.environ["LOCALAPPDATA"]) / "Microsoft" / "PowerToys" / "File Locksmith" / "last-run.log"
    state.write_bytes(b"".join(s.encode("utf-16-le") + "\n".encode("utf-16-le") for s in ([str(c), ""] if empty else [str(a), str(b), ""])))
    exe = pathlib.Path(os.environ["LOCALAPPDATA"]) / "PowerToys" / "WinUI3Apps" / "PowerToys.FileLocksmithUI.exe"
    app = subprocess.Popen([str(exe)])
else:
    exe = root / "target" / profile / "file-locksmith-ui.exe"
    app = subprocess.Popen([str(exe), str(c)] if empty else [str(exe), str(a), str(b)])

time.sleep(wait)
r = subprocess.run([sys.executable, str(root / "tests" / "visual" / "capture.py"), str(app.pid), out, "--wait", "20", *extra])
app.kill()
for p in procs:
    p.stdin.close()
sys.exit(r.returncode)
