//! Background system metrics collector decoupled from the GPUI render loop.

pub mod apple;
pub mod macos;
pub mod netstats;

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use sysinfo::{
    Components, CpuRefreshKind, Disks, Gpus, MemoryRefreshKind, Networks, ProcessRefreshKind,
    ProcessStatus, ProcessesToUpdate, RefreshKind, System, UpdateKind,
};

use crate::model::{
    CpuCoreInfo, CpuSnapshot, DiskVolumeInfo, HistoryPoint, MemorySnapshot, NetInterfaceInfo,
    ProcessInfo, ProcessKind, ProcessState, RingBuffer, SensorKind, SystemSnapshot,
    SystemSocketInfo, ThermalSensor,
};

/// Collector runtime configuration.
#[derive(Debug, Clone, Copy)]
pub struct CollectorConfig {
    pub interval: Duration,
    pub history_len: usize,
}

impl Default for CollectorConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_millis(1000),
            history_len: 90,
        }
    }
}

/// Low-power polling interval used while the window is unfocused and throttling is enabled.
const BACKGROUND_THROTTLE_MS: u64 = 4000;
/// Lightweight polling interval used when all windows are closed and only the Menu Bar is active.
const MENU_BAR_ONLY_MS: u64 = 2000;

struct SharedState {
    snapshot: RwLock<Arc<SystemSnapshot>>,
    generation: AtomicU64,
    paused: AtomicBool,
    throttled: AtomicBool,
    window_hidden: AtomicBool,
    collect_sockets: AtomicBool,
    interval_ms: AtomicU64,
    stop: AtomicBool,
}

/// Thread-safe handle used by the UI to read snapshots and control sampling.
#[derive(Clone)]
pub struct CollectorHandle {
    shared: Arc<SharedState>,
}

impl CollectorHandle {
    /// Spawns the background telemetry collector thread and returns its handle.
    pub fn spawn(config: CollectorConfig) -> Self {
        let interval_ms = config.interval.as_millis().clamp(250, 10_000) as u64;
        let shared = Arc::new(SharedState {
            snapshot: RwLock::new(Arc::new(SystemSnapshot::default())),
            generation: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            throttled: AtomicBool::new(false),
            window_hidden: AtomicBool::new(false),
            collect_sockets: AtomicBool::new(false),
            interval_ms: AtomicU64::new(interval_ms),
            stop: AtomicBool::new(false),
        });

        let worker_state = Arc::clone(&shared);
        let history_len = config.history_len.max(16);
        let _ = thread::Builder::new()
            .name("rtop-collector".to_string())
            .spawn(move || run_loop(worker_state, history_len));

        Self { shared }
    }

    pub fn snapshot(&self) -> Arc<SystemSnapshot> {
        self.shared
            .snapshot
            .read()
            .map(|guard| Arc::clone(&guard))
            .unwrap_or_default()
    }

    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_throttled(&self) -> bool {
        self.shared.throttled.load(Ordering::Relaxed)
    }

    pub fn set_throttled(&self, throttled: bool) {
        self.shared.throttled.store(throttled, Ordering::Relaxed);
    }

    /// Marks whether all UI windows are closed so the collector skips expensive process scans.
    pub fn set_window_hidden(&self, hidden: bool) {
        self.shared.window_hidden.store(hidden, Ordering::Relaxed);
    }

    /// Enables or disables system-wide socket enumeration (only needed on the Storage & Net tab).
    pub fn set_collect_sockets(&self, enabled: bool) {
        self.shared
            .collect_sockets
            .store(enabled, Ordering::Relaxed);
    }

    pub fn interval(&self) -> Duration {
        Duration::from_millis(self.shared.interval_ms.load(Ordering::Relaxed))
    }

    pub fn set_interval(&self, interval: Duration) {
        let ms = interval.as_millis().clamp(250, 10_000) as u64;
        self.shared.interval_ms.store(ms, Ordering::Relaxed);
    }

    pub fn signal_process(&self, pid: u32, force: bool) -> io::Result<()> {
        macos::send_signal(pid, force)
    }

