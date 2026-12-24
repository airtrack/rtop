//! macOS-specific telemetry helpers backed by Mach, sysctl, and libproc C APIs.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_int, c_uint, c_void};
use std::io;
use std::mem::{size_of, zeroed};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::OnceLock;

use crate::model::{ProcessKind, SocketProto, SocketState};

const HOST_VM_INFO64: c_int = 4;
const KERN_SUCCESS: c_int = 0;
const RUSAGE_INFO_V4: c_int = 4;
const PROC_PIDLISTFDS: c_int = 1;
const PROX_FDTYPE_SOCKET: u32 = 2;
const PROC_PIDFDSOCKETINFO: c_int = 3;
const PROC_PIDFDSOCKETINFO_SIZE: usize = 792;
const OFF_SOI_PROTOCOL: usize = 180;
const OFF_SOI_FAMILY: usize = 184;
const OFF_SOI_KIND: usize = 256;
const OFF_IN_FPORT: usize = 264;
const OFF_IN_LPORT: usize = 268;
const OFF_IN_FADDR_V6: usize = 296;
const OFF_IN_FADDR_V4: usize = 308;
const OFF_IN_LADDR_V6: usize = 312;
const OFF_IN_LADDR_V4: usize = 324;
const OFF_TCP_STATE: usize = 344;
const SOCKINFO_IN: i32 = 1;
const SOCKINFO_TCP: i32 = 2;
const TSI_S_LISTEN: i32 = 1;
const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;

// Stable 64-bit Darwin `struct kinfo_proc` layout (verified against macOS SDK `sys/sysctl.h`).
const KINFO_PROC_SIZE: usize = 648;
const OFF_KP_FLAG: usize = 32;
const OFF_KP_PID: usize = 40;
const OFF_KP_NICE: usize = 242;
const OFF_KP_UID: usize = 420;
const P_TRANSLATED: i32 = 0x0002_0000;

#[repr(C)]
#[derive(Clone, Copy)]
struct ProcFdInfo {
    proc_fd: i32,
    proc_fdtype: u32,
}

/// Stable rev1 prefix of Darwin's `vm_statistics64` layout (152 bytes, 38 x `integer_t`).
#[repr(C)]
struct VmStatistics64Rev1 {
    free_count: u32,
    active_count: u32,
    inactive_count: u32,
    wire_count: u32,
    zero_fill_count: u64,
    reactivations: u64,
    pageins: u64,
    pageouts: u64,
    faults: u64,
    cow_faults: u64,
    lookups: u64,
    hits: u64,
    purges: u64,
    purgeable_count: u32,
    speculative_count: u32,
    decompressions: u64,
    compressions: u64,
    swapins: u64,
    swapouts: u64,
    compressor_page_count: u32,
    throttled_count: u32,
    external_page_count: u32,
    internal_page_count: u32,
    total_uncompressed_pages_in_compressor: u64,
}

#[repr(C)]
struct RusageInfoV4 {
    ri_uuid: [u8; 16],
    ri_user_time: u64,
    ri_system_time: u64,
    ri_pkg_idle_wkups: u64,
    ri_interrupt_wkups: u64,
    ri_pageins: u64,
    ri_wired_size: u64,
    ri_resident_size: u64,
    ri_phys_footprint: u64,
    ri_proc_start_abstime: u64,
    ri_proc_exit_abstime: u64,
    ri_child_user_time: u64,
    ri_child_system_time: u64,
    ri_child_pkg_idle_wkups: u64,
    ri_child_interrupt_wkups: u64,
    ri_child_pageins: u64,
    ri_child_elapsed_abstime: u64,
    ri_diskio_bytesread: u64,
    ri_diskio_byteswritten: u64,
    ri_cpu_time_qos_default: u64,
    ri_cpu_time_qos_maintenance: u64,
    ri_cpu_time_qos_background: u64,
    ri_cpu_time_qos_utility: u64,
    ri_cpu_time_qos_legacy: u64,
    ri_cpu_time_qos_user_initiated: u64,
    ri_cpu_time_qos_user_interactive: u64,
    ri_billed_system_time: u64,
    ri_serviced_system_time: u64,
    ri_logical_writes: u64,
    ri_lifetime_max_phys_footprint: u64,
    ri_instructions: u64,
    ri_cycles: u64,
    ri_billed_energy: u64,
    ri_serviced_energy: u64,
    ri_interval_max_phys_footprint: u64,
    ri_runnable_time: u64,
}

