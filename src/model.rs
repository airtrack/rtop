//! Domain types for telemetry snapshots, time-series history, and process sorting/tree display.

use std::collections::{HashMap, VecDeque};

use crate::i18n::Strings;

/// Fixed-capacity ring buffer for rolling telemetry history.
#[derive(Debug, Clone)]
pub struct RingBuffer<T> {
    cap: usize,
    buf: VecDeque<T>,
}

impl<T> RingBuffer<T> {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            cap,
            buf: VecDeque::with_capacity(cap),
        }
    }

    pub fn push(&mut self, value: T) {
        if self.buf.len() == self.cap {
            self.buf.pop_front();
        }
        self.buf.push_back(value);
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
}

impl<T: Clone> RingBuffer<T> {
    pub fn to_vec(&self) -> Vec<T> {
        self.buf.iter().cloned().collect()
    }
}

/// One time-series sample used for dashboard charts.
#[derive(Debug, Clone, Copy)]
pub struct HistoryPoint {
    pub tick: u64,
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub gpu_pct: f32,
    pub cpu_watts: f32,
    pub gpu_watts: f32,
    pub total_watts: f32,
    pub net_rx_kib: f64,
    pub net_tx_kib: f64,
    pub disk_read_kib: f64,
    pub disk_write_kib: f64,
}

#[derive(Debug, Clone)]
pub struct CpuCoreInfo {
    pub index: usize,
    pub name: String,
    pub usage_pct: f32,
    pub frequency_mhz: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CpuSnapshot {
    pub brand: String,
    pub arch: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub perf_cores: Option<usize>,
    pub eff_cores: Option<usize>,
    pub total_usage_pct: f32,
    pub load_avg: [f64; 3],
    pub cores: Vec<CpuCoreInfo>,
}

/// Kernel memory pressure level reported by `kern.memorystatus_vm_pressure_level`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MemoryPressureLevel {
    #[default]
    Normal,
    Warning,
    Critical,
}

impl MemoryPressureLevel {
    pub fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Normal => s.pressure_normal,
            Self::Warning => s.pressure_warn,
            Self::Critical => s.pressure_critical,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemorySnapshot {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub active_bytes: u64,
    pub wired_bytes: u64,
    pub compressed_bytes: u64,
    pub cached_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub pressure_level: MemoryPressureLevel,
}

impl MemorySnapshot {
    pub fn used_pct(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.used_bytes as f64 / self.total_bytes as f64 * 100.0) as f32
    }

    pub fn swap_pct(&self) -> f32 {
        if self.swap_total_bytes == 0 {
            return 0.0;
        }
        (self.swap_used_bytes as f64 / self.swap_total_bytes as f64 * 100.0) as f32
    }

    /// Estimates macOS memory pressure from wired + compressed + swap activity.
    pub fn pressure_pct(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        let non_reclaimable = self.wired_bytes.saturating_add(self.compressed_bytes);
        let base = non_reclaimable as f64 / self.total_bytes as f64 * 100.0;
        let swap_penalty = if self.swap_total_bytes > 0 {
            (self.swap_used_bytes as f64 / self.swap_total_bytes as f64) * 20.0
        } else {
            0.0
        };
        (base + swap_penalty).clamp(0.0, 100.0) as f32
    }
}

#[derive(Debug, Clone)]
pub struct DiskVolumeInfo {
    pub name: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub is_removable: bool,
}

impl DiskVolumeInfo {
    pub fn used_pct(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        (self.used_bytes as f64 / self.total_bytes as f64 * 100.0) as f32
    }
}

#[derive(Debug, Clone)]
pub struct NetInterfaceInfo {
    pub name: String,
    pub rx_bytes_per_sec: f64,
    pub tx_bytes_per_sec: f64,
    pub total_rx_bytes: u64,
    pub total_tx_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    Running,
    Sleeping,
    Idle,
    Stopped,
    Zombie,
    Other,
}