    /// Queries the full executable path on demand for the currently inspected process.
    pub fn process_path(&self, pid: u32) -> Option<String> {
        macos::read_process_path(pid)
    }

    /// Queries open file descriptor count and active TCP/UDP sockets on demand for a process.
    pub fn process_fd_summary(&self, pid: u32) -> Option<crate::model::ProcessFdSummary> {
        macos::read_process_fds(pid)
    }

    pub fn shutdown(&self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

fn run_loop(shared: Arc<SharedState>, history_len: usize) {
    let process_refresh = ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_disk_usage()
        .with_user(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet);
    let cpu_refresh = CpuRefreshKind::nothing().with_usage().with_frequency();
    let mem_refresh = MemoryRefreshKind::everything();

    let mut sys = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(cpu_refresh)
            .with_memory(mem_refresh)
            .with_processes(process_refresh),
    )
    .unwrap_or_else(|_| System::new().expect("failed to initialize sysinfo::System"));

    let mut disks = Disks::new_with_refreshed_list().ok();
    let mut networks = Networks::new_with_refreshed_list().ok();
    let mut gpus = Gpus::new_with_refreshed_list().ok();
    let mut components = Components::new_with_refreshed_list().ok();
    let mut apple_hw = apple::AppleTelemetry::new();
    let proc_net_monitor = netstats::ProcessNetMonitor::new();

    let hostname = System::host_name().unwrap_or_else(|_| "macOS".to_string());
    let os_version = System::long_os_version()
        .or_else(|_| System::os_version())
        .unwrap_or_else(|_| "macOS".to_string());
    let (perf_cores, eff_cores) = macos::read_core_topology();
    let brand_override = macos::read_cpu_brand();
    let physical_cores = System::physical_core_count().unwrap_or_else(|_| sys.cpus().len());
    let current_uid = macos::current_uid();

    // Brief warm-up wait so the very first published snapshot contains real CPU & IOReport deltas.
    thread::sleep(Duration::from_millis(220));

    let mut history = RingBuffer::new(history_len);
    let mut prev_proc_counters: HashMap<u32, PrevProcCounters> = HashMap::new();
    let mut uid_cache: HashMap<u32, String> = HashMap::new();
    let mut last_tick = Instant::now();
    let mut tick: u64 = 0;

    while !shared.stop.load(Ordering::Relaxed) {
        if shared.paused.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(120));
            last_tick = Instant::now();
            continue;
        }

        let now = Instant::now();
        let dt_secs = now.duration_since(last_tick).as_secs_f64().max(0.1);
        last_tick = now;

        let hidden = shared.window_hidden.load(Ordering::Relaxed);
        let want_sockets = !hidden && shared.collect_sockets.load(Ordering::Relaxed);

        sys.refresh_cpu_specifics(cpu_refresh);
        sys.refresh_memory_specifics(mem_refresh);

