"""Optimization ablation: one scenario (one file, one locking process), each optimization toggled in the
real scanner via locksmith-bench. usage: python benchmarks/ablation.py [out.json]"""
import json, pathlib, subprocess, sys, tempfile, shutil, os
root = pathlib.Path(__file__).resolve().parents[1]
rel = root / "target" / "release"
work = pathlib.Path(tempfile.mkdtemp(prefix="flabl-"))
f = work / "a.txt"; f.write_text("x")
fx = subprocess.Popen([str(rel / "locksmith-fixture.exe"), "hold", str(f)], stdin=subprocess.PIPE, stdout=subprocess.PIPE); fx.stdout.readline()
profiles = [
    ("legacy (original algorithm, 1 thread)", ["--profile", "legacy"]),
    ("+ calibrated File-type filter (1 thread, legacy modules)", ["--threads", "1", "--legacy-modules"]),
    ("+ GetMappedFileNameW modules (1 thread)", ["--threads", "1"]),
    ("+ 8 worker threads (= optimized default)", []),
    ("optimized without type filter (8 threads)", ["--no-type-filter"]),
    ("optimized, 4 threads", ["--threads", "4"]),
    ("optimized, 2 threads", ["--threads", "2"]),
    ("optimized, handles only (no modules)", ["--no-modules"]),
    ("handles only: original (1 thread, query every handle)", ["--profile", "legacy", "--no-modules"]),
    ("handles only: type filter, 1 thread", ["--threads", "1", "--no-modules"]),
    ("handles only: type filter, 4 threads", ["--threads", "4", "--no-modules"]),
]
rows = []
try:
    for name, extra in profiles:
        r = subprocess.run([str(rel / "locksmith-bench.exe"), "--json", "--iters", "30", "--warmup", "3", *extra, str(f)], capture_output=True, text=True)
        d = json.loads(r.stdout); d["name"] = name; rows.append(d)
        print(f"{name:62s} p50 {d['p50_ms']:8.2f}  p95 {d['p95_ms']:8.2f}  cpu {d['cpu_ms_per_scan']:7.1f} ms  dup {d['duplicates']:6d}  found {d['processes']}")
finally:
    fx.stdin.close(); fx.wait(); shutil.rmtree(work, ignore_errors=True)
out = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else root / "benchmarks" / "results" / "ablation.json"
out.write_text(json.dumps(rows, indent=1))
