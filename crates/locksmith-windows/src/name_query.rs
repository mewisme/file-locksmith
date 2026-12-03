//! Parallel handle-name resolution with stall isolation.
//!
//! Querying the name of a *foreign* file handle (`GetFileType` / `NtQueryObject`) can block
//! forever (synchronous handle with pending I/O, e.g. a named pipe being read). There is no
//! timeout parameter and no safe way to kill a thread, so:
//!
//! * the query work runs on a small pool of worker threads, each walking a *range* of the
//!   handle list on its own (no per-handle hand-off between threads);
//! * every worker bumps a progress counter per handle; the coordinator (the caller's thread)
//!   watches the counters and, when a worker makes no progress for `stall_timeout`, **abandons**
//!   it: the rest of its range is re-queued, a replacement worker is started, and the stuck
//!   handle is recorded as stalled (reported in `ScanStatus`);
//! * an abandoned worker owns only `Arc`-shared state and its own duplicated handle. If it ever
//!   wakes it closes the handle, unregisters itself and exits without touching results;
//! * the number of simultaneously stuck workers is capped (`MAX_STUCK`), and a handle that is
//!   still being stalled on is not queried again by later scans, so repeated scans cannot leak
//!   unbounded threads. If the cap is hit the affected remainder is reported as incomplete.

use std::collections::HashMap;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use locksmith_core::path_index::{PathIndex, Scratch};
use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, FILETIME, HANDLE};
use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_DISK, GetFileType};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::handle_table::FileHandle;
use crate::kernel_name::{NAME_BUFFER_BYTES, query_object_name};
use crate::nt::{self, UnicodeString};

/// Maximum number of workers allowed to be stuck at the same time (process-wide).
pub const MAX_STUCK: usize = 16;
/// Entries per task, so one huge process is shared between workers.
const CHUNK: usize = 2048;
const IDLE: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct StuckKey {
    pid: u32,
    handle: usize,
    object: usize,
}

static STUCK: Mutex<Vec<StuckKey>> = Mutex::new(Vec::new());
static STUCK_LEN: AtomicUsize = AtomicUsize::new(0);

fn stuck_lock() -> std::sync::MutexGuard<'static, Vec<StuckKey>> {
    STUCK.lock().unwrap_or_else(|e| e.into_inner())
}
fn is_stuck(k: &StuckKey) -> bool {
    STUCK_LEN.load(Ordering::Relaxed) != 0 && stuck_lock().contains(k)
}
fn mark_stuck(k: StuckKey) {
    let mut g = stuck_lock();
    if !g.contains(&k) {
        g.push(k);
    }
    STUCK_LEN.store(g.len(), Ordering::Relaxed);
}
fn clear_stuck(k: &StuckKey) {
    let mut g = stuck_lock();
    g.retain(|x| x != k);
    STUCK_LEN.store(g.len(), Ordering::Relaxed);
}
/// Number of workers currently known to be stuck (process-wide).
pub fn stuck_count() -> usize {
    STUCK_LEN.load(Ordering::Relaxed)
}

#[derive(Clone, Copy, Debug)]
struct Task {
    start: usize,
    end: usize,
}

#[derive(Default)]
struct WorkerState {
    seq: AtomicU64,
    cur: AtomicUsize,
    task_end: AtomicUsize,
    abandoned: AtomicBool,
    /// Set by whoever releases this worker's slot in `Shared::active` first (the worker when it
    /// exits, or the coordinator when it abandons the worker).
    released: AtomicBool,
}

/// Counters for benchmarking / diagnostics.
#[derive(Default)]
pub struct Counters {
    pub process_opens: AtomicU64,
    pub duplicates: AtomicU64,
    pub type_queries: AtomicU64,
    pub file_type_calls: AtomicU64,
    pub name_queries: AtomicU64,
    pub object_cache_hits: AtomicU64,
}