        if !hidden {
            sys.refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh);
            if let Some(ref mut nets) = networks {
                nets.refresh(true);
            }
            // Disk volume enumeration is slower and changes infrequently; refresh every 5 ticks.
            if tick.is_multiple_of(5)
                && let Some(ref mut d) = disks
            {
                d.refresh(true);
            }
        }
        if let Some(ref mut g) = gpus {
            g.refresh(false);
        }
        if let Some(ref mut comps) = components {
            comps.refresh(false);
        }

        let cpu = collect_cpu(
            &sys,
            physical_cores,
            perf_cores,
            eff_cores,
            brand_override.as_deref(),
        );
        let memory = collect_memory(&sys);
        let sysinfo_gpu = gpus.as_ref().and_then(|g| g.iter().next());
        let sysinfo_temps = components
            .as_ref()
            .map(collect_component_temps)
            .unwrap_or_default();
        let hardware = apple_hw.sample(
            sysinfo_gpu.and_then(|g| g.model()),
            sysinfo_gpu.and_then(|g| g.usage()),
            &sysinfo_temps,
        );

        let disk_volumes = if hidden {
            Vec::new()
        } else {
            disks.as_ref().map(collect_disks).unwrap_or_default()
        };
        let (net_ifaces, total_net_rx, total_net_tx) = if hidden {
            (Vec::new(), 0.0, 0.0)
        } else {
            networks
                .as_ref()
                .map(|n| collect_networks(n, dt_secs))
                .unwrap_or_default()
        };
        let (processes, disk_read_bps, disk_write_bps) = if hidden {
            (Vec::new(), 0.0, 0.0)
        } else {
            collect_processes(
                &sys,
                dt_secs,
                proc_net_monitor.as_ref(),
                &mut prev_proc_counters,
                &mut uid_cache,
            )
        };
        let sockets = if want_sockets {
            collect_sockets(&processes, proc_net_monitor.as_ref())
        } else {
            Vec::new()
        };

        tick = tick.wrapping_add(1);
        history.push(HistoryPoint {
            tick,
            cpu_pct: cpu.total_usage_pct,
            mem_pct: memory.used_pct(),
            gpu_pct: hardware.gpu.utilization_pct.unwrap_or(0.0),
            cpu_watts: hardware.power.cpu_watts.unwrap_or(0.0),
            gpu_watts: hardware.power.gpu_watts.unwrap_or(0.0),
            total_watts: hardware
                .power
                .system_watts
                .or(hardware.power.soc_watts)
                .unwrap_or(0.0),
            net_rx_kib: total_net_rx / 1024.0,
            net_tx_kib: total_net_tx / 1024.0,
            disk_read_kib: disk_read_bps / 1024.0,
            disk_write_kib: disk_write_bps / 1024.0,
        });

        let snapshot = Arc::new(SystemSnapshot {
            hostname: hostname.clone(),
            os_version: os_version.clone(),
            uptime_secs: System::uptime().unwrap_or(0),
            current_uid,
            cpu,
            memory,
            hardware,
            disks: disk_volumes,
            disk_read_bytes_per_sec: disk_read_bps,
            disk_write_bytes_per_sec: disk_write_bps,
            networks: net_ifaces,
            total_net_rx_per_sec: total_net_rx,
            total_net_tx_per_sec: total_net_tx,
            sockets,
            processes,
            history: history.to_vec(),
        });

        if let Ok(mut guard) = shared.snapshot.write() {
            *guard = snapshot;
        }
        shared.generation.fetch_add(1, Ordering::Release);

        // Sleep in short slices so pause, interval, window-open, and shutdown changes apply quickly.
        let sleep_start = Instant::now();
        while !shared.stop.load(Ordering::Relaxed) {
            let now_hidden = shared.window_hidden.load(Ordering::Relaxed);
            let now_sockets = !now_hidden && shared.collect_sockets.load(Ordering::Relaxed);
            // Wake immediately when reopening the window or switching to the Storage & Net tab.
            if (hidden && !now_hidden) || (!want_sockets && now_sockets) {
                break;
            }
            let base_ms = shared.interval_ms.load(Ordering::Relaxed);
            let target_ms = if now_hidden {
                base_ms.max(MENU_BAR_ONLY_MS)
            } else if shared.throttled.load(Ordering::Relaxed) {
                base_ms.max(BACKGROUND_THROTTLE_MS)
            } else {
                base_ms
            };
            let target = Duration::from_millis(target_ms);
            let elapsed = sleep_start.elapsed();
            if elapsed >= target {
                break;
            }
            let remaining = target.saturating_sub(elapsed);
            thread::sleep(remaining.min(Duration::from_millis(120)));
        }
    }
}

fn collect_component_temps(components: &Components) -> Vec<ThermalSensor> {
    let mut out = Vec::new();
    for comp in components {
        if let Some(c) = comp.temperature()
            && c.is_finite()
            && (10.0..=125.0).contains(&c)
        {
            let label = comp.label().trim().to_string();
            if label.is_empty() {
                continue;
            }
            let kind = classify_sensor_kind(&label);
            out.push(ThermalSensor {
                name: label,
                celsius: c,
                kind,
            });
        }
    }
    out
}

