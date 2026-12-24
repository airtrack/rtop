//! Per-process macOS network telemetry via Apple's `NetworkStatistics.framework`.
//!
//! This is the same zero-`sudo` mechanism used by macOS Activity Monitor and `nettop`
//! to track cumulative TCP/UDP received/sent bytes and packets per PID.

use std::collections::{HashMap, HashSet};

use crate::model::{SocketProto, SocketState};

/// Cumulative TCP/UDP network byte and packet counters for one process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessNetCounters {
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub rx_packets: u64,
    pub tx_packets: u64,
}

impl ProcessNetCounters {
    pub fn add_assign(&mut self, other: Self) {
        self.rx_bytes = self.rx_bytes.saturating_add(other.rx_bytes);
        self.tx_bytes = self.tx_bytes.saturating_add(other.tx_bytes);
        self.rx_packets = self.rx_packets.saturating_add(other.rx_packets);
        self.tx_packets = self.tx_packets.saturating_add(other.tx_packets);
    }
}

/// Active TCP/UDP socket snapshot reported by `NetworkStatistics.framework`.
#[derive(Debug, Clone)]
pub struct NStatSocketEntry {
    pub pid: u32,
    pub process_name: String,
    pub proto: SocketProto,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: SocketState,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

#[derive(Debug, Clone)]
struct SocketDescriptor {
    process_name: String,
    proto: SocketProto,
    local_addr: String,
    local_port: u16,
    remote_addr: String,
    remote_port: u16,
    state: SocketState,
}

#[derive(Default)]
struct SourceEntry {
    pid: Option<u32>,
    counts: ProcessNetCounters,
    desc: Option<SocketDescriptor>,
}

#[derive(Default)]
struct NetStatsState {
    /// Active TCP/UDP sources keyed by opaque `NStatSourceRef` pointer value.
    active: HashMap<usize, SourceEntry>,
    /// Cumulative counters preserved when sockets close while the owning process is alive.
    closed_by_pid: HashMap<u32, ProcessNetCounters>,
}

impl NetStatsState {
    fn aggregate_and_prune(
        &mut self,
        live_pids: &HashSet<u32>,
    ) -> HashMap<u32, ProcessNetCounters> {
        self.closed_by_pid.retain(|pid, _| live_pids.contains(pid));
        let mut totals = self.closed_by_pid.clone();
        for entry in self.active.values() {
            if let Some(pid) = entry.pid
                && live_pids.contains(&pid)
            {
                totals.entry(pid).or_default().add_assign(entry.counts);
            }
        }
        totals
    }

    fn active_sockets(&self, live_pids: &HashSet<u32>) -> Vec<NStatSocketEntry> {
        let mut out = Vec::new();
        for entry in self.active.values() {
            let Some(pid) = entry.pid else {
                continue;
            };
            if !live_pids.contains(&pid) {
                continue;
            }
            let Some(desc) = &entry.desc else {
                continue;
            };
            if desc.local_port == 0 && desc.remote_port == 0 {
                continue;
            }
            out.push(NStatSocketEntry {
                pid,
                process_name: desc.process_name.clone(),
                proto: desc.proto,
                local_addr: desc.local_addr.clone(),
                local_port: desc.local_port,
                remote_addr: desc.remote_addr.clone(),
                remote_port: desc.remote_port,
                state: desc.state,
                rx_bytes: entry.counts.rx_bytes,
                tx_bytes: entry.counts.tx_bytes,
            });
        }
        out
    }