#[repr(C)]
struct MachTimebaseInfo {
    numer: u32,
    denom: u32,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn mach_host_self() -> c_uint;
    fn mach_timebase_info(info: *mut MachTimebaseInfo) -> c_int;
    fn host_page_size(host: c_uint, out_page_size: *mut usize) -> c_int;
    fn host_statistics64(
        host_priv: c_uint,
        flavor: c_int,
        host_info_out: *mut c_int,
        host_info_out_cnt: *mut c_uint,
    ) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    fn proc_pidinfo(
        pid: c_int,
        flavor: c_int,
        arg: u64,
        buffer: *mut c_void,
        buffersize: c_int,
    ) -> c_int;
    fn proc_pidfdinfo(
        pid: c_int,
        fd: c_int,
        flavor: c_int,
        buffer: *mut c_void,
        buffersize: c_int,
    ) -> c_int;
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
}

/// Activity Monitor compatible macOS virtual memory breakdown.
#[derive(Debug, Clone, Copy)]
pub struct MacVmBreakdown {
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub active_bytes: u64,
    pub wired_bytes: u64,
    pub compressed_bytes: u64,
    pub cached_bytes: u64,
}

/// Per-process memory, CPU time, wakeups, energy, and disk I/O from `proc_pid_rusage`.
#[derive(Debug, Clone, Copy)]
pub struct ProcessRusage {
    pub phys_footprint: u64,
    pub resident_size: u64,
    pub wired_size: u64,
    pub peak_footprint: u64,
    pub user_time_secs: f64,
    pub system_time_secs: f64,
    pub idle_wakeups: u64,
    pub interrupt_wakeups: u64,
    pub pageins: u64,
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
    pub logical_writes: u64,
    pub billed_energy_nj: u64,
}

/// Per-process scheduling, thread, fault, and syscall details from `PROC_PIDTASKALLINFO`.
#[derive(Debug, Clone, Copy)]
pub struct ProcessTaskDetails {
    pub uid: u32,
    pub nice: i8,
    pub open_files: u32,
    pub threads: Option<u32>,
    pub running_threads: Option<u32>,
    pub priority: i32,
    pub faults: u64,
    pub pageins: u64,
    pub context_switches: u64,
    pub syscalls_mach: u64,
    pub syscalls_unix: u64,
    pub user_time_secs: f64,
    pub system_time_secs: f64,
}

/// Per-process kernel metadata returned by a bulk `KERN_PROC_ALL` sysctl call.
#[derive(Debug, Clone, Copy)]
pub struct KinfoProcMeta {
    pub uid: u32,
    pub kind: ProcessKind,
    pub nice: i8,
}

#[cfg(target_os = "macos")]
fn mach_secs_per_tick() -> f64 {
    static SECS_PER_TICK: OnceLock<f64> = OnceLock::new();
    *SECS_PER_TICK.get_or_init(|| unsafe {
        let mut info = MachTimebaseInfo { numer: 1, denom: 1 };
        if mach_timebase_info(&mut info) == KERN_SUCCESS && info.denom > 0 {
            (f64::from(info.numer) / f64::from(info.denom)) / 1_000_000_000.0
        } else {
            1e-9
        }
    })
}

/// Returns the effective UID of the current process.
pub fn current_uid() -> u32 {
    unsafe { libc::geteuid() }
}

/// Resolves a numeric UID to a POSIX username via thread-safe `getpwuid_r`.
pub fn resolve_uid_name(uid: u32) -> String {
    let mut pwd: libc::passwd = unsafe { zeroed() };
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    let mut buf = vec![0u8; 1024];
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            &mut pwd,
            buf.as_mut_ptr().cast::<libc::c_char>(),
            buf.len(),
            &mut result,
        )
    };
    if rc == 0 && !result.is_null() && !pwd.pw_name.is_null() {
        let name = unsafe { CStr::from_ptr(pwd.pw_name) }
            .to_string_lossy()
            .trim()
            .to_string();
        if !name.is_empty() {
            return name;
        }
    }
    uid.to_string()
}