impl ProcessState {
    pub fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Running => s.proc_state_run,
            Self::Sleeping => s.proc_state_sleep,
            Self::Idle => s.proc_state_idle,
            Self::Stopped => s.proc_state_stop,
            Self::Zombie => s.proc_state_zombie,
            Self::Other => s.proc_state_other,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorKind {
    Cpu,
    Gpu,
    Battery,
    System,
}

#[derive(Debug, Clone)]
pub struct ThermalSensor {
    pub name: String,
    pub celsius: f32,
    pub kind: SensorKind,
}

#[derive(Debug, Clone)]
pub struct FanInfo {
    pub index: usize,
    pub actual_rpm: u32,
    pub min_rpm: u32,
    pub max_rpm: u32,
}

impl FanInfo {
    pub fn speed_pct(&self) -> f32 {
        if self.max_rpm <= self.min_rpm {
            return 0.0;
        }
        let span = (self.max_rpm - self.min_rpm) as f32;
        let offset = self.actual_rpm.saturating_sub(self.min_rpm) as f32;
        (offset / span * 100.0).clamp(0.0, 100.0)
    }
}

#[derive(Debug, Clone)]
pub struct BatteryInfo {
    pub charge_pct: f32,
    pub is_charging: bool,
    pub external_connected: bool,
    pub cycle_count: Option<u32>,
    pub health_pct: Option<f32>,
    pub time_remaining_mins: Option<u32>,
    pub temp_c: Option<f32>,
    pub adapter_watts: Option<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct GpuSnapshot {
    pub model: String,
    pub utilization_pct: Option<f32>,
    pub renderer_pct: Option<f32>,
    pub tiler_pct: Option<f32>,
    pub frequency_mhz: Option<u32>,
    pub max_frequency_mhz: Option<u32>,
    pub in_use_memory_bytes: Option<u64>,
    pub alloc_memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct PowerSnapshot {
    pub cpu_watts: Option<f32>,
    pub gpu_watts: Option<f32>,
    pub ane_watts: Option<f32>,
    pub dram_watts: Option<f32>,
    pub soc_watts: Option<f32>,
    pub system_watts: Option<f32>,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareSnapshot {
    pub gpu: GpuSnapshot,
    pub power: PowerSnapshot,
    pub ecpu_freq_mhz: Option<u32>,
    pub ecpu_max_mhz: Option<u32>,
    pub ecpu_active_pct: Option<f32>,
    pub pcpu_freq_mhz: Option<u32>,
    pub pcpu_max_mhz: Option<u32>,
    pub pcpu_active_pct: Option<f32>,
    pub cpu_temp_c: Option<f32>,
    pub gpu_temp_c: Option<f32>,
    pub sensors: Vec<ThermalSensor>,
    pub fans: Vec<FanInfo>,
    pub battery: Option<BatteryInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketEndpoint {
    pub proto: &'static str,
    pub local_port: u16,
    pub remote_port: u16,
    pub listening: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ProcessFdSummary {
    pub total_fds: usize,
    pub socket_count: usize,
    pub endpoints: Vec<SocketEndpoint>,
}

/// Network transport + IP version for a system-wide socket entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SocketProto {
    Tcp4,
    Tcp6,
    Udp4,
    Udp6,
}

impl SocketProto {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tcp4 => "TCP",
            Self::Tcp6 => "TCP6",
            Self::Udp4 => "UDP",
            Self::Udp6 => "UDP6",
        }
    }

    pub fn is_tcp(self) -> bool {
        matches!(self, Self::Tcp4 | Self::Tcp6)
    }

    pub fn is_udp(self) -> bool {
        matches!(self, Self::Udp4 | Self::Udp6)
    }
}

/// TCP / UDP socket lifecycle state ordered so `LISTEN` and `ESTABLISHED` appear first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SocketState {
    Listen,
    Established,
    SynSent,
    SynReceived,
    CloseWait,
    FinWait1,
    FinWait2,
    Closing,
    LastAck,
    TimeWait,
    Closed,
    Bound,
}

impl SocketState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Listen => "LISTEN",
            Self::Established => "ESTABLISHED",
            Self::SynSent => "SYN_SENT",
            Self::SynReceived => "SYN_RCVD",
            Self::CloseWait => "CLOSE_WAIT",
            Self::FinWait1 => "FIN_WAIT_1",
            Self::FinWait2 => "FIN_WAIT_2",
            Self::Closing => "CLOSING",
            Self::LastAck => "LAST_ACK",
            Self::TimeWait => "TIME_WAIT",
            Self::Closed => "CLOSED",
            Self::Bound => "-",
        }
    }

    /// Maps Darwin `TSI_S_*` TCP state integers (`sys/proc_info.h`).
    pub fn from_darwin_tcp_state(state: i32) -> Self {
        match state {
            1 => Self::Listen,
            2 => Self::SynSent,
            3 => Self::SynReceived,
            4 => Self::Established,
            5 => Self::CloseWait,
            6 => Self::FinWait1,
            7 => Self::Closing,
            8 => Self::LastAck,
            9 => Self::FinWait2,
            10 => Self::TimeWait,
            _ => Self::Closed,
        }
    }

    /// Maps `NetworkStatistics` TCP state string labels (e.g. `"Listen"`, `"Established"`).
    pub fn from_nstat_label(label: &str) -> Self {
        match label.trim().to_ascii_lowercase().as_str() {
            "listen" => Self::Listen,
            "established" => Self::Established,
            "synsent" | "syn_sent" => Self::SynSent,
            "synreceived" | "syn_received" | "syn_rcvd" => Self::SynReceived,
            "closewait" | "close_wait" => Self::CloseWait,
            "finwait1" | "fin_wait_1" => Self::FinWait1,
            "finwait2" | "fin_wait_2" => Self::FinWait2,
            "closing" => Self::Closing,
            "lastack" | "last_ack" => Self::LastAck,
            "timewait" | "time_wait" => Self::TimeWait,
            "closed" => Self::Closed,
            _ => Self::Bound,
        }
    }
}

