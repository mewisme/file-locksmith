"""Reproducible benchmark suite: reference PowerToys FileLocksmithCLI vs FileLocksmithRSCLI (this repo).

usage: python benchmarks/run.py [--out benchmarks/results/<name>.json] [--runs N] [--only scenario,...]

Requires: cargo build --release (cli, bench, fixture) and PowerToys installed per user
(%LOCALAPPDATA%\\PowerToys\\FileLocksmithCLI.exe) for the reference column. Every scenario creates real
locks with locksmith-fixture processes; nothing touches unrelated processes.
Measures end-to-end CLI wall time (process start included) for both tools, and the in-process
scanner latency/CPU/memory/handle counters through locksmith-bench for the legacy algorithm vs the
optimized one.
"""
import json, os, pathlib, shutil, statistics, subprocess, sys, tempfile, time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from scrub import scrub

root = pathlib.Path(__file__).resolve().parents[1]
rel = root / "target" / "release"
CLI, BENCH, FX = rel / "FileLocksmithRSCLI.exe", rel / "locksmith-bench.exe", rel / "locksmith-fixture.exe"
REF = pathlib.Path(os.environ["LOCALAPPDATA"]) / "PowerToys" / "FileLocksmithCLI.exe"
args = sys.argv[1:]
runs = int(args[args.index("--runs") + 1]) if "--runs" in args else 10
out_path = pathlib.Path(args[args.index("--out") + 1]) if "--out" in args else root / "benchmarks" / "results" / "latest.json"
only = set(args[args.index("--only") + 1].split(",")) if "--only" in args else None

work = pathlib.Path(tempfile.mkdtemp(prefix="flbench-"))
fixtures: list[subprocess.Popen] = []