    fn remove_source(&mut self, key: usize) {
        if let Some(entry) = self.active.remove(&key)
            && let Some(pid) = entry.pid
        {
            self.closed_by_pid
                .entry(pid)
                .or_default()
                .add_assign(entry.counts);
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::collections::{HashMap, HashSet};
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::mem::{size_of, transmute_copy};
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use block2::RcBlock;

    use super::{NStatSocketEntry, NetStatsState, ProcessNetCounters, SocketDescriptor};
    use crate::model::{SocketProto, SocketState};

    type CFAllocatorRef = *const c_void;
    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFDataRef = *const c_void;
    type CFNumberRef = *const c_void;
    type DispatchQueueT = *mut c_void;
    type DispatchSemaphoreT = *mut c_void;
    type NStatManagerRef = *mut c_void;
    type NStatSourceRef = *mut c_void;

    const K_CF_NUMBER_SINT64_TYPE: c_int = 4;
    const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
    const DISPATCH_TIME_NOW: u64 = 0;
    const QUERY_TIMEOUT_NS: i64 = 150_000_000;

    type FnNStatManagerCreate =
        unsafe extern "C" fn(CFAllocatorRef, DispatchQueueT, *const c_void) -> NStatManagerRef;
    type FnNStatManagerDestroy = unsafe extern "C" fn(NStatManagerRef);
    type FnNStatManagerAddAll = unsafe extern "C" fn(NStatManagerRef) -> c_int;
    type FnNStatManagerQueryAll = unsafe extern "C" fn(NStatManagerRef, *const c_void) -> c_int;
    type FnNStatSourceSetBlock = unsafe extern "C" fn(NStatSourceRef, *const c_void);
    type FnNStatSourceQuery = unsafe extern "C" fn(NStatSourceRef);

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFAllocatorDefault: CFAllocatorRef;
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFDataGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFDataGetLength(the_data: CFDataRef) -> isize;
        fn CFDataGetBytePtr(the_data: CFDataRef) -> *const u8;
        fn CFNumberGetValue(number: CFNumberRef, the_type: c_int, value_ptr: *mut c_void) -> u8;
        fn CFDictionaryGetValue(dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
    }

    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> DispatchQueueT;
        fn dispatch_release(object: *mut c_void);
        fn dispatch_semaphore_create(value: isize) -> DispatchSemaphoreT;
        fn dispatch_semaphore_signal(dsema: DispatchSemaphoreT) -> isize;
        fn dispatch_semaphore_wait(dsema: DispatchSemaphoreT, timeout: u64) -> isize;
        fn dispatch_time(when: u64, delta: i64) -> u64;
    }

    #[derive(Clone, Copy)]
    struct Keys {
        pid: usize,
        rx_bytes: usize,
        tx_bytes: usize,
        rx_packets: usize,
        tx_packets: usize,
        process_name: Option<usize>,
        provider: Option<usize>,
        local: Option<usize>,
        remote: Option<usize>,
        tcp_state: Option<usize>,
    }

    struct NStatFns {
        destroy: FnNStatManagerDestroy,
        query_all_desc: Option<FnNStatManagerQueryAll>,
        query_all: FnNStatManagerQueryAll,
        set_desc: FnNStatSourceSetBlock,
        set_counts: FnNStatSourceSetBlock,
        set_removed: Option<FnNStatSourceSetBlock>,
        source_query_desc: Option<FnNStatSourceQuery>,
        keys: Keys,
    }

    // All pointers inside `NStatFns` point to process-lifetime dynamic framework symbols.
    unsafe impl Send for NStatFns {}
    unsafe impl Sync for NStatFns {}

    pub struct ProcessNetMonitor {
        mgr: NStatManagerRef,
        queue: DispatchQueueT,
        fns: Arc<NStatFns>,
        state: Arc<Mutex<NetStatsState>>,
        queried_initial_desc: AtomicBool,
    }

    // Owned by the single background collector thread.
    unsafe impl Send for ProcessNetMonitor {}

    impl ProcessNetMonitor {
        pub fn new() -> Option<Self> {
            let path =
                c"/System/Library/PrivateFrameworks/NetworkStatistics.framework/NetworkStatistics";
            let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY) };
            if handle.is_null() {
                return None;
            }

            let create: FnNStatManagerCreate = unsafe { load_sym(handle, c"NStatManagerCreate")? };
            let destroy: FnNStatManagerDestroy =
                unsafe { load_sym(handle, c"NStatManagerDestroy")? };
            let add_tcp: FnNStatManagerAddAll =
                unsafe { load_sym(handle, c"NStatManagerAddAllTCP")? };
            let add_udp: FnNStatManagerAddAll =
                unsafe { load_sym(handle, c"NStatManagerAddAllUDP")? };
            let query_all: FnNStatManagerQueryAll =
                unsafe { load_sym(handle, c"NStatManagerQueryAllSources")? };
            let query_all_desc: Option<FnNStatManagerQueryAll> =
                unsafe { load_sym(handle, c"NStatManagerQueryAllSourcesDescriptions") };
            let set_desc: FnNStatSourceSetBlock =
                unsafe { load_sym(handle, c"NStatSourceSetDescriptionBlock")? };
            let set_counts: FnNStatSourceSetBlock =
                unsafe { load_sym(handle, c"NStatSourceSetCountsBlock")? };
            let set_removed: Option<FnNStatSourceSetBlock> =
                unsafe { load_sym(handle, c"NStatSourceSetRemovedBlock") };
            let source_query_desc: Option<FnNStatSourceQuery> =
                unsafe { load_sym(handle, c"NStatSourceQueryDescription") };

            let keys = Keys {
                pid: unsafe { load_cf_key(handle, c"kNStatSrcKeyPID")? },
                rx_bytes: unsafe { load_cf_key(handle, c"kNStatSrcKeyRxBytes")? },
                tx_bytes: unsafe { load_cf_key(handle, c"kNStatSrcKeyTxBytes")? },
                rx_packets: unsafe { load_cf_key(handle, c"kNStatSrcKeyRxPackets")? },
                tx_packets: unsafe { load_cf_key(handle, c"kNStatSrcKeyTxPackets")? },
                process_name: unsafe { load_cf_key(handle, c"kNStatSrcKeyProcessName") },
                provider: unsafe { load_cf_key(handle, c"kNStatSrcKeyProvider") },
                local: unsafe { load_cf_key(handle, c"kNStatSrcKeyLocal") },
                remote: unsafe { load_cf_key(handle, c"kNStatSrcKeyRemote") },
                tcp_state: unsafe { load_cf_key(handle, c"kNStatSrcKeyTCPState") },
            };

            let fns = Arc::new(NStatFns {
                destroy,
                query_all_desc,
                query_all,
                set_desc,
                set_counts,
                set_removed,
                source_query_desc,
                keys,
            });
            let state = Arc::new(Mutex::new(NetStatsState::default()));
            let queue = unsafe { dispatch_queue_create(c"rtop.netstats".as_ptr(), null()) };
            if queue.is_null() {
                return None;
            }

            let add_fns = Arc::clone(&fns);
            let add_state = Arc::clone(&state);
            let add_block = RcBlock::new(move |src: NStatSourceRef, _arg: *mut c_void| {
                if src.is_null() {
                    return;
                }
                let src_key = src as usize;
                if let Ok(mut guard) = add_state.lock() {
                    guard.active.entry(src_key).or_default();
                }

                let desc_state = Arc::clone(&add_state);
                let desc_keys = add_fns.keys;
                let desc_block = RcBlock::new(move |dict: CFDictionaryRef| {
                    if dict.is_null() {
                        return;
                    }
                    let pid = unsafe { dict_u64(dict, desc_keys.pid) }
                        .and_then(|v| u32::try_from(v).ok())
                        .filter(|&v| v > 0);
                    let maybe_counts = unsafe { read_counts(dict, desc_keys) };
                    let maybe_desc = unsafe { read_socket_descriptor(dict, desc_keys) };
                    if let Ok(mut guard) = desc_state.lock() {
                        let entry = guard.active.entry(src_key).or_default();
                        if let Some(p) = pid {
                            entry.pid = Some(p);
                        }
                        if let Some(c) = maybe_counts {
                            entry.counts = c;
                        }
                        if let Some(d) = maybe_desc {
                            entry.desc = Some(d);
                        }
                    }
                });
                unsafe {
                    (add_fns.set_desc)(src, RcBlock::as_ptr(&desc_block).cast::<c_void>());
                }

                let counts_state = Arc::clone(&add_state);
                let counts_keys = add_fns.keys;
                let counts_block = RcBlock::new(move |dict: CFDictionaryRef| {
                    if dict.is_null() {
                        return;
                    }
                    if let Some(counts) = unsafe { read_counts(dict, counts_keys) }
                        && let Ok(mut guard) = counts_state.lock()
                    {
                        let entry = guard.active.entry(src_key).or_default();
                        entry.counts = counts;
                    }
                });
                unsafe {
                    (add_fns.set_counts)(src, RcBlock::as_ptr(&counts_block).cast::<c_void>());
                }

                if let Some(set_removed) = add_fns.set_removed {
                    let rem_state = Arc::clone(&add_state);
                    let rem_block = RcBlock::new(move || {
                        if let Ok(mut guard) = rem_state.lock() {
                            guard.remove_source(src_key);
                        }
                    });
                    unsafe {
                        set_removed(src, RcBlock::as_ptr(&rem_block).cast::<c_void>());
                    }
                }

                if let Some(query_desc) = add_fns.source_query_desc {
                    unsafe {
                        query_desc(src);
                    }
                }
            });

            let mgr = unsafe {
                create(
                    kCFAllocatorDefault,
                    queue,
                    RcBlock::as_ptr(&add_block).cast::<c_void>(),
                )
            };
            if mgr.is_null() {
                unsafe {
                    dispatch_release(queue);
                }
                return None;
            }

            unsafe {
                let _ = add_tcp(mgr);
                let _ = add_udp(mgr);
            }

            Some(Self {
                mgr,
                queue,
                fns,
                state,
                queried_initial_desc: AtomicBool::new(false),
            })
        }

