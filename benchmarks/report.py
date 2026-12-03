"""Renders benchmarks/results/*.json into markdown tables (python benchmarks/report.py run1.json [run1b.json ...])."""
import json, pathlib, sys
res = {}
for f in sys.argv[1:]:
    res.update(json.load(open(f))["results"])
print("| Scenario | Reference CLI p50 / p95 (ms) | Rust CLI p50 / p95 (ms) | Speed-up p50 | Detected (ref / rust) | Legacy algo. scan p50 (ms) | Optimized scan p50 / p95 / p99 (ms) | CPU per scan legacy -> optimized (ms) |")
print("|---|---|---|---|---|---|---|---|")
for name in sorted(res, key=lambda n: (int(''.join(c for c in n.split('_')[0] if c.isdigit())), n)):
    r = res[name]
    if "reference_cli" in r and "rust_cli" in r and "scanner_optimized" in r:
        a, b, l, o = r["reference_cli"], r["rust_cli"], r["scanner_legacy"], r["scanner_optimized"]
        det = lambda x: "-" if x.get("detected") is None else str(len(x["detected"]))
        print(f"| {name} | {a['p50_ms']} / {a['p95_ms']} | {b['p50_ms']} / {b['p95_ms']} | {a['p50_ms']/b['p50_ms']:.1f}x | {det(a)} / {det(b)} | {l['p50_ms']:.0f} | {o['p50_ms']:.1f} / {o['p95_ms']:.1f} / {o['p99_ms']:.1f} | {l['cpu_ms_per_scan']:.0f} -> {o['cpu_ms_per_scan']:.0f} |")
c = res.get("12_concurrent_invocations")
if c:
    print(f"\nConcurrent invocations (8 CLIs started together): reference {c['reference_cli']['batch_wall_ms']} ms ({c['reference_cli']['correct_of_8']}/8 correct), rust {c['rust_cli']['batch_wall_ms']} ms ({c['rust_cli']['correct_of_8']}/8 correct).")