/// Reads UID, Rosetta translation kind (`Apple` vs `Intel`), and nice value for all processes.
#[cfg(target_os = "macos")]
pub fn read_all_kinfo_procs() -> HashMap<u32, KinfoProcMeta> {
    let mut mib: [c_int; 4] = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_ALL, 0];
    let mut size: usize = 0;
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as c_uint,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size < KINFO_PROC_SIZE {
        return HashMap::new();
    }

    // Leave headroom for processes spawned between the size query and the data copy.
    let alloc_size = size.saturating_add(size / 4).max(KINFO_PROC_SIZE);
    let mut buf = vec![0u8; alloc_size];
    let mut actual_size = alloc_size;
    let rc = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as c_uint,
            buf.as_mut_ptr().cast::<c_void>(),
            &mut actual_size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || actual_size < KINFO_PROC_SIZE {
        return HashMap::new();
    }

    let count = actual_size / KINFO_PROC_SIZE;
    let mut map = HashMap::with_capacity(count);
    for idx in 0..count {
        let base = idx * KINFO_PROC_SIZE;
        let entry = &buf[base..base + KINFO_PROC_SIZE];
        let pid = read_i32_ne(entry, OFF_KP_PID);
        if pid < 0 {
            continue;
        }
        let flags = read_i32_ne(entry, OFF_KP_FLAG);
        let nice = entry[OFF_KP_NICE] as i8;
        let uid = read_u32_ne(entry, OFF_KP_UID);
        let kind = if cfg!(target_arch = "aarch64") {
            if (flags & P_TRANSLATED) != 0 {
                ProcessKind::Intel
            } else {
                ProcessKind::Apple
            }
        } else {
            ProcessKind::Intel
        };
        map.insert(pid as u32, KinfoProcMeta { uid, kind, nice });
    }
    map
}

#[cfg(not(target_os = "macos"))]
pub fn read_all_kinfo_procs() -> HashMap<u32, KinfoProcMeta> {
    HashMap::new()
}