        /// Queries current TCP/UDP counts and returns cumulative per-PID network totals.
        pub fn sample(&self, live_pids: &HashSet<u32>) -> HashMap<u32, ProcessNetCounters> {
            if !self.queried_initial_desc.swap(true, Ordering::Relaxed)
                && let Some(query_desc) = self.fns.query_all_desc
            {
                run_query(self.mgr, query_desc);
            }
            run_query(self.mgr, self.fns.query_all);

            self.state
                .lock()
                .map(|mut guard| guard.aggregate_and_prune(live_pids))
                .unwrap_or_default()
        }

        /// Returns active TCP/UDP sockets known to `NetworkStatistics` (including system daemons).
        pub fn sample_sockets(&self, live_pids: &HashSet<u32>) -> Vec<NStatSocketEntry> {
            if let Some(query_desc) = self.fns.query_all_desc {
                run_query(self.mgr, query_desc);
            }
            self.state
                .lock()
                .map(|guard| guard.active_sockets(live_pids))
                .unwrap_or_default()
        }
    }

    impl Drop for ProcessNetMonitor {
        fn drop(&mut self) {
            unsafe {
                if !self.mgr.is_null() {
                    (self.fns.destroy)(self.mgr);
                    self.mgr = null_mut();
                }
                if !self.queue.is_null() {
                    dispatch_release(self.queue);
                    self.queue = null_mut();
                }
            }
        }
    }