fn classify_sensor_kind(label: &str) -> SensorKind {
    let lower = label.to_ascii_lowercase();
    if lower.contains("gpu") || lower.contains("g0") || lower.contains("pmu2") {
        SensorKind::Gpu
    } else if lower.contains("batt") || lower.contains("gas gauge") || lower.contains("bmu") {
        SensorKind::Battery
    } else if lower.contains("cpu")
        || lower.contains("tdie")
        || lower.contains("eacc")
        || lower.contains("pacc")
        || lower.contains("peci")
        || lower.contains("soc")
    {
        SensorKind::Cpu
    } else {
        SensorKind::System
    }
}

fn collect_cpu(
    sys: &System,
    physical_cores: usize,
    perf_cores: Option<usize>,
    eff_cores: Option<usize>,
    brand_override: Option<&str>,
) -> CpuSnapshot {
    let cpus = sys.cpus();
    let brand = brand_override
        .map(ToOwned::to_owned)
        .or_else(|| {
            cpus.first()
                .map(|c| c.brand().trim().to_string())
                .filter(|b| !b.is_empty())
        })
        .unwrap_or_else(|| "Apple Silicon".to_string());

    let load = System::load_average().ok();
    let load_avg = load
        .map(|l| [l.one, l.five, l.fifteen])
        .unwrap_or([0.0, 0.0, 0.0]);

    let cores: Vec<CpuCoreInfo> = cpus
        .iter()
        .enumerate()
        .map(|(index, c)| CpuCoreInfo {
            index,
            name: format!("C{index}"),
            usage_pct: c.usage(),
            frequency_mhz: c.frequency(),
        })
        .collect();

    CpuSnapshot {
        brand,
        arch: std::env::consts::ARCH.to_string(),
        physical_cores,
        logical_cores: cpus.len(),
        perf_cores,
        eff_cores,
        total_usage_pct: sys.global_cpu_usage(),
        load_avg,
        cores,
    }
}

fn collect_memory(sys: &System) -> MemorySnapshot {
    let total_bytes = sys.total_memory();
    let swap_total_bytes = sys.total_swap();
    let swap_used_bytes = sys.used_swap();
    let pressure_level = macos::read_memory_pressure_level();

    if let Some(vm) = macos::read_vm_breakdown(total_bytes) {
        MemorySnapshot {
            total_bytes,
            used_bytes: vm.used_bytes,
            available_bytes: vm.available_bytes,
            active_bytes: vm.active_bytes,
            wired_bytes: vm.wired_bytes,
            compressed_bytes: vm.compressed_bytes,
            cached_bytes: vm.cached_bytes,
            swap_total_bytes,
            swap_used_bytes,
            pressure_level,
        }
    } else {
        let used_bytes = sys.used_memory();
        let available_bytes = sys.available_memory();
        MemorySnapshot {
            total_bytes,
            used_bytes,
            available_bytes,
            active_bytes: used_bytes,
            wired_bytes: 0,
            compressed_bytes: 0,
            cached_bytes: total_bytes.saturating_sub(used_bytes.saturating_add(available_bytes)),
            swap_total_bytes,
            swap_used_bytes,
            pressure_level,
        }
    }
}

fn collect_disks(disks: &Disks) -> Vec<DiskVolumeInfo> {
    let mut seen_mounts = HashSet::new();
    let mut result = Vec::new();

    for disk in disks {
        let mount = disk.mount_point().to_string_lossy().to_string();
        if !should_display_mount(&mount) || !seen_mounts.insert(mount.clone()) {
            continue;
        }
        let total = disk.total_space();
        if total == 0 {
            continue;
        }
        let available = disk.available_space();
        let used = total.saturating_sub(available);
        let name = disk.name().to_string_lossy().trim().to_string();
        let display_name = if name.is_empty() { mount.clone() } else { name };
        result.push(DiskVolumeInfo {
            name: display_name,
            mount_point: mount,
            fs_type: disk.file_system().to_string_lossy().to_string(),
            total_bytes: total,
            available_bytes: available,
            used_bytes: used,
            is_removable: disk.is_removable(),
        });
    }

    result.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    result
}