/// Reads macOS VM statistics via `host_statistics64` and computes Activity Monitor memory buckets.
#[cfg(target_os = "macos")]
pub fn read_vm_breakdown(total_bytes: u64) -> Option<MacVmBreakdown> {
    unsafe {
        let host = mach_host_self();
        let mut page_size: usize = 0;
        if host_page_size(host, &mut page_size) != KERN_SUCCESS || page_size == 0 {
            return None;
        }
        let page = page_size as u64;

        let mut vm: VmStatistics64Rev1 = zeroed();
        let mut count = (size_of::<VmStatistics64Rev1>() / size_of::<c_int>()) as c_uint;
        let kr = host_statistics64(
            host,
            HOST_VM_INFO64,
            (&mut vm as *mut VmStatistics64Rev1).cast::<c_int>(),
            &mut count,
        );
        if kr != KERN_SUCCESS {
            return None;
        }

        // Matches Activity Monitor: Used = App Memory (internal - purgeable) + Wired + Compressed.
        let app_pages =
            u64::from(vm.internal_page_count).saturating_sub(u64::from(vm.purgeable_count));
        let wired_bytes = u64::from(vm.wire_count).saturating_mul(page);
        let compressed_bytes = u64::from(vm.compressor_page_count).saturating_mul(page);
        let active_bytes = app_pages.saturating_mul(page);
        let cached_bytes = u64::from(vm.external_page_count)
            .saturating_add(u64::from(vm.purgeable_count))
            .saturating_mul(page);
        let used_bytes = active_bytes
            .saturating_add(wired_bytes)
            .saturating_add(compressed_bytes)
            .min(total_bytes);
        let available_bytes = total_bytes.saturating_sub(used_bytes);

        Some(MacVmBreakdown {
            used_bytes,
            available_bytes,
            active_bytes,
            wired_bytes,
            compressed_bytes,
            cached_bytes,
        })
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_vm_breakdown(_total_bytes: u64) -> Option<MacVmBreakdown> {
    None
}

/// Reads Apple Silicon performance / efficiency physical core counts when available.
#[cfg(target_os = "macos")]
pub fn read_core_topology() -> (Option<usize>, Option<usize>) {
    let perf = sysctl_u32("hw.perflevel0.physicalcpu").map(|v| v as usize);
    let eff = sysctl_u32("hw.perflevel1.physicalcpu").map(|v| v as usize);
    (perf, eff)
}

#[cfg(not(target_os = "macos"))]
pub fn read_core_topology() -> (Option<usize>, Option<usize>) {
    (None, None)
}

/// Reads the CPU brand string via `sysctlbyname("machdep.cpu.brand_string")`.
#[cfg(target_os = "macos")]
pub fn read_cpu_brand() -> Option<String> {
    sysctl_string("machdep.cpu.brand_string")
}

#[cfg(not(target_os = "macos"))]
pub fn read_cpu_brand() -> Option<String> {
    None
}

/// Reads per-process memory, CPU time, wakeups, energy, and disk I/O via `proc_pid_rusage`.
#[cfg(target_os = "macos")]
pub fn read_process_rusage(pid: u32) -> Option<ProcessRusage> {
    unsafe {
        let mut info: RusageInfoV4 = zeroed();
        let rc = proc_pid_rusage(
            pid as c_int,
            RUSAGE_INFO_V4,
            (&mut info as *mut RusageInfoV4).cast::<c_void>(),
        );
        if rc != 0 {
            return None;
        }
        let secs_per_tick = mach_secs_per_tick();
        Some(ProcessRusage {
            phys_footprint: info.ri_phys_footprint,
            resident_size: info.ri_resident_size,
            wired_size: info.ri_wired_size,
            peak_footprint: info.ri_lifetime_max_phys_footprint,
            user_time_secs: info.ri_user_time as f64 * secs_per_tick,
            system_time_secs: info.ri_system_time as f64 * secs_per_tick,
            idle_wakeups: info.ri_pkg_idle_wkups,
            interrupt_wakeups: info.ri_interrupt_wkups,
            pageins: info.ri_pageins,
            disk_read_bytes: info.ri_diskio_bytesread,
            disk_write_bytes: info.ri_diskio_byteswritten,
            logical_writes: info.ri_logical_writes,
            billed_energy_nj: info
                .ri_billed_energy
                .saturating_add(info.ri_serviced_energy),
        })
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_process_rusage(_pid: u32) -> Option<ProcessRusage> {
    None
}

/// Reads the kernel memory pressure state via `kern.memorystatus_vm_pressure_level`.
#[cfg(target_os = "macos")]
pub fn read_memory_pressure_level() -> crate::model::MemoryPressureLevel {
    match sysctl_u32("kern.memorystatus_vm_pressure_level") {
        Some(4) => crate::model::MemoryPressureLevel::Critical,
        Some(2) => crate::model::MemoryPressureLevel::Warning,
        _ => crate::model::MemoryPressureLevel::Normal,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_memory_pressure_level() -> crate::model::MemoryPressureLevel {
    crate::model::MemoryPressureLevel::Normal
}

/// Reads BSD + Mach task counters for a process in a single `PROC_PIDTASKALLINFO` call.
#[cfg(target_os = "macos")]
pub fn read_process_task_all(pid: u32) -> Option<ProcessTaskDetails> {
    unsafe {
        let mut info: libc::proc_taskallinfo = zeroed();
        let ret = proc_pidinfo(
            pid as c_int,
            libc::PROC_PIDTASKALLINFO,
            0,
            (&mut info as *mut libc::proc_taskallinfo).cast::<c_void>(),
            size_of::<libc::proc_taskallinfo>() as c_int,
        );
        if ret as usize != size_of::<libc::proc_taskallinfo>() {
            return None;
        }
        let secs_per_tick = mach_secs_per_tick();
        Some(ProcessTaskDetails {
            uid: info.pbsd.pbi_uid,
            nice: info
                .pbsd
                .pbi_nice
                .clamp(i32::from(i8::MIN), i32::from(i8::MAX)) as i8,
            open_files: info.pbsd.pbi_nfiles,
            threads: u32::try_from(info.ptinfo.pti_threadnum).ok(),
            running_threads: u32::try_from(info.ptinfo.pti_numrunning).ok(),
            priority: info.ptinfo.pti_priority,
            faults: u64::try_from(info.ptinfo.pti_faults).unwrap_or(0),
            pageins: u64::try_from(info.ptinfo.pti_pageins).unwrap_or(0),
            context_switches: u64::try_from(info.ptinfo.pti_csw).unwrap_or(0),
            syscalls_mach: u64::try_from(info.ptinfo.pti_syscalls_mach).unwrap_or(0),
            syscalls_unix: u64::try_from(info.ptinfo.pti_syscalls_unix).unwrap_or(0),
            user_time_secs: info.ptinfo.pti_total_user as f64 * secs_per_tick,
            system_time_secs: info.ptinfo.pti_total_system as f64 * secs_per_tick,
        })
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_process_task_all(_pid: u32) -> Option<ProcessTaskDetails> {
    None
}

/// Reads the executable path of a process via `proc_pidpath`.
#[cfg(target_os = "macos")]
pub fn read_process_path(pid: u32) -> Option<String> {
    let mut buf = vec![0u8; PROC_PIDPATHINFO_MAXSIZE];
    let ret = unsafe {
        proc_pidpath(
            pid as c_int,
            buf.as_mut_ptr().cast::<c_void>(),
            buf.len() as u32,
        )
    };
    if ret <= 0 {
        return None;
    }
    let slice = &buf[..(ret as usize).min(buf.len())];
    let text = String::from_utf8_lossy(slice).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(not(target_os = "macos"))]
pub fn read_process_path(_pid: u32) -> Option<String> {
    None
}

/// Inspects open file descriptor count and active IPv4/IPv6 TCP/UDP ports for a process.
#[cfg(target_os = "macos")]
pub fn read_process_fds(pid: u32) -> Option<crate::model::ProcessFdSummary> {
    let needed = unsafe { proc_pidinfo(pid as c_int, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return None;
    }

    let entry_size = size_of::<ProcFdInfo>();
    let count = (needed as usize / entry_size).clamp(1, 8192);
    let mut fds = vec![
        ProcFdInfo {
            proc_fd: 0,
            proc_fdtype: 0,
        };
        count
    ];
    let filled = unsafe {
        proc_pidinfo(
            pid as c_int,
            PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast::<c_void>(),
            (fds.len() * entry_size) as c_int,
        )
    };
    if filled <= 0 {
        return None;
    }

    let actual_count = (filled as usize / entry_size).min(fds.len());
    let mut socket_count = 0usize;
    let mut endpoints = Vec::new();
    let mut sock_buf = [0u8; PROC_PIDFDSOCKETINFO_SIZE];

    for fd_info in &fds[..actual_count] {
        if fd_info.proc_fdtype != PROX_FDTYPE_SOCKET {
            continue;
        }
        socket_count += 1;
        if endpoints.len() >= 16 {
            continue;
        }

        let rc = unsafe {
            proc_pidfdinfo(
                pid as c_int,
                fd_info.proc_fd,
                PROC_PIDFDSOCKETINFO,
                sock_buf.as_mut_ptr().cast::<c_void>(),
                sock_buf.len() as c_int,
            )
        };
        if rc as usize != PROC_PIDFDSOCKETINFO_SIZE {
            continue;
        }

        let family = read_i32_ne(&sock_buf, OFF_SOI_FAMILY);
        if family != libc::AF_INET && family != libc::AF_INET6 {
            continue;
        }

        let kind = read_i32_ne(&sock_buf, OFF_SOI_KIND);
        if kind != SOCKINFO_IN && kind != SOCKINFO_TCP {
            continue;
        }

        let protocol = read_i32_ne(&sock_buf, OFF_SOI_PROTOCOL);
        let proto = match protocol {
            libc::IPPROTO_TCP => "TCP",
            libc::IPPROTO_UDP => "UDP",
            _ => continue,
        };

        let raw_lport = read_i32_ne(&sock_buf, OFF_IN_LPORT);
        let raw_fport = read_i32_ne(&sock_buf, OFF_IN_FPORT);
        let local_port = u16::from_be((raw_lport & 0xffff) as u16);
        let remote_port = u16::from_be((raw_fport & 0xffff) as u16);
        if local_port == 0 {
            continue;
        }

        let listening =
            kind == SOCKINFO_TCP && read_i32_ne(&sock_buf, OFF_TCP_STATE) == TSI_S_LISTEN;
        let endpoint = crate::model::SocketEndpoint {
            proto,
            local_port,
            remote_port,
            listening,
        };
        if !endpoints.contains(&endpoint) {
            endpoints.push(endpoint);
        }
    }

    endpoints.sort_by_key(|e| (!e.listening, e.local_port, e.remote_port));
    Some(crate::model::ProcessFdSummary {
        total_fds: actual_count,
        socket_count,
        endpoints,
    })
}

/// Raw IPv4/IPv6 TCP or UDP socket entry owned by a single PID.
#[derive(Debug, Clone)]
pub struct RawProcessSocket {
    pub proto: SocketProto,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: SocketState,
}

/// Enumerates all IPv4/IPv6 TCP and UDP sockets currently held open by `pid`.
#[cfg(target_os = "macos")]
pub fn read_process_sockets(pid: u32) -> Vec<RawProcessSocket> {
    let needed = unsafe { proc_pidinfo(pid as c_int, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return Vec::new();
    }

    let entry_size = size_of::<ProcFdInfo>();
    let count = (needed as usize / entry_size).clamp(1, 8192);
    let mut fds = vec![
        ProcFdInfo {
            proc_fd: 0,
            proc_fdtype: 0,
        };
        count
    ];
    let filled = unsafe {
        proc_pidinfo(
            pid as c_int,
            PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast::<c_void>(),
            (fds.len() * entry_size) as c_int,
        )
    };
    if filled <= 0 {
        return Vec::new();
    }

    let actual_count = (filled as usize / entry_size).min(fds.len());
    let mut out = Vec::new();
    let mut sock_buf = [0u8; PROC_PIDFDSOCKETINFO_SIZE];

    for fd_info in &fds[..actual_count] {
        if fd_info.proc_fdtype != PROX_FDTYPE_SOCKET {
            continue;
        }
        let rc = unsafe {
            proc_pidfdinfo(
                pid as c_int,
                fd_info.proc_fd,
                PROC_PIDFDSOCKETINFO,
                sock_buf.as_mut_ptr().cast::<c_void>(),
                sock_buf.len() as c_int,
            )
        };
        if rc as usize != PROC_PIDFDSOCKETINFO_SIZE {
            continue;
        }

        let family = read_i32_ne(&sock_buf, OFF_SOI_FAMILY);
        if family != libc::AF_INET && family != libc::AF_INET6 {
            continue;
        }
        let kind = read_i32_ne(&sock_buf, OFF_SOI_KIND);
        if kind != SOCKINFO_IN && kind != SOCKINFO_TCP {
            continue;
        }
        let protocol = read_i32_ne(&sock_buf, OFF_SOI_PROTOCOL);
        let proto = match (protocol, family) {
            (libc::IPPROTO_TCP, libc::AF_INET) => SocketProto::Tcp4,
            (libc::IPPROTO_TCP, libc::AF_INET6) => SocketProto::Tcp6,
            (libc::IPPROTO_UDP, libc::AF_INET) => SocketProto::Udp4,
            (libc::IPPROTO_UDP, libc::AF_INET6) => SocketProto::Udp6,
            _ => continue,
        };

        let raw_lport = read_i32_ne(&sock_buf, OFF_IN_LPORT);
        let raw_fport = read_i32_ne(&sock_buf, OFF_IN_FPORT);
        let local_port = u16::from_be((raw_lport & 0xffff) as u16);
        let remote_port = u16::from_be((raw_fport & 0xffff) as u16);
        if local_port == 0 && remote_port == 0 {
            continue;
        }

        let (local_addr, remote_addr) = if family == libc::AF_INET {
            let l4: [u8; 4] = sock_buf[OFF_IN_LADDR_V4..OFF_IN_LADDR_V4 + 4]
                .try_into()
                .unwrap_or([0; 4]);
            let f4: [u8; 4] = sock_buf[OFF_IN_FADDR_V4..OFF_IN_FADDR_V4 + 4]
                .try_into()
                .unwrap_or([0; 4]);
            (format_ipv4(l4), format_ipv4(f4))
        } else {
            let l6: [u8; 16] = sock_buf[OFF_IN_LADDR_V6..OFF_IN_LADDR_V6 + 16]
                .try_into()
                .unwrap_or([0; 16]);
            let f6: [u8; 16] = sock_buf[OFF_IN_FADDR_V6..OFF_IN_FADDR_V6 + 16]
                .try_into()
                .unwrap_or([0; 16]);
            (format_ipv6(l6), format_ipv6(f6))
        };

        let state = if kind == SOCKINFO_TCP {
            SocketState::from_darwin_tcp_state(read_i32_ne(&sock_buf, OFF_TCP_STATE))
        } else {
            SocketState::Bound
        };

        out.push(RawProcessSocket {
            proto,
            local_addr,
            local_port,
            remote_addr,
            remote_port,
            state,
        });
    }

    out
}

#[cfg(not(target_os = "macos"))]
pub fn read_process_sockets(_pid: u32) -> Vec<RawProcessSocket> {
    Vec::new()
}

fn format_ipv4(bytes: [u8; 4]) -> String {
    let addr = Ipv4Addr::from(bytes);
    if addr.is_unspecified() {
        "*".to_string()
    } else {
        addr.to_string()
    }
}

fn format_ipv6(bytes: [u8; 16]) -> String {
    let addr = Ipv6Addr::from(bytes);
    if addr.is_unspecified() {
        "*".to_string()
    } else {
        addr.to_string()
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_process_fds(_pid: u32) -> Option<crate::model::ProcessFdSummary> {
    None
}

#[cfg(target_os = "macos")]
fn read_i32_ne(buf: &[u8], offset: usize) -> i32 {
    i32::from_ne_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

#[cfg(target_os = "macos")]
fn read_u32_ne(buf: &[u8], offset: usize) -> u32 {
    u32::from_ne_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

/// Sends `SIGTERM` or `SIGKILL` to the target process.
pub fn send_signal(pid: u32, force: bool) -> io::Result<()> {
    let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
    let rc = unsafe { libc::kill(pid as libc::pid_t, sig) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
fn sysctl_u32(name: &str) -> Option<u32> {
    let c_name = CString::new(name).ok()?;
    let mut value: u32 = 0;
    let mut size = size_of::<u32>();
    let rc = unsafe {
        libc::sysctlbyname(
            c_name.as_ptr(),
            (&mut value as *mut u32).cast::<c_void>(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 && size == size_of::<u32>() {
        Some(value)
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
fn sysctl_string(name: &str) -> Option<String> {
    let c_name = CString::new(name).ok()?;
    let mut size: usize = 0;
    let rc = unsafe {
        libc::sysctlbyname(
            c_name.as_ptr(),
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size];
    let rc = unsafe {
        libc::sysctlbyname(
            c_name.as_ptr(),
            buf.as_mut_ptr().cast::<c_void>(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    CStr::from_bytes_until_nul(&buf)
        .ok()
        .map(|s| s.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn vm_breakdown_returns_nonzero_values() {
        let vm = read_vm_breakdown(64 * 1024 * 1024 * 1024).expect("host_statistics64 failed");
        assert!(vm.wired_bytes > 0);
        assert!(vm.used_bytes > 0);
    }

    #[test]
    fn self_rusage_returns_footprint() {
        let rusage = read_process_rusage(std::process::id()).expect("proc_pid_rusage failed");
        assert!(rusage.phys_footprint > 0);
    }

    #[test]
    fn self_taskinfo_and_path_succeed() {
        let pid = std::process::id();
        let details = read_process_task_all(pid).expect("PROC_PIDTASKALLINFO failed");
        assert!(details.threads.unwrap_or(0) >= 1);
        assert_eq!(details.uid, current_uid());
        assert!(read_process_path(pid).is_some());
    }

    #[test]
    fn kinfo_proc_table_includes_self() {
        let pid = std::process::id();
        let table = read_all_kinfo_procs();
        let meta = table
            .get(&pid)
            .expect("self pid missing from KERN_PROC_ALL");
        assert_eq!(meta.uid, current_uid());
        assert!(!resolve_uid_name(meta.uid).is_empty());
        #[cfg(target_arch = "aarch64")]
        assert_eq!(meta.kind, ProcessKind::Apple);
    }

    #[test]
    fn self_fd_summary_reports_open_descriptors() {
        let pid = std::process::id();
        let summary = read_process_fds(pid).expect("proc_pidinfo(PROC_PIDLISTFDS) failed");
        assert!(summary.total_fds >= 3);
    }

    #[test]
    fn self_tcp_listener_appears_in_process_sockets() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback failed");
        let port = listener.local_addr().expect("local_addr failed").port();
        let sockets = read_process_sockets(std::process::id());
        let found = sockets.iter().any(|s| {
            s.proto == SocketProto::Tcp4
                && s.state == SocketState::Listen
                && s.local_addr == "127.0.0.1"
                && s.local_port == port
        });
        drop(listener);
        assert!(found, "bound TCP listener on 127.0.0.1:{port} not found");
    }
}