pub struct Config {
    pub stall_timeout: Duration,
    pub threads: usize,
    /// Legacy mode: handles were not pre-filtered, so ask the kernel for each object's type.
    pub query_types: bool,
    /// Skip name queries for file objects already resolved in this scan.
    pub object_cache: bool,
    /// Test hook run just before the (potentially blocking) per-handle query.
    pub stall_hook: Option<StallHook>,
}

/// Called with `(pid, handle value)` right before a handle is queried. Used by tests to
/// simulate a query that never returns; production code leaves it unset.
#[derive(Clone)]
pub struct StallHook(pub Arc<dyn Fn(u32, usize) + Send + Sync>);

impl std::fmt::Debug for StallHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StallHook(..)")
    }
}

struct Shared {
    files: Vec<FileHandle>,
    index: Arc<PathIndex>,
    /// Creation time per pid from the process list, used to detect PID reuse.
    start_times: HashMap<u32, u64>,
    queue: Mutex<Vec<Task>>,
    hits: Mutex<Vec<(u32, String)>>,
    /// object address -> matched display (None = known non-match), per scan.
    objects: Mutex<HashMap<usize, Option<String>>>,
    active: AtomicUsize,
    done: (Mutex<()>, Condvar),
    stalled: AtomicU32,
    inaccessible_pids: Mutex<std::collections::HashSet<u32>>,
    inaccessible_handles: AtomicU32,
    counters: Counters,
    query_types: bool,
    object_cache: bool,
    stall_hook: Option<StallHook>,
}

pub struct Outcome {
    pub hits: Vec<(u32, String)>,
    pub stalled_handles: u32,
    pub inaccessible_processes: u32,
    pub inaccessible_handles: u32,
    pub counters: Counters,
}

struct WorkerGuard {
    shared: Arc<Shared>,
    state: Arc<WorkerState>,
}
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        release_slot(&self.shared, &self.state);
    }
}

fn release_slot(shared: &Shared, state: &WorkerState) {
    if !state.released.swap(true, Ordering::AcqRel) && shared.active.fetch_sub(1, Ordering::AcqRel) == 1 {
        let _g = shared.done.0.lock();
        shared.done.1.notify_all();
    }
}

fn filetime(ft: &FILETIME) -> u64 {
    (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64
}

/// Opens `pid` for handle duplication. Returns `None` if the process cannot be opened, is gone,
/// or is not the process instance the process list described (PID reuse).
fn open_process_checked(shared: &Shared, pid: u32) -> Result<OwnedHandle, bool> {
    shared.counters.process_opens.fetch_add(1, Ordering::Relaxed);
    // SAFETY: plain value arguments.
    let mut h = unsafe { OpenProcess(PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        // Retry with duplication right only; identity can then not be verified.
        // SAFETY: plain value arguments.
        h = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, pid) };
        if h.is_null() {
            return Err(false);
        }
        // SAFETY: valid handle we own.
        return Ok(unsafe { OwnedHandle::from_raw_handle(h) });
    }
    // SAFETY: valid handle we own.
    let owned = unsafe { OwnedHandle::from_raw_handle(h) };
    if let Some(&expected) = shared.start_times.get(&pid) {
        let (mut c, mut e, mut k, mut u) = (zero_ft(), zero_ft(), zero_ft(), zero_ft());
        // SAFETY: valid process handle with QUERY_LIMITED rights, valid out pointers.
        let ok = unsafe { GetProcessTimes(owned.as_raw_handle(), &mut c, &mut e, &mut k, &mut u) } != 0;
        if ok && expected != 0 && filetime(&c) != expected {
            return Err(true); // a different process now owns this pid
        }
    }
    Ok(owned)
}

fn zero_ft() -> FILETIME {
    FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }
}