    fn run_query(mgr: NStatManagerRef, query_fn: FnNStatManagerQueryAll) {
        let sem = unsafe { dispatch_semaphore_create(0) };
        if sem.is_null() {
            return;
        }
        let sem_addr = sem as usize;
        let done = RcBlock::new(move || unsafe {
            let _ = dispatch_semaphore_signal(sem_addr as DispatchSemaphoreT);
        });
        unsafe {
            let _ = query_fn(mgr, RcBlock::as_ptr(&done).cast::<c_void>());
            let timeout = dispatch_time(DISPATCH_TIME_NOW, QUERY_TIMEOUT_NS);
            let _ = dispatch_semaphore_wait(sem, timeout);
            dispatch_release(sem);
        }
    }

    unsafe fn load_sym<T: Copy>(handle: *mut c_void, name: &CStr) -> Option<T> {
        debug_assert_eq!(size_of::<T>(), size_of::<*mut c_void>());
        let ptr = unsafe { libc::dlsym(handle, name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        Some(unsafe { transmute_copy::<*mut c_void, T>(&ptr) })
    }

    unsafe fn load_cf_key(handle: *mut c_void, name: &CStr) -> Option<usize> {
        let sym = unsafe { libc::dlsym(handle, name.as_ptr()) }.cast::<CFStringRef>();
        if sym.is_null() {
            return None;
        }
        let key = unsafe { *sym };
        if key.is_null() {
            None
        } else {
            Some(key as usize)
        }
    }

    unsafe fn dict_u64(dict: CFDictionaryRef, key: usize) -> Option<u64> {
        let val = unsafe { CFDictionaryGetValue(dict, key as *const c_void) };
        if val.is_null() {
            return None;
        }
        if unsafe { CFGetTypeID(val) != CFNumberGetTypeID() } {
            return None;
        }
        let mut out: i64 = 0;
        let ok = unsafe {
            CFNumberGetValue(
                val,
                K_CF_NUMBER_SINT64_TYPE,
                (&mut out as *mut i64).cast::<c_void>(),
            )
        };
        if ok != 0 && out >= 0 {
            Some(out as u64)
        } else {
            None
        }
    }

    unsafe fn dict_string(dict: CFDictionaryRef, key: Option<usize>) -> Option<String> {
        let key = key?;
        let val = unsafe { CFDictionaryGetValue(dict, key as *const c_void) };
        if val.is_null() || unsafe { CFGetTypeID(val) != CFStringGetTypeID() } {
            return None;
        }
        let mut buf = [0 as c_char; 256];
        let ok = unsafe {
            CFStringGetCString(
                val,
                buf.as_mut_ptr(),
                buf.len() as isize,
                K_CF_STRING_ENCODING_UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        let text = unsafe { CStr::from_ptr(buf.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        if text.is_empty() { None } else { Some(text) }
    }

    unsafe fn dict_sockaddr(
        dict: CFDictionaryRef,
        key: Option<usize>,
    ) -> Option<(bool, String, u16)> {
        let key = key?;
        let val = unsafe { CFDictionaryGetValue(dict, key as *const c_void) };
        if val.is_null() || unsafe { CFGetTypeID(val) != CFDataGetTypeID() } {
            return None;
        }
        let len = unsafe { CFDataGetLength(val) };
        if len < 16 {
            return None;
        }
        let ptr = unsafe { CFDataGetBytePtr(val) };
        if ptr.is_null() {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
        let family = i32::from(bytes[1]);
        if family == libc::AF_INET && bytes.len() >= 16 {
            let port = u16::from_be_bytes([bytes[2], bytes[3]]);
            let addr = Ipv4Addr::new(bytes[4], bytes[5], bytes[6], bytes[7]);
            let ip = if addr.is_unspecified() {
                "*".to_string()
            } else {
                addr.to_string()
            };
            Some((false, ip, port))
        } else if family == libc::AF_INET6 && bytes.len() >= 28 {
            let port = u16::from_be_bytes([bytes[2], bytes[3]]);
            let raw: [u8; 16] = bytes[8..24].try_into().ok()?;
            let addr = Ipv6Addr::from(raw);
            let ip = if addr.is_unspecified() {
                "*".to_string()
            } else {
                addr.to_string()
            };
            Some((true, ip, port))
        } else {
            None
        }
    }

    unsafe fn read_socket_descriptor(
        dict: CFDictionaryRef,
        keys: Keys,
    ) -> Option<SocketDescriptor> {
        let provider = unsafe { dict_string(dict, keys.provider) }?;
        let is_tcp = provider.eq_ignore_ascii_case("TCP");
        let is_udp = provider.eq_ignore_ascii_case("UDP");
        if !is_tcp && !is_udp {
            return None;
        }
        let local = unsafe { dict_sockaddr(dict, keys.local) };
        let remote = unsafe { dict_sockaddr(dict, keys.remote) };
        let is_v6 = local
            .as_ref()
            .map(|(v6, _, _)| *v6)
            .or_else(|| remote.as_ref().map(|(v6, _, _)| *v6))
            .unwrap_or(false);
        let proto = match (is_tcp, is_v6) {
            (true, false) => SocketProto::Tcp4,
            (true, true) => SocketProto::Tcp6,
            (false, false) => SocketProto::Udp4,
            (false, true) => SocketProto::Udp6,
        };
        let (local_addr, local_port) = local
            .map(|(_, ip, port)| (ip, port))
            .unwrap_or_else(|| ("*".to_string(), 0));
        let (remote_addr, remote_port) = remote
            .map(|(_, ip, port)| (ip, port))
            .unwrap_or_else(|| ("*".to_string(), 0));
        let state = if is_tcp {
            unsafe { dict_string(dict, keys.tcp_state) }
                .map(|s| SocketState::from_nstat_label(&s))
                .unwrap_or(SocketState::Bound)
        } else {
            SocketState::Bound
        };
        let process_name = unsafe { dict_string(dict, keys.process_name) }.unwrap_or_default();
        Some(SocketDescriptor {
            process_name,
            proto,
            local_addr,
            local_port,
            remote_addr,
            remote_port,
            state,
        })
    }

    unsafe fn read_counts(dict: CFDictionaryRef, keys: Keys) -> Option<ProcessNetCounters> {
        let rx_bytes = unsafe { dict_u64(dict, keys.rx_bytes) };
        let tx_bytes = unsafe { dict_u64(dict, keys.tx_bytes) };
        let rx_packets = unsafe { dict_u64(dict, keys.rx_packets) };
        let tx_packets = unsafe { dict_u64(dict, keys.tx_packets) };
        if rx_bytes.is_none() && tx_bytes.is_none() && rx_packets.is_none() && tx_packets.is_none()
        {
            return None;
        }
        Some(ProcessNetCounters {
            rx_bytes: rx_bytes.unwrap_or(0),
            tx_bytes: tx_bytes.unwrap_or(0),
            rx_packets: rx_packets.unwrap_or(0),
            tx_packets: tx_packets.unwrap_or(0),
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use std::collections::{HashMap, HashSet};

    use super::{NStatSocketEntry, ProcessNetCounters};

    pub struct ProcessNetMonitor;

    impl ProcessNetMonitor {
        pub fn new() -> Option<Self> {
            None
        }

        pub fn sample(&self, _live_pids: &HashSet<u32>) -> HashMap<u32, ProcessNetCounters> {
            HashMap::new()
        }

        pub fn sample_sockets(&self, _live_pids: &HashSet<u32>) -> Vec<NStatSocketEntry> {
            Vec::new()
        }
    }
}

pub use platform::ProcessNetMonitor;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_stats_aggregates_active_and_closed_sources() {
        let mut state = NetStatsState::default();
        state.active.insert(
            1,
            SourceEntry {
                pid: Some(100),
                counts: ProcessNetCounters {
                    rx_bytes: 1_000,
                    tx_bytes: 200,
                    rx_packets: 10,
                    tx_packets: 4,
                },
                desc: None,
            },
        );
        state.active.insert(
            2,
            SourceEntry {
                pid: Some(100),
                counts: ProcessNetCounters {
                    rx_bytes: 500,
                    tx_bytes: 300,
                    rx_packets: 5,
                    tx_packets: 3,
                },
                desc: None,
            },
        );
        state.remove_source(1);

        let live: HashSet<u32> = [100].into_iter().collect();
        let totals = state.aggregate_and_prune(&live);
        assert_eq!(
            totals.get(&100).copied(),
            Some(ProcessNetCounters {
                rx_bytes: 1_500,
                tx_bytes: 500,
                rx_packets: 15,
                tx_packets: 7,
            })
        );

        // Exited PIDs are pruned cleanly.
        let empty = HashSet::new();
        let pruned = state.aggregate_and_prune(&empty);
        assert!(!pruned.contains_key(&100));
        assert!(state.closed_by_pid.is_empty());
    }

    #[test]
    #[ignore = "requires host access to macOS com.apple.network.statistics socket"]
    fn live_network_statistics_returns_per_pid_traffic() {
        let monitor = ProcessNetMonitor::new().expect("NStatManager unavailable");
        let all_pids: HashSet<u32> = (1..=100_000).collect();
        let totals = monitor.sample(&all_pids);
        let active: Vec<_> = totals
            .iter()
            .filter(|(_, c)| c.rx_bytes > 0 || c.tx_bytes > 0)
            .collect();
        println!("NetworkStatistics active PIDs: {}", active.len());
        for (pid, c) in active.iter().take(10) {
            println!(
                "  pid={pid} rx={} ({} pkts) tx={} ({} pkts)",
                c.rx_bytes, c.rx_packets, c.tx_bytes, c.tx_packets
            );
        }
        assert!(!active.is_empty());
    }
}
