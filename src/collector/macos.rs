//! macOS-specific telemetry helpers backed by Mach, sysctl, and libproc C APIs.

use std::ffi::{CStr, CString, c_int, c_uint, c_void};
use std::io;
use std::mem::{size_of, zeroed};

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
const OFF_TCP_STATE: usize = 344;
const SOCKINFO_IN: i32 = 1;
const SOCKINFO_TCP: i32 = 2;
const TSI_S_LISTEN: i32 = 1;
const PROC_PIDTASKINFO: c_int = 4;
const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;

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
struct ProcTaskInfo {
    pti_virtual_size: u64,
    pti_resident_size: u64,
    pti_total_user: u64,
    pti_total_system: u64,
    pti_threads_user: u64,
    pti_threads_system: u64,
    pti_policy: i32,
    pti_faults: i32,
    pti_pageins: i32,
    pti_cow_faults: i32,
    pti_messages_sent: i32,
    pti_messages_received: i32,
    pti_syscalls_mach: i32,
    pti_syscalls_unix: i32,
    pti_csw: i32,
    pti_threadnum: i32,
    pti_numrunning: i32,
    pti_priority: i32,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn mach_host_self() -> c_uint;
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

/// Per-process physical footprint and cumulative disk I/O from `proc_pid_rusage`.
#[derive(Debug, Clone, Copy)]
pub struct ProcessRusage {
    pub phys_footprint: u64,
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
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

/// Reads a process's physical memory footprint and disk I/O via `proc_pid_rusage`.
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
        Some(ProcessRusage {
            phys_footprint: info.ri_phys_footprint,
            disk_read_bytes: info.ri_diskio_bytesread,
            disk_write_bytes: info.ri_diskio_byteswritten,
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

/// Reads the live thread count of a process via `proc_pidinfo(PROC_PIDTASKINFO)`.
#[cfg(target_os = "macos")]
pub fn read_process_thread_count(pid: u32) -> Option<u32> {
    unsafe {
        let mut info: ProcTaskInfo = zeroed();
        let ret = proc_pidinfo(
            pid as c_int,
            PROC_PIDTASKINFO,
            0,
            (&mut info as *mut ProcTaskInfo).cast::<c_void>(),
            size_of::<ProcTaskInfo>() as c_int,
        );
        if ret as usize == size_of::<ProcTaskInfo>() && info.pti_threadnum >= 0 {
            Some(info.pti_threadnum as u32)
        } else {
            None
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_process_thread_count(_pid: u32) -> Option<u32> {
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
        assert!(read_process_thread_count(pid).unwrap_or(0) >= 1);
        assert!(read_process_path(pid).is_some());
    }

    #[test]
    fn self_fd_summary_reports_open_descriptors() {
        let pid = std::process::id();
        let summary = read_process_fds(pid).expect("proc_pidinfo(PROC_PIDLISTFDS) failed");
        assert!(summary.total_fds >= 3);
    }
}