/// One IPv4/IPv6 TCP or UDP socket associated with its owning process.
#[derive(Debug, Clone)]
pub struct SystemSocketInfo {
    pub proto: SocketProto,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: SocketState,
    pub pid: u32,
    pub process_name: String,
    pub user: String,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

impl SystemSocketInfo {
    pub fn local_endpoint(&self) -> String {
        format_socket_endpoint(&self.local_addr, self.local_port, self.proto)
    }

    pub fn remote_endpoint(&self) -> String {
        if self.remote_port == 0 && (self.remote_addr == "*" || self.remote_addr.is_empty()) {
            "*:*".to_string()
        } else {
            format_socket_endpoint(&self.remote_addr, self.remote_port, self.proto)
        }
    }
}

fn format_socket_endpoint(addr: &str, port: u16, proto: SocketProto) -> String {
    let host = if addr.is_empty() { "*" } else { addr };
    let port_str = if port == 0 {
        "*".to_string()
    } else {
        port.to_string()
    };
    if matches!(proto, SocketProto::Tcp6 | SocketProto::Udp6) && host != "*" && host.contains(':') {
        format!("[{host}]:{port_str}")
    } else {
        format!("{host}:{port_str}")
    }
}

/// Protocol filter for the Storage & Net sockets table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SocketProtoFilter {
    #[default]
    All,
    Tcp,
    Udp,
}

impl SocketProtoFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Tcp, Self::Udp];
}

/// Lifecycle state filter for the Storage & Net sockets table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SocketStateFilter {
    #[default]
    All,
    Listen,
    Established,
}

impl SocketStateFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Listen, Self::Established];
}

/// Sort column for the Storage & Net sockets table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SocketSortKey {
    #[default]
    State,
    Proto,
    Local,
    Remote,
    Process,
    Pid,
    User,
    Traffic,
}