/// Spawns one worker thread. Returns its state, or `None` if the thread could not start.
fn spawn_worker(shared: &Arc<Shared>) -> Option<Arc<WorkerState>> {
    let state = Arc::new(WorkerState { cur: AtomicUsize::new(IDLE), ..Default::default() });
    shared.active.fetch_add(1, Ordering::AcqRel);
    let (sh, st) = (shared.clone(), state.clone());
    let spawned =
        std::thread::Builder::new().name("locksmith-handle-worker".into()).stack_size(256 * 1024).spawn(move || {
            let _guard = WorkerGuard { shared: sh.clone(), state: st.clone() };
            worker_main(&sh, &st);
        });
    match spawned {
        Ok(_) => Some(state),
        Err(_) => {
            shared.active.fetch_sub(1, Ordering::AcqRel);
            None
        }
    }
}

fn worker_main(shared: &Shared, state: &WorkerState) {
    let mut name_buf = nt::AlignedBuf::new(NAME_BUFFER_BYTES);
    let mut type_buf = nt::AlignedBuf::new(4096);
    let mut scratch = Scratch::default();

    'tasks: loop {
        if state.abandoned.load(Ordering::Acquire) {
            return;
        }
        let task = shared.queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let Some(task) = task else { return };
        state.task_end.store(task.end, Ordering::Release);
        let pid = shared.files[task.start].pid;

        let process = match open_process_checked(shared, pid) {
            Ok(p) => p,
            Err(_) => {
                // Not accessible (or a different instance): skip its handles. Count each
                // distinct process once per task chunk.
                shared.inaccessible_pids.lock().unwrap_or_else(|e| e.into_inner()).insert(pid);
                shared.inaccessible_handles.fetch_add((task.end - task.start) as u32, Ordering::Relaxed);
                continue 'tasks;
            }
        };

        for i in task.start..task.end {
            state.cur.store(i, Ordering::Release);
            state.seq.fetch_add(1, Ordering::Release);
            if state.abandoned.load(Ordering::Acquire) {
                return;
            }
            let fh = shared.files[i];
            let key = StuckKey { pid: fh.pid, handle: fh.handle, object: fh.object };
            if is_stuck(&key) {
                shared.stalled.fetch_add(1, Ordering::Relaxed);
                continue;
            }

            if shared.object_cache
                && let Some(cached) = shared.objects.lock().unwrap_or_else(|e| e.into_inner()).get(&fh.object).cloned()
            {
                shared.counters.object_cache_hits.fetch_add(1, Ordering::Relaxed);
                if let Some(path) = cached {
                    shared.hits.lock().unwrap_or_else(|e| e.into_inner()).push((fh.pid, path));
                }
                continue;
            }

            let mut dup: HANDLE = std::ptr::null_mut();
            shared.counters.duplicates.fetch_add(1, Ordering::Relaxed);
            // SAFETY: valid process handle with PROCESS_DUP_HANDLE; out pointer is valid.
            let ok = unsafe {
                DuplicateHandle(
                    process.as_raw_handle(),
                    fh.handle as HANDLE,
                    GetCurrentProcess(),
                    &mut dup,
                    0,
                    0,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            if ok == 0 {
                continue; // closed since the snapshot, or not duplicable
            }
            // SAFETY: `dup` is a valid handle in this process that we own.
            let dup = unsafe { OwnedHandle::from_raw_handle(dup) };

            if shared.query_types && !is_file_type(&dup, &mut type_buf, &shared.counters) {
                continue;
            }

            // --- may block indefinitely; the coordinator abandons us if it does ---
            if let Some(hook) = &shared.stall_hook {
                (hook.0)(fh.pid, fh.handle);
            }
            shared.counters.file_type_calls.fetch_add(1, Ordering::Relaxed);
            // SAFETY: valid handle.
            let is_disk = unsafe { GetFileType(dup.as_raw_handle()) } == FILE_TYPE_DISK;
            let mut result: Option<Option<String>> = None;
            if is_disk {
                shared.counters.name_queries.fetch_add(1, Ordering::Relaxed);
                // SAFETY: valid duplicated handle; the call may stall, which this worker's
                // abandonment protocol tolerates.
                if let Some(name) = unsafe { query_object_name(dup.as_raw_handle(), &mut name_buf) } {
                    result = Some(shared.index.lookup(name, &mut scratch).map(|m| {
                        let mut s = String::with_capacity(m.display.len() + m.remainder.len());
                        s.push_str(m.display);
                        if !m.remainder.is_empty() {
                            s.push_str(&String::from_utf16_lossy(m.remainder));
                        }
                        s
                    }));
                }
            }
            // --- query returned ---

            if state.abandoned.load(Ordering::Acquire) {
                // We were declared stuck and replaced; our range was re-queued after `cur`.
                clear_stuck(&key);
                if let Some(Some(path)) = result {
                    shared.hits.lock().unwrap_or_else(|e| e.into_inner()).push((fh.pid, path));
                }
                return; // `dup` and `process` close here
            }
            drop(dup);

            if let Some(r) = result {
                if shared.object_cache {
                    shared.objects.lock().unwrap_or_else(|e| e.into_inner()).insert(fh.object, r.clone());
                }
                if let Some(path) = r {
                    shared.hits.lock().unwrap_or_else(|e| e.into_inner()).push((fh.pid, path));
                }
            }
        }
        state.cur.store(IDLE, Ordering::Release);
    }
}

/// Legacy per-handle type check (what the original does for every handle).
fn is_file_type(h: &OwnedHandle, buf: &mut nt::AlignedBuf, counters: &Counters) -> bool {
    counters.type_queries.fetch_add(1, Ordering::Relaxed);
    let mut ret = 0u32;
    // SAFETY: valid handle, writable aligned buffer.
    let status = unsafe {
        nt::NtQueryObject(
            h.as_raw_handle(),
            nt::OBJECT_TYPE_INFORMATION_CLASS,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut ret,
        )
    };
    if !nt::nt_success(status) {
        return false;
    }
    // SAFETY: success: the buffer starts with a UNICODE_STRING pointing into it.
    let us = unsafe { *(buf.as_ptr() as *const UnicodeString) };
    let base = buf.as_ptr() as usize;
    let p = us.buffer as usize;
    if p < base || p + us.length as usize > base + buf.len() || !p.is_multiple_of(2) {
        return false;
    }
    // SAFETY: range verified.
    let name = unsafe { us.as_slice() };
    name.iter().copied().eq("File".encode_utf16())
}

/// Resolves every candidate handle against `index`. Blocks until done.
pub fn resolve(files: Vec<FileHandle>, index: Arc<PathIndex>, start_times: HashMap<u32, u64>, cfg: &Config) -> Outcome {
    // Chunk per pid.
    let mut tasks = Vec::new();
    let mut i = 0;
    while i < files.len() {
        let pid = files[i].pid;
        let mut j = i;
        while j < files.len() && files[j].pid == pid {
            j += 1;
        }
        let mut s = i;
        while s < j {
            let e = (s + CHUNK).min(j);
            tasks.push(Task { start: s, end: e });
            s = e;
        }
        i = j;
    }
    // Largest first is not needed; pop() takes from the end, keep pid order.
    tasks.reverse();
    let task_count = tasks.len();

    let shared = Arc::new(Shared {
        files,
        index,
        start_times,
        queue: Mutex::new(tasks),
        hits: Mutex::new(Vec::new()),
        objects: Mutex::new(HashMap::new()),
        active: AtomicUsize::new(0),
        done: (Mutex::new(()), Condvar::new()),
        stalled: AtomicU32::new(0),
        inaccessible_pids: Mutex::new(Default::default()),
        inaccessible_handles: AtomicU32::new(0),
        counters: Counters::default(),
        query_types: cfg.query_types,
        object_cache: cfg.object_cache,
        stall_hook: cfg.stall_hook.clone(),
    });

    let nthreads = cfg.threads.max(1).min(task_count.max(1));
    let mut workers: Vec<(Arc<WorkerState>, u64, Instant)> = Vec::new();
    for _ in 0..nthreads {
        if let Some(w) = spawn_worker(&shared) {
            workers.push((w, 0, Instant::now()));
        }
    }
    let mut abandoned_leftover = 0u32;

    if workers.is_empty() && task_count > 0 {
        // Could not start any thread: report everything as unexamined.
        abandoned_leftover = shared.queue.lock().map(|q| q.iter().map(|t| (t.end - t.start) as u32).sum()).unwrap_or(0);
    }

    let tick = (cfg.stall_timeout / 4).clamp(Duration::from_millis(5), Duration::from_millis(50));
    loop {
        if shared.active.load(Ordering::Acquire) == 0 {
            break;
        }
        {
            let g = shared.done.0.lock().unwrap_or_else(|e| e.into_inner());
            if shared.active.load(Ordering::Acquire) == 0 {
                break;
            }
            let _ = shared.done.1.wait_timeout(g, tick);
        }
        let now = Instant::now();
        let mut k = 0;
        while k < workers.len() {
            let (w, last_seq, last_change) = &mut workers[k];
            let cur = w.cur.load(Ordering::Acquire);
            let seq = w.seq.load(Ordering::Acquire);
            if seq != *last_seq || cur == IDLE {
                *last_seq = seq;
                *last_change = now;
                k += 1;
                continue;
            }
            if now.duration_since(*last_change) < cfg.stall_timeout {
                k += 1;
                continue;
            }
            // Stalled on entry `cur`.
            w.abandoned.store(true, Ordering::Release);
            release_slot(&shared, w);
            let end = w.task_end.load(Ordering::Acquire);
            if cur < shared.files.len() {
                let f = shared.files[cur];
                mark_stuck(StuckKey { pid: f.pid, handle: f.handle, object: f.object });
            }
            shared.stalled.fetch_add(1, Ordering::Relaxed);
            let rest = Task { start: cur + 1, end };
            let has_rest = rest.start < rest.end;
            if has_rest {
                shared.queue.lock().unwrap_or_else(|e| e.into_inner()).push(rest);
            }
            workers.swap_remove(k);
            // Replace the worker unless too many are stuck.
            let mut replaced = false;
            if stuck_count() < MAX_STUCK
                && let Some(nw) = spawn_worker(&shared)
            {
                workers.push((nw, 0, Instant::now()));
                replaced = true;
            }
            if !replaced && workers.is_empty() {
                // Nobody left to drain the queue.
                let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                abandoned_leftover += q.iter().map(|t| (t.end - t.start) as u32).sum::<u32>();
                q.clear();
            }
        }
    }

    let hits = std::mem::take(&mut *shared.hits.lock().unwrap_or_else(|e| e.into_inner()));
    let c = &shared.counters;
    let counters = Counters {
        process_opens: AtomicU64::new(c.process_opens.load(Ordering::Relaxed)),
        duplicates: AtomicU64::new(c.duplicates.load(Ordering::Relaxed)),
        type_queries: AtomicU64::new(c.type_queries.load(Ordering::Relaxed)),
        file_type_calls: AtomicU64::new(c.file_type_calls.load(Ordering::Relaxed)),
        name_queries: AtomicU64::new(c.name_queries.load(Ordering::Relaxed)),
        object_cache_hits: AtomicU64::new(c.object_cache_hits.load(Ordering::Relaxed)),
    };
    Outcome {
        hits,
        stalled_handles: shared.stalled.load(Ordering::Relaxed) + abandoned_leftover,
        inaccessible_processes: shared.inaccessible_pids.lock().map(|s| s.len() as u32).unwrap_or(0),
        inaccessible_handles: shared.inaccessible_handles.load(Ordering::Relaxed),
        counters,
    }
}
