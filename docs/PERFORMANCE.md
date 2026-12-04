# Performance report

All numbers were measured on one machine (Windows 11 26200 x64, 20 logical CPUs, ~120k system handles, ~500 processes,
non-elevated unless stated), release builds, by the scripts in `benchmarks/` (raw JSON in `benchmarks/results/`).
Reference = installed PowerToys 0.102.3101.0 `FileLocksmithCLI.exe` (the CLI reuses the same scanner as the GUI).
"CLI wall time" includes process start. Every scenario creates real locks with `locksmith-fixture` processes; the
"Detected" columns count the processes reported and the fixture PIDs are checked (a `missing_fixture_pids` entry would
be a false negative; none occurred).

## End-to-end CLI and scanner

| Scenario | Reference CLI p50 / p95 (ms) | Rust CLI p50 / p95 (ms) | Speed-up p50 | Detected (ref / rust) | Legacy algo. scan p50 (ms) | Optimized scan p50 / p95 / p99 (ms) | CPU per scan legacy -> optimized (ms) |
|---|---|---|---|---|---|---|---|
| 1_one_file_one_process | 758.8 / 783.2 | 35.7 / 39.4 | 21.3x | 1 / 1 | 776 | 28.6 / 29.5 / 29.5 | 680 -> 111 |
| 2_one_file_three_processes | 757.3 / 769.0 | 36.3 / 37.4 | 20.9x | 3 / 3 | 760 | 27.7 / 28.0 / 28.0 | 666 -> 98 |
| 3_three_files_three_processes | 761.2 / 779.5 | 35.1 / 35.8 | 21.7x | 3 / 3 | 751 | 28.2 / 28.7 / 28.7 | 641 -> 86 |
| 4_recursive_directory | 759.5 / 768.1 | 35.9 / 37.1 | 21.2x | 1 / 1 | 749 | 28.7 / 29.6 / 29.6 | 664 -> 105 |
| 5_large_directory_tree_10k_files | 750.1 / 751.8 | 34.3 / 35.6 | 21.9x | 1 / 1 | 755 | 27.7 / 28.7 / 28.7 | 658 -> 98 |
| 6_drive_wide | 781.8 / 790.0 | 44.1 / 45.0 | 17.7x | 148 / 148 | 755 | 33.9 / 34.3 / 34.3 | 641 -> 97 |
| 7_large_handle_table_plus_40k_handles | 1127.1 / 1159.4 | 182.7 / 196.8 | 6.2x | 2 / 2 | 888 | 178.7 / 185.5 / 185.5 | 770 -> 495 |
| 8_processes_with_many_modules | 775.6 / 788.7 | 35.6 / 37.4 | 21.8x | 3 / 3 | 767 | 27.8 / 28.0 / 28.0 | 661 -> 106 |
| 13_path_without_lockers | 749.1 / 753.8 | 34.7 / 35.5 | 21.6x | 0 / 0 | 743 | 27.9 / 28.7 / 28.7 | 658 -> 108 |
| 13b_nonexistent_path | 747.7 / 763.4 | 4.4 / 5.0 | 169.9x | 0 / 0 | 0 | 0.0 / 0.0 / 0.0 | 0 -> 0 |

Concurrent invocations (8 CLIs started together): reference 1226.6 ms (8/8 correct), rust 97.7 ms (8/8 correct).


* Scenario 7 holds 2 x 20,000 extra handles to one file (161k system handles). The cost there is dominated by
  `DuplicateHandle` + name queries for the 40k real file handles that *must* be examined, which is why the speed-up shrinks.
* "Legacy algorithm" is this repository's re-implementation of the original algorithm (same API sequence, single thread),
  measured in-process; it tracks the reference CLI's wall time closely (e.g. 776 vs 759 ms), which validates it as a baseline for the ablation.
* Scenario 13b (path that does not exist) is 4 ms because nothing can match; the reference still walks all handles.
* Scenario 14 (stalled native query) is covered by the injected-stall integration test
  (`stall::stalled_query_is_isolated_reported_and_cleaned_up`): the scan returns in bounded time, reports
  `stalled_handles`, a second scan skips the still-stuck handle without a new thread, and after release the full result returns.
  A natural stall could not be reproduced on this OS build (a synchronous named pipe with a pending read does not block `GetFileType`).

## Ablation: which optimization pays