def fixture(*a):
    p = subprocess.Popen([str(FX), *map(str, a)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    p.stdout.readline()
    fixtures.append(p)
    return p

def stop_fixtures():
    for p in fixtures:
        try: p.stdin.close()
        except Exception: pass
    for p in fixtures:
        try: p.wait(timeout=10)
        except Exception: p.kill()
    fixtures.clear()

def pct(v, q):
    v = sorted(v)
    return v[min(len(v) - 1, round((len(v) - 1) * q))]

def time_cli(exe, paths, n):
    ts, pids = [], None
    for _ in range(n):
        t = time.perf_counter()
        r = subprocess.run([str(exe), "--json", *map(str, paths)], capture_output=True, text=True, encoding="utf-8", errors="replace")
        ts.append((time.perf_counter() - t) * 1000)
        try:
            pids = sorted((p["pid"] for p in json.loads(r.stdout)["processes"]))
        except Exception:
            pids = None
    return {"p50_ms": round(pct(ts, .5), 1), "p95_ms": round(pct(ts, .95), 1), "p99_ms": round(pct(ts, .99), 1), "min_ms": round(min(ts), 1), "detected": pids}

def bench(profile, paths, extra=()):
    r = subprocess.run([str(BENCH), "--profile", profile, "--json", "--iters", "10", "--warmup", "1", *extra, *map(str, paths)], capture_output=True, text=True)
    try: return json.loads(r.stdout)
    except Exception: return {"error": r.stdout + r.stderr}

results = {}
def scenario(name, paths, expect_fixture_pids=None):
    if only and name not in only: return
    print(f"== {name}", flush=True)
    res = {"paths": [str(p) for p in paths]}
    if REF.exists():
        res["reference_cli"] = time_cli(REF, paths, runs)
    res["rust_cli"] = time_cli(CLI, paths, runs)
    res["scanner_legacy"] = bench("legacy", paths)
    res["scanner_optimized"] = bench("optimized", paths)
    if expect_fixture_pids:
        for k in ("reference_cli", "rust_cli"):
            if k in res and res[k]["detected"] is not None:
                got = set(res[k]["detected"])
                res[k]["missing_fixture_pids"] = sorted(set(expect_fixture_pids) - got)
    results[name] = res
    print(json.dumps({k: (v if k != "paths" else None) for k, v in res.items() if k != "paths"})[:900], flush=True)

try:
    f1 = work / "one.txt"; f1.write_text("x")
    p = fixture("hold", f1)
    scenario("1_one_file_one_process", [f1], [p.pid])

    f2 = work / "multi.txt"; f2.write_text("x")
    ps = [fixture("hold", f2) for _ in range(3)]
    scenario("2_one_file_three_processes", [f2], [x.pid for x in ps])
    stop_fixtures()

    fa, fb_, fc = (work / n for n in ("a.txt", "b.txt", "c.txt"))
    for f in (fa, fb_, fc): f.write_text("x")
    ps = [fixture("hold", fa), fixture("hold", fb_), fixture("hold", fc)]
    scenario("3_three_files_three_processes", [fa, fb_, fc], [x.pid for x in ps])
    stop_fixtures()

    tree = work / "tree"
    for i in range(20):
        d = tree / f"d{i}" / "sub"; d.mkdir(parents=True)
        for j in range(25): (d / f"f{j}.txt").write_text("x")
    deep = tree / "d7" / "sub" / "f3.txt"
    p = fixture("hold", deep)
    scenario("4_recursive_directory", [tree], [p.pid])
    big = work / "big"
    for i in range(200):
        d = big / f"d{i}"; d.mkdir(parents=True)
        for j in range(50): (d / f"f{j}.txt").write_text("x")
    stop_fixtures()
    p = fixture("hold", big / "d123" / "f7.txt")
    scenario("5_large_directory_tree_10k_files", [big], [p.pid])
    stop_fixtures()

    p = fixture("hold", work / "one.txt")
    scenario("6_drive_wide", [pathlib.Path(str(work)[:3])], [p.pid])
    stop_fixtures()

    hm = work / "many.txt"; hm.write_text("x")
    ps = [fixture("hold-many", hm, 20000), fixture("hold-many", hm, 20000)]
    scenario("7_large_handle_table_plus_40k_handles", [hm], [x.pid for x in ps])
    stop_fixtures()

    dlls = []
    src = pathlib.Path(r"C:\Windows\System32\cabinet.dll")
    for i in range(150):
        d = work / f"dll{i}.dll"; shutil.copy(src, d); dlls.append(d)
    ps = [fixture("load-dll", *dlls) for _ in range(3)]
    scenario("8_processes_with_many_modules", [work / "dll0.dll", work / "dll149.dll"], [x.pid for x in ps])
    stop_fixtures()

    scenario("13_path_without_lockers", [work / "one.txt"])
    scenario("13b_nonexistent_path", [work / "does-not-exist.txt"])

    # concurrent invocations: 8 CLIs at once, wall time for the batch
    p = fixture("hold", work / "one.txt")
    if "concurrent" not in (only or {"concurrent"}) or True:
        if not only or "12_concurrent_invocations" in only:
            print("== 12_concurrent_invocations", flush=True)
            res = {}
            for label, exe in (("reference_cli", REF), ("rust_cli", CLI)):
                if not exe.exists(): continue
                t = time.perf_counter()
                procs = [subprocess.Popen([str(exe), "--json", str(work / "one.txt")], stdout=subprocess.PIPE) for _ in range(8)]
                outs = [q.communicate()[0] for q in procs]
                wall = (time.perf_counter() - t) * 1000
                ok = sum(1 for o in outs if str(p.pid).encode() in o)
                res[label] = {"batch_wall_ms": round(wall, 1), "correct_of_8": ok}
            results["12_concurrent_invocations"] = res
            print(json.dumps(res), flush=True)
    stop_fixtures()
finally:
    stop_fixtures()
    shutil.rmtree(work, ignore_errors=True)

# Results are meant to be shared: no machine name, no user profile or temp paths.
meta = {"reference": "%LOCALAPPDATA%\\PowerToys\\FileLocksmithCLI.exe" if REF.exists() else None, "runs": runs}
out_path.parent.mkdir(parents=True, exist_ok=True)
out_path.write_text(scrub(json.dumps({"meta": meta, "results": results}, indent=1)), encoding="utf-8")
print("wrote", out_path)