/// Filters macOS internal APFS system helper mounts that share the root container.
fn should_display_mount(mount: &str) -> bool {
    const HIDDEN_PREFIXES: [&str; 6] = [
        "/System/Volumes/VM",
        "/System/Volumes/Preboot",
        "/System/Volumes/Update",
        "/System/Volumes/xarts",
        "/System/Volumes/iSCPreboot",
        "/System/Volumes/Hardware",
    ];
    if mount == "/System/Volumes/Data" {
        return false;
    }
    !HIDDEN_PREFIXES
        .iter()
        .any(|prefix| mount.starts_with(prefix))
}

fn collect_networks(networks: &Networks, dt_secs: f64) -> (Vec<NetInterfaceInfo>, f64, f64) {
    let mut list = Vec::new();
    let mut total_rx = 0.0;
    let mut total_tx = 0.0;

    for (iface_os, data) in networks {
        let name = iface_os.to_string_lossy().to_string();
        let rx_bps = data.received() as f64 / dt_secs;
        let tx_bps = data.transmitted() as f64 / dt_secs;
        let total_rx_bytes = data.total_received();
        let total_tx_bytes = data.total_transmitted();

        // Hide silent virtual interfaces while keeping active physical/VPN links visible.
        if total_rx_bytes == 0 && total_tx_bytes == 0 && !name.starts_with("en") {
            continue;
        }
        if !name.starts_with("lo") {
            total_rx += rx_bps;
            total_tx += tx_bps;
        }
        list.push(NetInterfaceInfo {
            name,
            rx_bytes_per_sec: rx_bps,
            tx_bytes_per_sec: tx_bps,
            total_rx_bytes,
            total_tx_bytes,
        });
    }

    list.sort_by(|a, b| {
        let a_rate = a.rx_bytes_per_sec + a.tx_bytes_per_sec;
        let b_rate = b.rx_bytes_per_sec + b.tx_bytes_per_sec;
        b_rate
            .total_cmp(&a_rate)
            .then_with(|| b.total_rx_bytes.cmp(&a.total_rx_bytes))
            .then_with(|| a.name.cmp(&b.name))
    });

    (list, total_rx, total_tx)
}

#[derive(Debug, Clone, Copy)]
struct PrevProcCounters {
    disk_read: u64,
    disk_write: u64,
    net_rx_bytes: u64,
    net_tx_bytes: u64,
    idle_wakeups: u64,
    interrupt_wakeups: u64,
    billed_energy_nj: u64,
    context_switches: u64,
}

