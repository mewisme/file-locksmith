//! The scanner: finds the processes that hold files (handles) or have them loaded (modules).

use std::collections::HashMap;
use std::ffi::OsStr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use locksmith_core::cli::ProcessFinder;
use locksmith_core::model::{ProcessResult, ScanReport, ScanStatus, cmp_utf16};
use locksmith_core::path_index::{PathIndex, PathKind};

use crate::handle_table;
use crate::kernel_name::path_to_kernel_name;
use crate::modules;
pub use crate::modules::ModuleStrategy;
use crate::name_query::{self, StallHook};
use crate::process_list;
use crate::user::UserResolver;

/// How candidate handles are selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleStrategy {
    /// Keep only handles whose `ObjectTypeIndex` equals the (run-time calibrated) File type
    /// index; no duplication or type query for the others. Falls back to `QueryEveryHandle`
    /// if calibration fails.
    CalibratedTypeFilter,
    /// Original behavior: duplicate every handle and ask the kernel for its type name.
    QueryEveryHandle,
}

#[derive(Clone, Debug)]
pub struct ScanOptions {
    /// A handle query without progress for this long is considered stalled and skipped.
    pub stall_timeout: Duration,
    /// Worker threads for the handle and module phases (0 = automatic).
    pub threads: usize,
    pub handle_strategy: HandleStrategy,
    pub module_strategy: ModuleStrategy,
    /// Scan loaded modules (the original does).
    pub include_modules: bool,
    /// Reuse the resolved name for handles that share a file object within one scan.
    pub object_cache: bool,
    /// Test hook that can simulate a stalled handle query (see [`StallHook`]).
    #[doc(hidden)]
    pub stall_hook: Option<StallHook>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            stall_timeout: Duration::from_millis(200),
            threads: 0,
            handle_strategy: HandleStrategy::CalibratedTypeFilter,
            module_strategy: ModuleStrategy::MappedName,
            include_modules: true,
            object_cache: false,
            stall_hook: None,
        }
    }
}

impl ScanOptions {
    /// The algorithm of the original implementation, single threaded.
    pub fn legacy() -> Self {
        Self {
            threads: 1,
            handle_strategy: HandleStrategy::QueryEveryHandle,
            module_strategy: ModuleStrategy::LegacyKernelName,
            ..Self::default()
        }
    }

    fn worker_count(&self) -> usize {
        if self.threads != 0 {
            return self.threads;
        }
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 8)
    }
}

/// Timings and counters of one scan (for benchmarks and diagnostics).
#[derive(Clone, Debug, Default)]
pub struct ScanMetrics {
    pub total: Duration,
    pub resolve_paths: Duration,
    pub process_list: Duration,
    pub handle_snapshot: Duration,
    pub handle_resolve: Duration,
    pub modules: Duration,
    pub assemble: Duration,
    pub processes: usize,
    pub system_handles: usize,
    pub file_candidates: usize,
    pub filtered_by_type: bool,
    pub process_opens: u64,
    pub duplicates: u64,
    pub type_queries: u64,
    pub name_queries: u64,
    pub object_cache_hits: u64,
    pub modules_seen: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Scanner {
    pub options: ScanOptions,
}

impl Scanner {
    pub fn new(options: ScanOptions) -> Self {
        Self { options }
    }

    pub fn scan<S: AsRef<str>>(&self, paths: &[S]) -> ScanReport {
        self.scan_with_metrics(paths).0
    }

