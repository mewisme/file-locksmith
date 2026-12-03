//! Scan benchmark harness: runs the real scanner repeatedly with selectable optimizations and
//! prints latency percentiles, CPU time, peak working set, handle counts and API counters.
//!
//! `locksmith-bench [--profile legacy|optimized|<custom>] [--iters N] [--warmup N]
//!                  [--threads N] [--no-modules] [--no-type-filter]
//!                  [--legacy-modules] [--stall-ms N] [--json] <path>...`

use std::time::{Duration, Instant};

use locksmith_windows::{HandleStrategy, ModuleStrategy, ScanMetrics, ScanOptions, Scanner};
use windows_sys::Win32::Foundation::{FILETIME, HANDLE};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount, GetProcessTimes};

fn ft(f: &FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

fn cpu_time() -> Duration {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    // SAFETY: pseudo handle, valid out pointers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    Duration::from_nanos((ft(&k) + ft(&u)) * 100)
}

fn peak_ws() -> usize {
    // SAFETY: zeroed POD, valid size, pseudo handle.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess() as HANDLE, &mut c, c.cb);
        c.PeakWorkingSetSize
    }
}

fn handle_count() -> u32 {
    let mut n = 0u32;
    // SAFETY: pseudo handle, valid out pointer.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut n) };
    n
}

fn pct(sorted: &[Duration], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i].as_secs_f64() * 1000.0
}

fn main() {
    let mut opts = ScanOptions::default();
    let (mut iters, mut warmup, mut json) = (20usize, 2usize, false);
    let mut paths: Vec<String> = Vec::new();
    let mut label = "optimized".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--profile" => {
                label = args.next().unwrap_or_default();
                if label == "legacy" {
                    opts = ScanOptions::legacy();
                }
            }
            "--iters" => iters = args.next().and_then(|v| v.parse().ok()).unwrap_or(iters),
            "--warmup" => warmup = args.next().and_then(|v| v.parse().ok()).unwrap_or(warmup),
            "--threads" => opts.threads = args.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--stall-ms" => {
                opts.stall_timeout = Duration::from_millis(args.next().and_then(|v| v.parse().ok()).unwrap_or(200))
            }
            "--no-modules" => opts.include_modules = false,
            "--no-type-filter" => opts.handle_strategy = HandleStrategy::QueryEveryHandle,
            "--legacy-modules" => opts.module_strategy = ModuleStrategy::LegacyKernelName,
            "--json" => json = true,
            p => paths.push(p.to_string()),
        }
    }
    let scanner = Scanner::new(opts);

    for _ in 0..warmup {
        let _ = scanner.scan(&paths);
    }
    let handles_before = handle_count();
    let cpu0 = cpu_time();
    let mut times = Vec::new();
    let mut last: Option<(locksmith_core::ScanReport, ScanMetrics)> = None;
    for _ in 0..iters {
        let t = Instant::now();
        let r = scanner.scan_with_metrics(&paths);
        times.push(t.elapsed());
        last = Some(r);
    }
    let cpu = cpu_time() - cpu0;
    let handles_after = handle_count();
    times.sort();
    let (report, m) = last.expect("iters > 0");
    let files: usize = report.processes.iter().map(|p| p.files.len()).sum();
    if json {
        println!(
            "{{\"profile\":\"{label}\",\"iters\":{iters},\"p50_ms\":{:.3},\"p95_ms\":{:.3},\"p99_ms\":{:.3},\"min_ms\":{:.3},\"cpu_ms_per_scan\":{:.3},\"peak_ws_mb\":{:.1},\"handles_before\":{handles_before},\"handles_after\":{handles_after},\"processes\":{},\"files\":{files},\"complete\":{},\"stalled\":{},\"system_handles\":{},\"candidates\":{},\"duplicates\":{},\"type_queries\":{},\"name_queries\":{},\"process_opens\":{},\"modules_seen\":{},\"phase_ms\":{{\"paths\":{:.2},\"procs\":{:.2},\"snapshot\":{:.2},\"handles\":{:.2},\"modules\":{:.2},\"assemble\":{:.2}}}}}",
            pct(&times, 0.5),
            pct(&times, 0.95),
            pct(&times, 0.99),
            pct(&times, 0.0),
            cpu.as_secs_f64() * 1000.0 / iters as f64,
            peak_ws() as f64 / 1048576.0,
            report.processes.len(),
            report.status.is_complete(),
            report.status.stalled_handles,
            m.system_handles,
            m.file_candidates,
            m.duplicates,
            m.type_queries,
            m.name_queries,
            m.process_opens,
            m.modules_seen,
            m.resolve_paths.as_secs_f64() * 1e3,
            m.process_list.as_secs_f64() * 1e3,
            m.handle_snapshot.as_secs_f64() * 1e3,
            m.handle_resolve.as_secs_f64() * 1e3,
            m.modules.as_secs_f64() * 1e3,
            m.assemble.as_secs_f64() * 1e3,
        );
    } else {
        println!(
            "profile={label} iters={iters} p50={:.2}ms p95={:.2}ms p99={:.2}ms min={:.2}ms cpu/scan={:.1}ms peakWS={:.1}MB handles {handles_before}->{handles_after}",
            pct(&times, 0.5),
            pct(&times, 0.95),
            pct(&times, 0.99),
            pct(&times, 0.0),
            cpu.as_secs_f64() * 1000.0 / iters as f64,
            peak_ws() as f64 / 1048576.0
        );
        println!(
            "  processes={} files={files} complete={} stalled={} inaccessible_procs={} unresolved={}",
            report.processes.len(),
            report.status.is_complete(),
            report.status.stalled_handles,
            report.status.inaccessible_processes,
            report.status.unresolved_paths
        );
        println!(
            "  system_handles={} candidates={} (type-filtered={}) dup={} type_q={} name_q={} proc_opens={} modules_seen={}",
            m.system_handles,
            m.file_candidates,
            m.filtered_by_type,
            m.duplicates,
            m.type_queries,
            m.name_queries,
            m.process_opens,
            m.modules_seen
        );
        println!(
            "  phases(ms): paths={:.2} procs={:.2} snapshot={:.2} handles={:.2} modules={:.2} assemble={:.2}",
            m.resolve_paths.as_secs_f64() * 1e3,
            m.process_list.as_secs_f64() * 1e3,
            m.handle_snapshot.as_secs_f64() * 1e3,
            m.handle_resolve.as_secs_f64() * 1e3,
            m.modules.as_secs_f64() * 1e3,
            m.assemble.as_secs_f64() * 1e3
        );
    }
}