fn collect_processes(
    sys: &System,
    dt_secs: f64,
    proc_net_monitor: Option<&netstats::ProcessNetMonitor>,
    prev_counters: &mut HashMap<u32, PrevProcCounters>,
    uid_cache: &mut HashMap<u32, String>,
) -> (Vec<ProcessInfo>, f64, f64) {
    let kinfo_table = macos::read_all_kinfo_procs();
    let live_pids: HashSet<u32> = sys.processes().keys().map(|pid| pid.as_u32()).collect();
    let net_by_pid = proc_net_monitor
        .map(|m| m.sample(&live_pids))
        .unwrap_or_default();
    let mut read_delta_total: u64 = 0;
    let mut write_delta_total: u64 = 0;
    let mut next_counters = HashMap::with_capacity(sys.processes().len());
    let mut out = Vec::with_capacity(sys.processes().len());

    for (pid, proc) in sys.processes() {
        let pid_u32 = pid.as_u32();
        let disk = proc.disk_usage();

        // Prefer macOS `ri_phys_footprint` to match Activity Monitor; fall back to RSS.
        let rusage = macos::read_process_rusage(pid_u32);
        let task = macos::read_process_task_all(pid_u32);
        let kinfo = kinfo_table.get(&pid_u32).copied();

        let uid = kinfo
            .map(|k| k.uid)
            .or_else(|| task.map(|t| t.uid))
            .or_else(|| proc.effective_user_id().or(proc.user_id()).map(|u| **u));
        let user = match uid {
            Some(id) => uid_cache
                .entry(id)
                .or_insert_with(|| macos::resolve_uid_name(id))
                .clone(),
            None => String::new(),
        };
        let kind = kinfo
            .map(|k| k.kind)
            .unwrap_or(if cfg!(target_arch = "aarch64") {
                ProcessKind::Apple
            } else {
                ProcessKind::Intel
            });
        let nice = kinfo
            .map(|k| k.nice)
            .or_else(|| task.map(|t| t.nice))
            .unwrap_or(0);

        let real_memory_bytes = rusage
            .map(|r| r.resident_size)
            .filter(|&v| v > 0)
            .unwrap_or_else(|| proc.memory());
        let memory_bytes = rusage
            .map(|r| r.phys_footprint)
            .filter(|&v| v > 0)
            .unwrap_or(real_memory_bytes);
        let peak_memory_bytes = rusage
            .map(|r| r.peak_footprint)
            .filter(|&v| v > 0)
            .unwrap_or(memory_bytes);
        let wired_memory_bytes = rusage.map(|r| r.wired_size).unwrap_or(0);

        let disk_read_bytes = rusage
            .map(|r| r.disk_read_bytes)
            .unwrap_or(disk.total_read_bytes);
        let disk_write_bytes = rusage
            .map(|r| r.disk_write_bytes)
            .unwrap_or(disk.total_written_bytes);
        let disk_logical_writes = rusage.map(|r| r.logical_writes).unwrap_or(disk_write_bytes);

        let net_counts = net_by_pid.get(&pid_u32).copied().unwrap_or_default();
        let idle_wakeups_total = rusage.map(|r| r.idle_wakeups).unwrap_or(0);
        let interrupt_wakeups_total = rusage.map(|r| r.interrupt_wakeups).unwrap_or(0);
        let billed_energy_nj = rusage.map(|r| r.billed_energy_nj).unwrap_or(0);
        let context_switches = task.map(|t| t.context_switches);
        let csw_total = context_switches.unwrap_or(0);

        let (
            proc_read_delta,
            proc_write_delta,
            net_rx_delta,
            net_tx_delta,
            idle_wkup_delta,
            int_wkup_delta,
            energy_delta_nj,
            csw_delta,
        ) = match prev_counters.get(&pid_u32) {
            Some(prev) => (
                disk_read_bytes.saturating_sub(prev.disk_read),
                disk_write_bytes.saturating_sub(prev.disk_write),
                net_counts.rx_bytes.saturating_sub(prev.net_rx_bytes),
                net_counts.tx_bytes.saturating_sub(prev.net_tx_bytes),
                idle_wakeups_total.saturating_sub(prev.idle_wakeups),
                interrupt_wakeups_total.saturating_sub(prev.interrupt_wakeups),
                billed_energy_nj.saturating_sub(prev.billed_energy_nj),
                csw_total.saturating_sub(prev.context_switches),
            ),
            None => (disk.read_bytes, disk.written_bytes, 0, 0, 0, 0, 0, 0),
        };
        next_counters.insert(
            pid_u32,
            PrevProcCounters {
                disk_read: disk_read_bytes,
                disk_write: disk_write_bytes,
                net_rx_bytes: net_counts.rx_bytes,
                net_tx_bytes: net_counts.tx_bytes,
                idle_wakeups: idle_wakeups_total,
                interrupt_wakeups: interrupt_wakeups_total,
                billed_energy_nj,
                context_switches: csw_total,
            },
        );
        read_delta_total = read_delta_total.saturating_add(proc_read_delta);
        write_delta_total = write_delta_total.saturating_add(proc_write_delta);

        let (cpu_user_secs, cpu_sys_secs, cpu_time_secs) = if let Some(r) = rusage {
            (
                r.user_time_secs,
                r.system_time_secs,
                r.user_time_secs + r.system_time_secs,
            )
        } else if let Some(t) = task {
            (
                t.user_time_secs,
                t.system_time_secs,
                t.user_time_secs + t.system_time_secs,
            )
        } else {
            let total = proc.accumulated_cpu_time() as f64 / 1000.0;
            (total, 0.0, total)
        };

        let cpu_pct = proc.cpu_usage();
        let idle_wakeups_per_sec = idle_wkup_delta as f64 / dt_secs;
        let interrupt_wakeups_per_sec = int_wkup_delta as f64 / dt_secs;
        let csw_per_sec = csw_delta as f64 / dt_secs;
        let energy_mw = (energy_delta_nj as f64 / dt_secs) / 1_000_000.0;

        // Combine hardware billed energy (mW) with CPU & wakeup activity for an Activity Monitor-like score.
        let cpu_wkup_score = f64::from(cpu_pct) * 0.65 + idle_wakeups_per_sec * 0.025;
        let energy_impact = (energy_mw / 10.0).max(cpu_wkup_score) as f32;

        let name = proc.name().to_string_lossy().to_string();
        let cmd = if proc.cmd().is_empty() {
            name.clone()
        } else {
            proc.cmd()
                .iter()
                .map(|part| part.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        };

        let pageins = rusage
            .map(|r| r.pageins)
            .or_else(|| task.map(|t| t.pageins));

        out.push(ProcessInfo {
            pid: pid_u32,
            ppid: proc.parent().map(|p| p.as_u32()),
            uid,
            user,
            kind,
            nice,
            name,
            cmd,
            state: map_status(proc.status()),
            cpu_pct,
            cpu_time_secs,
            cpu_user_secs,
            cpu_sys_secs,
            memory_bytes,
            real_memory_bytes,
            peak_memory_bytes,
            wired_memory_bytes,
            virtual_bytes: proc.virtual_memory(),
            disk_read_bytes,
            disk_write_bytes,
            disk_logical_writes,
            disk_read_bps: proc_read_delta as f64 / dt_secs,
            disk_write_bps: proc_write_delta as f64 / dt_secs,
            net_rx_bytes: net_counts.rx_bytes,
            net_tx_bytes: net_counts.tx_bytes,
            net_rx_packets: net_counts.rx_packets,
            net_tx_packets: net_counts.tx_packets,
            net_rx_bps: net_rx_delta as f64 / dt_secs,
            net_tx_bps: net_tx_delta as f64 / dt_secs,
            idle_wakeups_total,
            idle_wakeups_per_sec,
            interrupt_wakeups_total,
            interrupt_wakeups_per_sec,
            billed_energy_nj,
            energy_mw,
            energy_impact,
            threads: task.and_then(|t| t.threads),
            running_threads: task.and_then(|t| t.running_threads),
            priority: task.map(|t| t.priority),
            open_files: task.map(|t| t.open_files),
            page_faults: task.map(|t| t.faults),
            pageins,
            context_switches,
            csw_per_sec,
            syscalls_mach: task.map(|t| t.syscalls_mach),
            syscalls_unix: task.map(|t| t.syscalls_unix),
            run_time_secs: proc.run_time(),
        });
    }

    *prev_counters = next_counters;
    (
        out,
        read_delta_total as f64 / dt_secs,
        write_delta_total as f64 / dt_secs,
    )
}

fn collect_sockets(
    processes: &[ProcessInfo],
    proc_net_monitor: Option<&netstats::ProcessNetMonitor>,
) -> Vec<SystemSocketInfo> {
    let mut proc_meta: HashMap<u32, (&str, &str)> = HashMap::with_capacity(processes.len());
    let mut live_pids: HashSet<u32> = HashSet::with_capacity(processes.len());
    for proc in processes {
        live_pids.insert(proc.pid);
        proc_meta.insert(proc.pid, (proc.name.as_str(), proc.user.as_str()));
    }

    let nstat_entries = proc_net_monitor
        .map(|m| m.sample_sockets(&live_pids))
        .unwrap_or_default();
    let mut traffic_by_tuple: HashMap<(u32, crate::model::SocketProto, u16, u16), (u64, u64)> =
        HashMap::with_capacity(nstat_entries.len());
    for entry in &nstat_entries {
        let key = (entry.pid, entry.proto, entry.local_port, entry.remote_port);
        let slot = traffic_by_tuple.entry(key).or_insert((0, 0));
        slot.0 = slot.0.saturating_add(entry.rx_bytes);
        slot.1 = slot.1.saturating_add(entry.tx_bytes);
    }

    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for proc in processes {
        for raw in macos::read_process_sockets(proc.pid) {
            let dedup_key = (
                proc.pid,
                raw.proto,
                raw.local_addr.clone(),
                raw.local_port,
                raw.remote_addr.clone(),
                raw.remote_port,
                raw.state,
            );
            if !seen.insert(dedup_key) {
                continue;
            }
            let (rx_bytes, tx_bytes) = traffic_by_tuple
                .get(&(proc.pid, raw.proto, raw.local_port, raw.remote_port))
                .copied()
                .unwrap_or((0, 0));
            out.push(SystemSocketInfo {
                proto: raw.proto,
                local_addr: raw.local_addr,
                local_port: raw.local_port,
                remote_addr: raw.remote_addr,
                remote_port: raw.remote_port,
                state: raw.state,
                pid: proc.pid,
                process_name: proc.name.clone(),
                user: proc.user.clone(),
                rx_bytes,
                tx_bytes,
            });
        }
    }

    // Merge active system/root sockets reported by NetworkStatistics that libproc could not open.
    for entry in nstat_entries {
        let dedup_key = (
            entry.pid,
            entry.proto,
            entry.local_addr.clone(),
            entry.local_port,
            entry.remote_addr.clone(),
            entry.remote_port,
            entry.state,
        );
        if !seen.insert(dedup_key) {
            continue;
        }
        let (proc_name, user) = match proc_meta.get(&entry.pid) {
            Some(&(name, user)) => (name.to_string(), user.to_string()),
            None => (entry.process_name, String::new()),
        };
        out.push(SystemSocketInfo {
            proto: entry.proto,
            local_addr: entry.local_addr,
            local_port: entry.local_port,
            remote_addr: entry.remote_addr,
            remote_port: entry.remote_port,
            state: entry.state,
            pid: entry.pid,
            process_name: proc_name,
            user,
            rx_bytes: entry.rx_bytes,
            tx_bytes: entry.tx_bytes,
        });
    }

    out
}

fn map_status(status: ProcessStatus) -> ProcessState {
    match status {
        ProcessStatus::Run => ProcessState::Running,
        ProcessStatus::Sleep | ProcessStatus::UninterruptibleDiskSleep => ProcessState::Sleeping,
        ProcessStatus::Idle | ProcessStatus::Parked => ProcessState::Idle,
        ProcessStatus::Stop | ProcessStatus::Suspended | ProcessStatus::Tracing => {
            ProcessState::Stopped
        }
        ProcessStatus::Zombie | ProcessStatus::Dead => ProcessState::Zombie,
        _ => ProcessState::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apfs_helper_mounts_are_filtered() {
        assert!(should_display_mount("/"));
        assert!(should_display_mount("/Volumes/ExternalSSD"));
        assert!(!should_display_mount("/System/Volumes/Data"));
        assert!(!should_display_mount("/System/Volumes/Preboot"));
        assert!(!should_display_mount("/System/Volumes/VM"));
    }

    #[test]
    fn sensor_classification_groups_domains() {
        assert_eq!(classify_sensor_kind("PMU tdie1"), SensorKind::Cpu);
        assert_eq!(classify_sensor_kind("GPU MTR Temp"), SensorKind::Gpu);
        assert_eq!(
            classify_sensor_kind("gas gauge battery"),
            SensorKind::Battery
        );
        assert_eq!(classify_sensor_kind("NAND CH0 temp"), SensorKind::System);
    }

    #[test]
    fn background_collector_publishes_live_snapshot() {
        let handle = CollectorHandle::spawn(CollectorConfig {
            interval: Duration::from_millis(300),
            history_len: 16,
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        while handle.generation() == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }

        let snap = handle.snapshot();
        handle.shutdown();

        assert!(handle.generation() >= 1);
        assert!(snap.memory.total_bytes > 0);
        assert!(!snap.cpu.cores.is_empty());
        assert!(!snap.processes.is_empty());
        assert!(!snap.history.is_empty());
        assert!(!snap.hardware.gpu.model.is_empty());
    }
}