| Configuration (one file, one locking process, ~120k system handles) | p50 ms | p95 ms | CPU ms/scan | handles duplicated |
|---|---|---|---|---|
| legacy (original algorithm, 1 thread) | 832.2 | 838.5 | 686 | 72083 |
| + calibrated File-type filter (1 thread, legacy modules) | 737.9 | 757.2 | 602 | 5491 |
| + GetMappedFileNameW modules (1 thread) | 66.7 | 69.3 | 63 | 5491 |
| + 8 worker threads (= optimized default) | 27.5 | 28.6 | 88 | 5490 |
| optimized without type filter (8 threads) | 44.6 | 47.4 | 210 | 72096 |
| optimized, 4 threads | 31.8 | 32.6 | 71 | 5490 |
| optimized, 2 threads | 43.4 | 43.7 | 65 | 5490 |
| optimized, handles only (no modules) | 19.2 | 19.8 | 46 | 5490 |
| handles only: original (1 thread, query every handle) | 122.9 | 124.0 | 121 | 72113 |
| handles only: type filter, 1 thread | 31.0 | 32.6 | 31 | 5555 |
| handles only: type filter, 4 threads | 19.8 | 20.3 | 34 | 5476 |

Findings (see below for the one that was rejected):

* The module phase of the original (one `CreateFileW` + `NtQueryObject` per loaded module, ~9,000 per scan) is ~85% of its
  time. Asking the target process for the mapped image name (`GetMappedFileNameW`) removes it: 767 -> 68 ms single threaded.
* The calibrated `ObjectTypeIndex` filter cuts handle duplications from ~72,000 to ~5,500 and the handle phase from 123 to 31 ms
  (single thread); without it even 8 threads need 45 ms and 218 ms CPU.
* Threads: 8 workers 27.7 ms (94 ms CPU), 4 workers 32 ms (75 ms CPU), 2 workers 44 ms (67 ms CPU). The default is
  `clamp(cores, 2, 8)`: lowest latency; CPU time rises a little because of the parallel overhead.
* **Rejected optimization: per-scan cache keyed by kernel object address.** It looked faster (23 ms) but returned **no result**:
  for a non-elevated caller Windows reports `Object = 0` for every handle, so the cache collapsed all handles into one key
  (a false negative). The code was removed; the benchmark run is the evidence. Any shortcut must be validated against
  detection coverage, not speed.
* Lazy owner lookup (only for matches) and the hash-per-prefix path index have no visible effect in these scenarios (a handful
  of matches, a few query paths) and are justified by complexity (they remove O(processes) RPC lookups and O(handles x dirs) scans), not by these numbers.

## Other metrics

| Metric | Reference (PowerToys) | This project |
|---|---|---|
| CLI `--help` start (warm p50) | 10.3 ms | 4.2 ms |
| UI window visible after start (cold / warm p50) | 313 / 299 ms | 193 / 190 ms |
| UI idle working set | 142 MB | 98 MB |
| Scan peak working set (CLI/bench) | ~17 MB (legacy re-impl.) | 14-15 MB |
| Handle count before/after 10-30 repeated scans | -- | unchanged (77 -> 77, asserted in `repeated_scans_do_not_leak_handles`) |
| Windows API calls per scan (type filter on) | -- | 5.5k `DuplicateHandle`, 3.3k name queries, 0 type queries (legacy: 72k / 3.3k / 51k) |
| Executables (release, stripped) | n/a | CLI 292 KiB, UI 2.1 MiB, shell DLL 247 KiB, setup 403 KiB |
| Elevated, SeDebug (drive-wide ntdll scan) | 239 processes | 239 processes (inaccessible: 101 -> 8) |
| Explorer invocation overhead | n/a | in-process hand-off = one `CreateFileMapping` + `CreateProcess` (milliseconds), no thread kept in Explorer |

Not measured: allocation counts (no allocator instrumentation was added), Explorer menu latency under a 10k-item selection,
UI frame times.

Reproduce: `cargo build --release` then `python benchmarks/run.py`, `python benchmarks/ablation.py`,
`python benchmarks/ui_startup.py` (the reference columns need PowerToys installed per user). `python benchmarks/report.py
benchmarks/results/run1.json benchmarks/results/run1b.json` renders the table above. Result files are anonymized before they are
written (`benchmarks/scrub.py`): no machine name, user profile or temp paths, so they can be shared as they are.