/// Filters and sorts system network sockets by protocol, state, free-text query, and column.
pub fn filter_and_sort_sockets(
    sockets: &[SystemSocketInfo],
    query: &str,
    proto_filter: SocketProtoFilter,
    state_filter: SocketStateFilter,
    sort_key: SocketSortKey,
    sort_order: SortOrder,
) -> Vec<SystemSocketInfo> {
    let needle = query.trim().to_ascii_lowercase();

    let mut filtered: Vec<SystemSocketInfo> = sockets
        .iter()
        .filter(|sock| {
            let proto_ok = match proto_filter {
                SocketProtoFilter::All => true,
                SocketProtoFilter::Tcp => sock.proto.is_tcp(),
                SocketProtoFilter::Udp => sock.proto.is_udp(),
            };
            if !proto_ok {
                return false;
            }
            let state_ok = match state_filter {
                SocketStateFilter::All => true,
                SocketStateFilter::Listen => sock.state == SocketState::Listen,
                SocketStateFilter::Established => sock.state == SocketState::Established,
            };
            if !state_ok {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            sock.proto.label().to_ascii_lowercase().contains(&needle)
                || sock.state.label().to_ascii_lowercase().contains(&needle)
                || sock.local_endpoint().to_ascii_lowercase().contains(&needle)
                || sock
                    .remote_endpoint()
                    .to_ascii_lowercase()
                    .contains(&needle)
                || sock.process_name.to_ascii_lowercase().contains(&needle)
                || sock.user.to_ascii_lowercase().contains(&needle)
                || sock.pid.to_string().contains(&needle)
        })
        .cloned()
        .collect();

    filtered.sort_by(|a, b| {
        let ord = match sort_key {
            SocketSortKey::State => a.state.cmp(&b.state),
            SocketSortKey::Proto => a.proto.cmp(&b.proto),
            SocketSortKey::Local => a
                .local_port
                .cmp(&b.local_port)
                .then_with(|| a.local_addr.cmp(&b.local_addr)),
            SocketSortKey::Remote => a
                .remote_port
                .cmp(&b.remote_port)
                .then_with(|| a.remote_addr.cmp(&b.remote_addr)),
            SocketSortKey::Process => a
                .process_name
                .to_ascii_lowercase()
                .cmp(&b.process_name.to_ascii_lowercase()),
            SocketSortKey::Pid => a.pid.cmp(&b.pid),
            SocketSortKey::User => a
                .user
                .to_ascii_lowercase()
                .cmp(&b.user.to_ascii_lowercase()),
            SocketSortKey::Traffic => a
                .rx_bytes
                .saturating_add(a.tx_bytes)
                .cmp(&b.rx_bytes.saturating_add(b.tx_bytes)),
        };
        let ordered = match sort_order {
            SortOrder::Asc => ord,
            SortOrder::Desc => ord.reverse(),
        };
        ordered
            .then_with(|| a.state.cmp(&b.state))
            .then_with(|| a.local_port.cmp(&b.local_port))
            .then_with(|| a.pid.cmp(&b.pid))
    });

    filtered
}

/// Binary architecture kind matching macOS Activity Monitor ("Apple" vs Rosetta "Intel").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProcessKind {
    #[default]
    Apple,
    Intel,
}

impl ProcessKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Apple => "Apple",
            Self::Intel => "Intel",
        }
    }
}

/// Process visibility scope matching macOS Activity Monitor's View menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProcessScope {
    #[default]
    All,
    Mine,
    Active,
    System,
}

impl ProcessScope {
    pub const ALL: [Self; 4] = [Self::All, Self::Mine, Self::Active, Self::System];
}

/// Activity Monitor-style column perspective for the Processes table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProcessColumnPreset {
    #[default]
    Overview,
    Cpu,
    Memory,
    Energy,
    Disk,
    Network,
}

impl ProcessColumnPreset {
    pub const ALL: [Self; 6] = [
        Self::Overview,
        Self::Cpu,
        Self::Memory,
        Self::Energy,
        Self::Disk,
        Self::Network,
    ];

    /// Returns the natural default sort column when switching into this perspective.
    pub fn default_sort(self) -> ProcessSortKey {
        match self {
            Self::Overview | Self::Cpu => ProcessSortKey::Cpu,
            Self::Memory => ProcessSortKey::Memory,
            Self::Energy => ProcessSortKey::EnergyImpact,
            Self::Disk => ProcessSortKey::DiskIo,
            Self::Network => ProcessSortKey::NetTotal,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub uid: Option<u32>,
    pub user: String,
    pub kind: ProcessKind,
    pub nice: i8,
    pub name: String,
    pub cmd: String,
    pub state: ProcessState,
    pub cpu_pct: f32,
    pub cpu_time_secs: f64,
    pub cpu_user_secs: f64,
    pub cpu_sys_secs: f64,
    pub memory_bytes: u64,
    pub real_memory_bytes: u64,
    pub peak_memory_bytes: u64,
    pub wired_memory_bytes: u64,
    pub virtual_bytes: u64,
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
    pub disk_logical_writes: u64,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub net_rx_bytes: u64,
    pub net_tx_bytes: u64,
    pub net_rx_packets: u64,
    pub net_tx_packets: u64,
    pub net_rx_bps: f64,
    pub net_tx_bps: f64,
    pub idle_wakeups_total: u64,
    pub idle_wakeups_per_sec: f64,
    pub interrupt_wakeups_total: u64,
    pub interrupt_wakeups_per_sec: f64,
    pub billed_energy_nj: u64,
    pub energy_mw: f64,
    pub energy_impact: f32,
    pub threads: Option<u32>,
    pub running_threads: Option<u32>,
    pub priority: Option<i32>,
    pub open_files: Option<u32>,
    pub page_faults: Option<u64>,
    pub pageins: Option<u64>,
    pub context_switches: Option<u64>,
    pub csw_per_sec: f64,
    pub syscalls_mach: Option<u64>,
    pub syscalls_unix: Option<u64>,
    pub run_time_secs: u64,
}

/// Complete immutable snapshot published by the background collector.
#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub hostname: String,
    pub os_version: String,
    pub uptime_secs: u64,
    pub current_uid: u32,
    pub cpu: CpuSnapshot,
    pub memory: MemorySnapshot,
    pub hardware: HardwareSnapshot,
    pub disks: Vec<DiskVolumeInfo>,
    pub disk_read_bytes_per_sec: f64,
    pub disk_write_bytes_per_sec: f64,
    pub networks: Vec<NetInterfaceInfo>,
    pub total_net_rx_per_sec: f64,
    pub total_net_tx_per_sec: f64,
    pub sockets: Vec<SystemSocketInfo>,
    pub processes: Vec<ProcessInfo>,
    pub history: Vec<HistoryPoint>,
}

/// Process table sort key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessSortKey {
    Pid,
    Name,
    User,
    Kind,
    State,
    Cpu,
    CpuTime,
    Threads,
    IdleWakeups,
    InterruptWakeups,
    ContextSwitches,
    Memory,
    RealMemory,
    PeakMemory,
    VirtualMemory,
    PageFaults,
    EnergyImpact,
    EnergyPower,
    BilledEnergy,
    DiskReadRate,
    DiskWriteRate,
    DiskReadTotal,
    DiskWriteTotal,
    DiskLogicalWrites,
    DiskIo,
    NetRxRate,
    NetTxRate,
    NetRxBytes,
    NetTxBytes,
    NetRxPackets,
    NetTxPackets,
    NetTotal,
    RunTime,
}

/// Sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Asc,
    Desc,
}

impl SortOrder {
    pub fn toggle(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }
}

/// Display row produced for either flat or tree process lists.
#[derive(Debug, Clone)]
pub struct ProcessRow {
    pub info: ProcessInfo,
    pub depth: usize,
    pub tree_prefix: String,
}

/// Filters and sorts processes, optionally organizing them as an indented parent-child tree.
pub fn build_process_rows(
    processes: &[ProcessInfo],
    query: &str,
    scope: ProcessScope,
    current_uid: u32,
    sort_key: ProcessSortKey,
    sort_order: SortOrder,
    tree_mode: bool,
) -> Vec<ProcessRow> {
    let needle = query.trim().to_ascii_lowercase();

    let matches = |p: &ProcessInfo| -> bool {
        let scope_ok = match scope {
            ProcessScope::All => true,
            ProcessScope::Mine => p.uid == Some(current_uid),
            ProcessScope::System => p.uid.is_some_and(|u| u != current_uid),
            ProcessScope::Active => {
                p.cpu_pct > 0.1
                    || p.disk_read_bps > 0.0
                    || p.disk_write_bps > 0.0
                    || p.net_rx_bps > 0.0
                    || p.net_tx_bps > 0.0
                    || p.energy_mw > 0.5
                    || p.state == ProcessState::Running
            }
        };
        if !scope_ok {
            return false;
        }
        if needle.is_empty() {
            return true;
        }
        p.pid.to_string().contains(&needle)
            || p.name.to_ascii_lowercase().contains(&needle)
            || p.user.to_ascii_lowercase().contains(&needle)
            || p.kind.label().to_ascii_lowercase().contains(&needle)
            || p.cmd.to_ascii_lowercase().contains(&needle)
    };

    let cmp_proc = |a: &ProcessInfo, b: &ProcessInfo| {
        let ord = match sort_key {
            ProcessSortKey::Pid => a.pid.cmp(&b.pid),
            ProcessSortKey::Name => a
                .name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase()),
            ProcessSortKey::User => a
                .user
                .to_ascii_lowercase()
                .cmp(&b.user.to_ascii_lowercase()),
            ProcessSortKey::Kind => a.kind.cmp(&b.kind),
            ProcessSortKey::State => (a.state as u8).cmp(&(b.state as u8)),
            ProcessSortKey::Cpu => a.cpu_pct.total_cmp(&b.cpu_pct),
            ProcessSortKey::CpuTime => a.cpu_time_secs.total_cmp(&b.cpu_time_secs),
            ProcessSortKey::Threads => a.threads.unwrap_or(0).cmp(&b.threads.unwrap_or(0)),
            ProcessSortKey::IdleWakeups => a
                .idle_wakeups_per_sec
                .total_cmp(&b.idle_wakeups_per_sec)
                .then_with(|| a.idle_wakeups_total.cmp(&b.idle_wakeups_total)),
            ProcessSortKey::InterruptWakeups => a
                .interrupt_wakeups_per_sec
                .total_cmp(&b.interrupt_wakeups_per_sec)
                .then_with(|| a.interrupt_wakeups_total.cmp(&b.interrupt_wakeups_total)),
            ProcessSortKey::ContextSwitches => {
                a.csw_per_sec.total_cmp(&b.csw_per_sec).then_with(|| {
                    a.context_switches
                        .unwrap_or(0)
                        .cmp(&b.context_switches.unwrap_or(0))
                })
            }
            ProcessSortKey::Memory => a.memory_bytes.cmp(&b.memory_bytes),
            ProcessSortKey::RealMemory => a.real_memory_bytes.cmp(&b.real_memory_bytes),
            ProcessSortKey::PeakMemory => a.peak_memory_bytes.cmp(&b.peak_memory_bytes),
            ProcessSortKey::VirtualMemory => a.virtual_bytes.cmp(&b.virtual_bytes),
            ProcessSortKey::PageFaults => {
                a.page_faults.unwrap_or(0).cmp(&b.page_faults.unwrap_or(0))
            }
            ProcessSortKey::EnergyImpact => a
                .energy_impact
                .total_cmp(&b.energy_impact)
                .then_with(|| a.billed_energy_nj.cmp(&b.billed_energy_nj)),
            ProcessSortKey::EnergyPower => a
                .energy_mw
                .total_cmp(&b.energy_mw)
                .then_with(|| a.billed_energy_nj.cmp(&b.billed_energy_nj)),
            ProcessSortKey::BilledEnergy => a.billed_energy_nj.cmp(&b.billed_energy_nj),
            ProcessSortKey::DiskReadRate => a.disk_read_bps.total_cmp(&b.disk_read_bps),
            ProcessSortKey::DiskWriteRate => a.disk_write_bps.total_cmp(&b.disk_write_bps),
            ProcessSortKey::DiskReadTotal => a.disk_read_bytes.cmp(&b.disk_read_bytes),
            ProcessSortKey::DiskWriteTotal => a.disk_write_bytes.cmp(&b.disk_write_bytes),
            ProcessSortKey::DiskLogicalWrites => a.disk_logical_writes.cmp(&b.disk_logical_writes),
            ProcessSortKey::DiskIo => (a.disk_read_bps + a.disk_write_bps)
                .total_cmp(&(b.disk_read_bps + b.disk_write_bps))
                .then_with(|| {
                    a.disk_read_bytes
                        .saturating_add(a.disk_write_bytes)
                        .cmp(&b.disk_read_bytes.saturating_add(b.disk_write_bytes))
                }),
            ProcessSortKey::NetRxRate => a
                .net_rx_bps
                .total_cmp(&b.net_rx_bps)
                .then_with(|| a.net_rx_bytes.cmp(&b.net_rx_bytes)),
            ProcessSortKey::NetTxRate => a
                .net_tx_bps
                .total_cmp(&b.net_tx_bps)
                .then_with(|| a.net_tx_bytes.cmp(&b.net_tx_bytes)),
            ProcessSortKey::NetRxBytes => a.net_rx_bytes.cmp(&b.net_rx_bytes),
            ProcessSortKey::NetTxBytes => a.net_tx_bytes.cmp(&b.net_tx_bytes),
            ProcessSortKey::NetRxPackets => a.net_rx_packets.cmp(&b.net_rx_packets),
            ProcessSortKey::NetTxPackets => a.net_tx_packets.cmp(&b.net_tx_packets),
            ProcessSortKey::NetTotal => (a.net_rx_bps + a.net_tx_bps)
                .total_cmp(&(b.net_rx_bps + b.net_tx_bps))
                .then_with(|| {
                    a.net_rx_bytes
                        .saturating_add(a.net_tx_bytes)
                        .cmp(&b.net_rx_bytes.saturating_add(b.net_tx_bytes))
                }),
            ProcessSortKey::RunTime => a.run_time_secs.cmp(&b.run_time_secs),
        };
        let ordered = match sort_order {
            SortOrder::Asc => ord,
            SortOrder::Desc => ord.reverse(),
        };
        ordered.then_with(|| a.pid.cmp(&b.pid))
    };

    if !tree_mode {
        let mut filtered: Vec<&ProcessInfo> = processes.iter().filter(|p| matches(p)).collect();
        filtered.sort_by(|a, b| cmp_proc(a, b));
        return filtered
            .into_iter()
            .map(|p| ProcessRow {
                info: p.clone(),
                depth: 0,
                tree_prefix: String::new(),
            })
            .collect();
    }

    // In tree mode, build a parent -> children map over matching processes so roots stay visible.
    let filtered: Vec<&ProcessInfo> = processes.iter().filter(|p| matches(p)).collect();
    let visible_pids: HashMap<u32, &ProcessInfo> = filtered.iter().map(|p| (p.pid, *p)).collect();
    let mut children: HashMap<u32, Vec<&ProcessInfo>> = HashMap::new();
    let mut roots: Vec<&ProcessInfo> = Vec::new();

    for proc in &filtered {
        match proc.ppid {
            Some(ppid) if ppid != proc.pid && visible_pids.contains_key(&ppid) => {
                children.entry(ppid).or_default().push(*proc);
            }
            _ => roots.push(*proc),
        }
    }

    roots.sort_by(|a, b| cmp_proc(a, b));
    for list in children.values_mut() {
        list.sort_by(|a, b| cmp_proc(a, b));
    }

    fn walk<'a>(
        node: &'a ProcessInfo,
        depth: usize,
        prefix: &str,
        is_last: bool,
        children: &HashMap<u32, Vec<&'a ProcessInfo>>,
        out: &mut Vec<ProcessRow>,
    ) {
        let tree_prefix = if depth == 0 {
            String::new()
        } else if is_last {
            format!("{prefix}└─ ")
        } else {
            format!("{prefix}├─ ")
        };

        out.push(ProcessRow {
            info: node.clone(),
            depth,
            tree_prefix,
        });

        if let Some(kids) = children.get(&node.pid) {
            let next_prefix = if depth == 0 {
                String::new()
            } else if is_last {
                format!("{prefix}   ")
            } else {
                format!("{prefix}│  ")
            };
            let last_idx = kids.len().saturating_sub(1);
            for (idx, child) in kids.iter().enumerate() {
                walk(
                    child,
                    depth + 1,
                    &next_prefix,
                    idx == last_idx,
                    children,
                    out,
                );
            }
        }
    }

    let mut out = Vec::with_capacity(filtered.len());
    let last_root = roots.len().saturating_sub(1);
    for (idx, root) in roots.into_iter().enumerate() {
        walk(root, 0, "", idx == last_root, &children, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proc(pid: u32, ppid: Option<u32>, name: &str, cpu: f32, mem: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            ppid,
            uid: Some(501),
            user: "alice".to_string(),
            kind: ProcessKind::Apple,
            nice: 0,
            name: name.to_string(),
            cmd: format!("/usr/bin/{name}"),
            state: ProcessState::Running,
            cpu_pct: cpu,
            cpu_time_secs: 12.5,
            cpu_user_secs: 10.0,
            cpu_sys_secs: 2.5,
            memory_bytes: mem,
            real_memory_bytes: mem,
            peak_memory_bytes: mem,
            wired_memory_bytes: 0,
            virtual_bytes: mem * 2,
            disk_read_bytes: 0,
            disk_write_bytes: 0,
            disk_logical_writes: 0,
            disk_read_bps: 0.0,
            disk_write_bps: 0.0,
            net_rx_bytes: 0,
            net_tx_bytes: 0,
            net_rx_packets: 0,
            net_tx_packets: 0,
            net_rx_bps: 0.0,
            net_tx_bps: 0.0,
            idle_wakeups_total: 0,
            idle_wakeups_per_sec: 0.0,
            interrupt_wakeups_total: 0,
            interrupt_wakeups_per_sec: 0.0,
            billed_energy_nj: 0,
            energy_mw: 0.0,
            energy_impact: 0.0,
            threads: Some(1),
            running_threads: Some(1),
            priority: Some(31),
            open_files: Some(8),
            page_faults: Some(100),
            pageins: Some(0),
            context_switches: Some(50),
            csw_per_sec: 0.0,
            syscalls_mach: Some(10),
            syscalls_unix: Some(20),
            run_time_secs: 10,
        }
    }

    #[test]
    fn ring_buffer_evicts_oldest() {
        let mut rb = RingBuffer::new(3);
        rb.push(1);
        rb.push(2);
        rb.push(3);
        rb.push(4);
        assert_eq!(rb.len(), 3);
        assert_eq!(rb.to_vec(), vec![2, 3, 4]);
    }

    #[test]
    fn flat_process_sort_and_filter() {
        let procs = vec![
            sample_proc(10, Some(1), "alpha", 5.0, 100),
            sample_proc(20, Some(1), "beta", 25.0, 50),
            sample_proc(30, Some(1), "alpha-helper", 15.0, 300),
        ];
        let rows = build_process_rows(
            &procs,
            "alpha",
            ProcessScope::All,
            501,
            ProcessSortKey::Cpu,
            SortOrder::Desc,
            false,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].info.pid, 30);
        assert_eq!(rows[1].info.pid, 10);
    }

    #[test]
    fn tree_process_order_and_depth() {
        let procs = vec![
            sample_proc(1, None, "launchd", 1.0, 100),
            sample_proc(2, Some(1), "parent", 10.0, 200),
            sample_proc(3, Some(2), "child", 2.0, 50),
        ];
        let rows = build_process_rows(
            &procs,
            "",
            ProcessScope::All,
            501,
            ProcessSortKey::Pid,
            SortOrder::Asc,
            true,
        );
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[0].info.pid, rows[0].depth), (1, 0));
        assert_eq!((rows[1].info.pid, rows[1].depth), (2, 1));
        assert_eq!((rows[2].info.pid, rows[2].depth), (3, 2));
        assert!(rows[2].tree_prefix.contains("└─"));
    }

    #[test]
    fn scope_filters_mine_and_system() {
        let mut root_proc = sample_proc(1, None, "launchd", 0.0, 100);
        root_proc.uid = Some(0);
        root_proc.user = "root".to_string();
        root_proc.state = ProcessState::Sleeping;
        let user_proc = sample_proc(100, Some(1), "rtop", 4.5, 200);
        let procs = vec![root_proc, user_proc];

        let mine = build_process_rows(
            &procs,
            "",
            ProcessScope::Mine,
            501,
            ProcessSortKey::Pid,
            SortOrder::Asc,
            false,
        );
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].info.pid, 100);

        let sys = build_process_rows(
            &procs,
            "",
            ProcessScope::System,
            501,
            ProcessSortKey::Pid,
            SortOrder::Asc,
            false,
        );
        assert_eq!(sys.len(), 1);
        assert_eq!(sys[0].info.pid, 1);

        let active = build_process_rows(
            &procs,
            "",
            ProcessScope::Active,
            501,
            ProcessSortKey::Pid,
            SortOrder::Asc,
            false,
        );
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].info.pid, 100);
    }

    #[test]
    fn socket_filtering_and_sorting_works() {
        let socks = vec![
            SystemSocketInfo {
                proto: SocketProto::Tcp4,
                local_addr: "127.0.0.1".to_string(),
                local_port: 8080,
                remote_addr: "*".to_string(),
                remote_port: 0,
                state: SocketState::Listen,
                pid: 42,
                process_name: "node".to_string(),
                user: "alice".to_string(),
                rx_bytes: 0,
                tx_bytes: 0,
            },
            SystemSocketInfo {
                proto: SocketProto::Tcp6,
                local_addr: "::1".to_string(),
                local_port: 54321,
                remote_addr: "::1".to_string(),
                remote_port: 443,
                state: SocketState::Established,
                pid: 99,
                process_name: "Chrome".to_string(),
                user: "alice".to_string(),
                rx_bytes: 4096,
                tx_bytes: 1024,
            },
            SystemSocketInfo {
                proto: SocketProto::Udp4,
                local_addr: "*".to_string(),
                local_port: 5353,
                remote_addr: "*".to_string(),
                remote_port: 0,
                state: SocketState::Bound,
                pid: 12,
                process_name: "mDNSResponder".to_string(),
                user: "_mdnsresponder".to_string(),
                rx_bytes: 500,
                tx_bytes: 500,
            },
        ];

        assert_eq!(socks[1].local_endpoint(), "[::1]:54321");
        assert_eq!(socks[0].remote_endpoint(), "*:*");

        let listen = filter_and_sort_sockets(
            &socks,
            "",
            SocketProtoFilter::Tcp,
            SocketStateFilter::Listen,
            SocketSortKey::State,
            SortOrder::Asc,
        );
        assert_eq!(listen.len(), 1);
        assert_eq!(listen[0].pid, 42);

        let by_proc = filter_and_sort_sockets(
            &socks,
            "mdns",
            SocketProtoFilter::All,
            SocketStateFilter::All,
            SocketSortKey::Pid,
            SortOrder::Asc,
        );
        assert_eq!(by_proc.len(), 1);
        assert_eq!(by_proc[0].local_port, 5353);
    }
}