    pub fn scan_with_metrics<S: AsRef<str>>(&self, paths: &[S]) -> (ScanReport, ScanMetrics) {
        let t_all = Instant::now();
        let mut m = ScanMetrics::default();
        let mut status = ScanStatus::default();
        let threads = self.options.worker_count();

        // 1. Query paths -> kernel names.
        let t = Instant::now();
        let mut index = PathIndex::new();
        for p in paths {
            let p = p.as_ref();
            match path_to_kernel_name(OsStr::new(p)) {
                Some((kernel, is_dir)) => {
                    index.insert(&kernel, p, if is_dir { PathKind::Directory } else { PathKind::File })
                }
                None => status.unresolved_paths += 1,
            }
        }
        m.resolve_paths = t.elapsed();
        if index.is_empty() {
            m.total = t_all.elapsed();
            return (ScanReport { processes: Vec::new(), status }, m);
        }
        let index = Arc::new(index);

        // 2. Processes (before the handle table, so PID reuse can be detected afterwards).
        let t = Instant::now();
        let procs = match process_list::list() {
            Ok(p) => p,
            Err(e) => {
                status.failure = Some(format!("NtQuerySystemInformation(SystemProcessInformation) failed: {e:#010x}"));
                m.total = t_all.elapsed();
                return (ScanReport { processes: Vec::new(), status }, m);
            }
        };
        m.process_list = t.elapsed();
        m.processes = procs.len();

        // 3. Handle table.
        let t = Instant::now();
        let filter = self.options.handle_strategy == HandleStrategy::CalibratedTypeFilter;
        let snap = match handle_table::snapshot(filter) {
            Ok(s) => s,
            Err(e) => {
                status.failure =
                    Some(format!("NtQuerySystemInformation(SystemExtendedHandleInformation) failed: {e:#010x}"));
                m.total = t_all.elapsed();
                return (ScanReport { processes: Vec::new(), status }, m);
            }
        };
        m.handle_snapshot = t.elapsed();
        m.system_handles = snap.total;
        m.file_candidates = snap.files.len();
        m.filtered_by_type = snap.filtered_by_type;

        // 4. Resolve handle names and match.
        let t = Instant::now();
        let start_times: HashMap<u32, u64> = procs.iter().map(|p| (p.pid, p.create_time)).collect();
        let cfg = name_query::Config {
            stall_timeout: self.options.stall_timeout,
            threads,
            query_types: !snap.filtered_by_type,
            object_cache: self.options.object_cache,
            stall_hook: self.options.stall_hook.clone(),
        };
        let outcome = name_query::resolve(snap.files, index.clone(), start_times, &cfg);
        m.handle_resolve = t.elapsed();
        status.stalled_handles = outcome.stalled_handles;
        status.inaccessible_handles = outcome.inaccessible_handles;
        status.inaccessible_processes = outcome.inaccessible_processes;
        m.process_opens = outcome.counters.process_opens.load(Ordering::Relaxed);
        m.duplicates = outcome.counters.duplicates.load(Ordering::Relaxed);
        m.type_queries = outcome.counters.type_queries.load(Ordering::Relaxed);
        m.name_queries = outcome.counters.name_queries.load(Ordering::Relaxed);
        m.object_cache_hits = outcome.counters.object_cache_hits.load(Ordering::Relaxed);
        let mut hits = outcome.hits;

        // 5. Loaded modules.
        if self.options.include_modules {
            let t = Instant::now();
            let mo = modules::scan(&procs, &index, self.options.module_strategy, threads);
            m.modules = t.elapsed();
            m.modules_seen = mo.modules_seen;
            m.process_opens += mo.process_opens;
            status.module_enum_failures = mo.failures;
            hits.extend(mo.hits);
        }

        // 6. Assemble results in process-list order.
        let t = Instant::now();
        hits.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| cmp_utf16(&a.1, &b.1)));
        hits.dedup();
        let mut users = UserResolver::default();
        let mut processes = Vec::new();
        for p in &procs {
            let lo = hits.partition_point(|h| h.0 < p.pid);
            let hi = hits.partition_point(|h| h.0 <= p.pid);
            if lo == hi {
                continue;
            }
            let files: Vec<String> = hits[lo..hi].iter().map(|h| h.1.clone()).collect();
            processes.push(ProcessResult {
                name: p.name.clone(),
                pid: p.pid,
                user: users.user_of(p.pid),
                files,
                start_time: p.create_time,
            });
        }
        m.assemble = t.elapsed();
        m.total = t_all.elapsed();
        (ScanReport { processes, status }, m)
    }
}

impl ProcessFinder for Scanner {
    fn find(&mut self, paths: &[String]) -> Vec<ProcessResult> {
        self.scan(paths).processes
    }
}
