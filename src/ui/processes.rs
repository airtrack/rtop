//! Processes tab: macOS Activity Monitor-aligned virtualized process table and inspector panel.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollableMask, Scrollbar};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, h_resizable, resizable_panel,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::{
    format_bytes, format_count, format_cpu_time, format_duration, format_energy_impact,
    format_energy_mw, format_energy_nj, format_pct, format_rate, format_rate_count,
};
use crate::i18n::Strings;
use crate::model::{
    ProcessColumnPreset, ProcessInfo, ProcessKind, ProcessRow, ProcessScope, ProcessSortKey,
    ProcessState, SortOrder,
};
use crate::ui::RtopApp;
use crate::ui::cards::{card, card_header, key_value_row, usage_color};

pub const PROCESS_ROW_HEIGHT: Pixels = px(30.);

#[derive(Clone, Copy)]
struct ColResizeDrag(ProcessColumn);

impl Render for ColResizeDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ProcessColumn {
    Name,
    Cpu,
    CpuTime,
    Threads,
    IdleWakeups,
    IntWakeups,
    Csw,
    State,
    Memory,
    RealMem,
    PeakMem,
    VirtualMem,
    Faults,
    EnergyImpact,
    EnergyPower,
    BilledEnergy,
    DiskReadRate,
    DiskWriteRate,
    DiskReadTotal,
    DiskWriteTotal,
    DiskLogicalWrites,
    NetRxRate,
    NetTxRate,
    NetRxBytes,
    NetTxBytes,
    NetRxPackets,
    NetTxPackets,
    Pid,
    User,
    Kind,
}

const COLS_OVERVIEW: &[ProcessColumn] = &[
    ProcessColumn::Name,
    ProcessColumn::Cpu,
    ProcessColumn::CpuTime,
    ProcessColumn::Memory,
    ProcessColumn::Threads,
    ProcessColumn::IdleWakeups,
    ProcessColumn::Pid,
    ProcessColumn::User,
    ProcessColumn::Kind,
];

const COLS_CPU: &[ProcessColumn] = &[
    ProcessColumn::Name,
    ProcessColumn::Cpu,
    ProcessColumn::CpuTime,
    ProcessColumn::Threads,
    ProcessColumn::IdleWakeups,
    ProcessColumn::Csw,
    ProcessColumn::State,
    ProcessColumn::Pid,
    ProcessColumn::User,
    ProcessColumn::Kind,
];

const COLS_MEMORY: &[ProcessColumn] = &[
    ProcessColumn::Name,
    ProcessColumn::Memory,
    ProcessColumn::RealMem,
    ProcessColumn::PeakMem,
    ProcessColumn::VirtualMem,
    ProcessColumn::Faults,
    ProcessColumn::Threads,
    ProcessColumn::Pid,
    ProcessColumn::User,
    ProcessColumn::Kind,
];

const COLS_ENERGY: &[ProcessColumn] = &[
    ProcessColumn::Name,
    ProcessColumn::EnergyImpact,
    ProcessColumn::EnergyPower,
    ProcessColumn::BilledEnergy,
    ProcessColumn::Cpu,
    ProcessColumn::IdleWakeups,
    ProcessColumn::IntWakeups,
    ProcessColumn::Pid,
    ProcessColumn::User,
    ProcessColumn::Kind,
];

const COLS_DISK: &[ProcessColumn] = &[
    ProcessColumn::Name,
    ProcessColumn::DiskReadRate,
    ProcessColumn::DiskWriteRate,
    ProcessColumn::DiskReadTotal,
    ProcessColumn::DiskWriteTotal,
    ProcessColumn::DiskLogicalWrites,
    ProcessColumn::Pid,
    ProcessColumn::User,
    ProcessColumn::Kind,
];

const COLS_NETWORK: &[ProcessColumn] = &[
    ProcessColumn::Name,
    ProcessColumn::NetRxRate,
    ProcessColumn::NetTxRate,
    ProcessColumn::NetRxBytes,
    ProcessColumn::NetTxBytes,
    ProcessColumn::NetRxPackets,
    ProcessColumn::NetTxPackets,
    ProcessColumn::Pid,
    ProcessColumn::User,
    ProcessColumn::Kind,
];

fn columns_for_preset(preset: ProcessColumnPreset) -> &'static [ProcessColumn] {
    match preset {
        ProcessColumnPreset::Overview => COLS_OVERVIEW,
        ProcessColumnPreset::Cpu => COLS_CPU,
        ProcessColumnPreset::Memory => COLS_MEMORY,
        ProcessColumnPreset::Energy => COLS_ENERGY,
        ProcessColumnPreset::Disk => COLS_DISK,
        ProcessColumnPreset::Network => COLS_NETWORK,
    }
}

impl ProcessColumn {
    fn id(self) -> &'static str {
        match self {
            Self::Name => "col-name",
            Self::Cpu => "col-cpu",
            Self::CpuTime => "col-cpu-time",
            Self::Threads => "col-threads",
            Self::IdleWakeups => "col-idle-wkup",
            Self::IntWakeups => "col-int-wkup",
            Self::Csw => "col-csw",
            Self::State => "col-state",
            Self::Memory => "col-mem",
            Self::RealMem => "col-real-mem",
            Self::PeakMem => "col-peak-mem",
            Self::VirtualMem => "col-virt-mem",
            Self::Faults => "col-faults",
            Self::EnergyImpact => "col-energy-impact",
            Self::EnergyPower => "col-energy-power",
            Self::BilledEnergy => "col-billed-energy",
            Self::DiskReadRate => "col-disk-r-rate",
            Self::DiskWriteRate => "col-disk-w-rate",
            Self::DiskReadTotal => "col-disk-r-total",
            Self::DiskWriteTotal => "col-disk-w-total",
            Self::DiskLogicalWrites => "col-disk-log-wr",
            Self::NetRxRate => "col-net-rx-rate",
            Self::NetTxRate => "col-net-tx-rate",
            Self::NetRxBytes => "col-net-rx-bytes",
            Self::NetTxBytes => "col-net-tx-bytes",
            Self::NetRxPackets => "col-net-rx-pkts",
            Self::NetTxPackets => "col-net-tx-pkts",
            Self::Pid => "col-pid",
            Self::User => "col-user",
            Self::Kind => "col-kind",
        }
    }

    fn label(self, s: &'static Strings) -> &'static str {
        match self {
            Self::Name => s.col_name,
            Self::Cpu => s.col_cpu,
            Self::CpuTime => s.col_cpu_time,
            Self::Threads => s.col_threads,
            Self::IdleWakeups => s.col_idle_wakeups,
            Self::IntWakeups => s.col_int_wakeups,
            Self::Csw => s.col_csw,
            Self::State => s.col_status,
            Self::Memory => s.col_memory,
            Self::RealMem => s.col_real_mem,
            Self::PeakMem => s.col_peak_mem,
            Self::VirtualMem => s.col_virtual_mem,
            Self::Faults => s.col_faults,
            Self::EnergyImpact => s.col_energy_impact,
            Self::EnergyPower => s.col_energy_power,
            Self::BilledEnergy => s.col_billed_energy,
            Self::DiskReadRate => s.col_disk_read_rate,
            Self::DiskWriteRate => s.col_disk_write_rate,
            Self::DiskReadTotal => s.col_disk_read_total,
            Self::DiskWriteTotal => s.col_disk_write_total,
            Self::DiskLogicalWrites => s.col_disk_logical_writes,
            Self::NetRxRate => s.col_net_rx_rate,
            Self::NetTxRate => s.col_net_tx_rate,
            Self::NetRxBytes => s.col_net_rx_bytes,
            Self::NetTxBytes => s.col_net_tx_bytes,
            Self::NetRxPackets => s.col_net_rx_pkts,
            Self::NetTxPackets => s.col_net_tx_pkts,
            Self::Pid => s.col_pid,
            Self::User => s.col_user,
            Self::Kind => s.col_kind,
        }
    }

    fn sort_key(self) -> ProcessSortKey {
        match self {
            Self::Name => ProcessSortKey::Name,
            Self::Cpu => ProcessSortKey::Cpu,
            Self::CpuTime => ProcessSortKey::CpuTime,
            Self::Threads => ProcessSortKey::Threads,
            Self::IdleWakeups => ProcessSortKey::IdleWakeups,
            Self::IntWakeups => ProcessSortKey::InterruptWakeups,
            Self::Csw => ProcessSortKey::ContextSwitches,
            Self::State => ProcessSortKey::State,
            Self::Memory => ProcessSortKey::Memory,
            Self::RealMem => ProcessSortKey::RealMemory,
            Self::PeakMem => ProcessSortKey::PeakMemory,
            Self::VirtualMem => ProcessSortKey::VirtualMemory,
            Self::Faults => ProcessSortKey::PageFaults,
            Self::EnergyImpact => ProcessSortKey::EnergyImpact,
            Self::EnergyPower => ProcessSortKey::EnergyPower,
            Self::BilledEnergy => ProcessSortKey::BilledEnergy,
            Self::DiskReadRate => ProcessSortKey::DiskReadRate,
            Self::DiskWriteRate => ProcessSortKey::DiskWriteRate,
            Self::DiskReadTotal => ProcessSortKey::DiskReadTotal,
            Self::DiskWriteTotal => ProcessSortKey::DiskWriteTotal,
            Self::DiskLogicalWrites => ProcessSortKey::DiskLogicalWrites,
            Self::NetRxRate => ProcessSortKey::NetRxRate,
            Self::NetTxRate => ProcessSortKey::NetTxRate,
            Self::NetRxBytes => ProcessSortKey::NetRxBytes,
            Self::NetTxBytes => ProcessSortKey::NetTxBytes,
            Self::NetRxPackets => ProcessSortKey::NetRxPackets,
            Self::NetTxPackets => ProcessSortKey::NetTxPackets,
            Self::Pid => ProcessSortKey::Pid,
            Self::User => ProcessSortKey::User,
            Self::Kind => ProcessSortKey::Kind,
        }
    }

    pub(crate) fn default_width(self) -> Pixels {
        match self {
            Self::Name => px(200.),
            Self::Cpu => px(66.),
            Self::CpuTime => px(74.),
            Self::Threads => px(54.),
            Self::IdleWakeups | Self::IntWakeups => px(74.),
            Self::Csw => px(68.),
            Self::State => px(56.),
            Self::Memory | Self::RealMem | Self::PeakMem | Self::VirtualMem => px(82.),
            Self::Faults => px(64.),
            Self::EnergyImpact => px(72.),
            Self::EnergyPower | Self::BilledEnergy => px(76.),
            Self::DiskReadRate | Self::DiskWriteRate => px(78.),
            Self::DiskReadTotal | Self::DiskWriteTotal | Self::DiskLogicalWrites => px(84.),
            Self::NetRxRate | Self::NetTxRate => px(78.),
            Self::NetRxBytes | Self::NetTxBytes => px(84.),
            Self::NetRxPackets | Self::NetTxPackets => px(68.),
            Self::Pid => px(60.),
            Self::User => px(88.),
            Self::Kind => px(56.),
        }
    }

    pub(crate) fn min_width(self) -> Pixels {
        match self {
            Self::Name => px(80.),
            _ => px(44.),
        }
    }

    pub(crate) fn max_width(self) -> Pixels {
        match self {
            Self::Name => px(560.),
            _ => px(280.),
        }
    }

    fn align_right(self) -> bool {
        !matches!(self, Self::Name | Self::User | Self::Kind | Self::State)
    }

    fn render_cell(self, row: &ProcessRow, width: Pixels, s: &'static Strings, cx: &App) -> Div {
        let theme = cx.theme();
        let proc = &row.info;
        let mono = theme.mono_font_family.clone();

        let base = div()
            .w(width)
            .flex_shrink_0()
            .pl_1p5()
            .pr_2p5()
            .truncate()
            .text_xs();

        match self {
            Self::Name => {
                let display_name = if row.tree_prefix.is_empty() {
                    proc.name.clone()
                } else {
                    format!("{}{}", row.tree_prefix, proc.name)
                };
                base.font_medium()
                    .text_color(theme.foreground)
                    .child(display_name)
            }
            Self::Cpu => base
                .text_right()
                .font_semibold()
                .font_family(mono)
                .text_color(usage_color(proc.cpu_pct, cx))
                .child(format_pct(proc.cpu_pct)),
            Self::CpuTime => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_cpu_time(proc.cpu_time_secs)),
            Self::Threads => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(
                    proc.threads
                        .map(|t| t.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                ),
            Self::IdleWakeups => base
                .text_right()
                .font_family(mono)
                .text_color(if proc.idle_wakeups_per_sec >= 50.0 {
                    theme.yellow
                } else {
                    theme.muted_foreground
                })
                .child(format_rate_count(proc.idle_wakeups_per_sec)),
            Self::IntWakeups => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_rate_count(proc.interrupt_wakeups_per_sec)),
            Self::Csw => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_rate_count(proc.csw_per_sec)),
            Self::State => {
                let color = match proc.state {
                    ProcessState::Running => theme.green,
                    ProcessState::Stopped => theme.yellow,
                    ProcessState::Zombie => theme.red,
                    _ => theme.muted_foreground,
                };
                base.text_color(color).child(proc.state.label(s))
            }
            Self::Memory => base
                .text_right()
                .font_family(mono)
                .text_color(theme.foreground)
                .child(format_bytes(proc.memory_bytes)),
            Self::RealMem => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.real_memory_bytes)),
            Self::PeakMem => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.peak_memory_bytes)),
            Self::VirtualMem => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.virtual_bytes)),
            Self::Faults => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(
                    proc.page_faults
                        .map(format_count)
                        .unwrap_or_else(|| "-".to_string()),
                ),
            Self::EnergyImpact => {
                let color = if proc.energy_impact >= 50.0 {
                    theme.red
                } else if proc.energy_impact >= 10.0 {
                    theme.yellow
                } else if proc.energy_impact >= 0.5 {
                    theme.foreground
                } else {
                    theme.muted_foreground
                };
                base.text_right()
                    .font_semibold()
                    .font_family(mono)
                    .text_color(color)
                    .child(format_energy_impact(proc.energy_impact))
            }
            Self::EnergyPower => base
                .text_right()
                .font_family(mono)
                .text_color(if proc.energy_mw >= 100.0 {
                    theme.yellow
                } else {
                    theme.muted_foreground
                })
                .child(format_energy_mw(proc.energy_mw)),
            Self::BilledEnergy => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_energy_nj(proc.billed_energy_nj)),
            Self::DiskReadRate => base
                .text_right()
                .font_family(mono)
                .text_color(if proc.disk_read_bps > 0.0 {
                    theme.blue
                } else {
                    theme.muted_foreground
                })
                .child(format_rate(proc.disk_read_bps)),
            Self::DiskWriteRate => base
                .text_right()
                .font_family(mono)
                .text_color(if proc.disk_write_bps > 0.0 {
                    theme.yellow
                } else {
                    theme.muted_foreground
                })
                .child(format_rate(proc.disk_write_bps)),
            Self::DiskReadTotal => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.disk_read_bytes)),
            Self::DiskWriteTotal => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.disk_write_bytes)),
            Self::DiskLogicalWrites => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.disk_logical_writes)),
            Self::NetRxRate => base
                .text_right()
                .font_family(mono)
                .text_color(if proc.net_rx_bps > 0.0 {
                    theme.cyan
                } else {
                    theme.muted_foreground
                })
                .child(format_rate(proc.net_rx_bps)),
            Self::NetTxRate => base
                .text_right()
                .font_family(mono)
                .text_color(if proc.net_tx_bps > 0.0 {
                    theme.green
                } else {
                    theme.muted_foreground
                })
                .child(format_rate(proc.net_tx_bps)),
            Self::NetRxBytes => base
                .text_right()
                .font_family(mono)
                .text_color(theme.foreground)
                .child(format_bytes(proc.net_rx_bytes)),
            Self::NetTxBytes => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_bytes(proc.net_tx_bytes)),
            Self::NetRxPackets => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_count(proc.net_rx_packets)),
            Self::NetTxPackets => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(format_count(proc.net_tx_packets)),
            Self::Pid => base
                .text_right()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(proc.pid.to_string()),
            Self::User => base
                .text_color(theme.muted_foreground)
                .child(if proc.user.is_empty() {
                    "-".to_string()
                } else {
                    proc.user.clone()
                }),
            Self::Kind => {
                let color = match proc.kind {
                    ProcessKind::Apple => theme.muted_foreground,
                    ProcessKind::Intel => theme.yellow,
                };
                base.font_family(mono)
                    .text_color(color)
                    .child(proc.kind.label())
            }
        }
    }
}

fn table_total_width(app: &RtopApp, columns: &[ProcessColumn]) -> Pixels {
    // Include outer horizontal padding (`px_1p5` on both sides = 12px).
    columns
        .iter()
        .map(|&col| app.column_width(col))
        .fold(px(12.), |acc, w| acc + w)
}

/// Renders the Processes split-pane tab (left virtualized table + summary bar, right inspector).
pub fn render_processes(app: &RtopApp, cx: &mut Context<RtopApp>) -> impl IntoElement {
    let s = app.locale.strings();
    let group_box = cx.theme().group_box;
    let border = cx.theme().border;
    let columns = columns_for_preset(app.process_preset);
    let total_width = table_total_width(app, columns);

    let left_panel = v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .p_3()
        .gap_2()
        .on_drag_move::<ColResizeDrag>(cx.listener(
            |this, e: &DragMoveEvent<ColResizeDrag>, _, cx| {
                let col = e.drag(cx).0;
                this.update_col_resize(col, e.event.position.x, cx);
            },
        ))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.finish_col_resize(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.finish_col_resize(cx)),
        )
        .child(render_toolbar(app, s, cx))
        .child(
            v_flex()
                .w_full()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .bg(group_box)
                .border_1()
                .border_color(border)
                .rounded_xl()
                .overflow_hidden()
                .child(render_table_header(app, columns, total_width, s, cx))
                .child(render_virtual_rows(app, cx))
                .child(render_summary_footer(app, s, cx)),
        );

    let selected = app.selected_process();
    let right_panel = v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .p_3()
        .child(render_inspector(app, selected, s, cx));

    h_resizable("proc-split-pane")
        .child(resizable_panel().child(left_panel))
        .child(
            resizable_panel()
                .size(px(300.))
                .size_range(px(240.)..px(460.))
                .child(right_panel),
        )
}

fn preset_label(preset: ProcessColumnPreset, s: &'static Strings) -> &'static str {
    match preset {
        ProcessColumnPreset::Overview => s.proc_preset_overview,
        ProcessColumnPreset::Cpu => s.proc_preset_cpu,
        ProcessColumnPreset::Memory => s.proc_preset_memory,
        ProcessColumnPreset::Energy => s.proc_preset_energy,
        ProcessColumnPreset::Disk => s.proc_preset_disk,
        ProcessColumnPreset::Network => s.proc_preset_network,
    }
}

fn scope_label(scope: ProcessScope, s: &'static Strings) -> &'static str {
    match scope {
        ProcessScope::All => s.proc_scope_all,
        ProcessScope::Mine => s.proc_scope_mine,
        ProcessScope::Active => s.proc_scope_active,
        ProcessScope::System => s.proc_scope_system,
    }
}

fn render_toolbar(app: &RtopApp, s: &'static Strings, cx: &mut Context<RtopApp>) -> Div {
    let theme = cx.theme();
    let total = app.snapshot.processes.len();
    let shown = app.process_rows.len();
    let count_text = if shown == total {
        format!("{total} {}", s.processes_count)
    } else {
        format!("{shown} / {total}")
    };

    let mut preset_bar = h_flex().min_w_0().flex_wrap().items_center().gap_1();
    for preset in ProcessColumnPreset::ALL {
        let active = app.process_preset == preset;
        let id = SharedString::from(format!("proc-preset-{preset:?}"));
        preset_bar = preset_bar.child(
            Button::new(id)
                .xsmall()
                .label(preset_label(preset, s))
                .with_variant(if active {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_process_preset(preset, cx);
                })),
        );
    }

    let mut scope_bar = h_flex().min_w_0().flex_wrap().items_center().gap_1();
    for scope in ProcessScope::ALL {
        let active = app.process_scope == scope;
        let id = SharedString::from(format!("proc-scope-{scope:?}"));
        scope_bar = scope_bar.child(
            Button::new(id)
                .xsmall()
                .label(scope_label(scope, s))
                .with_variant(if active {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_process_scope(scope, cx);
                })),
        );
    }

    v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div().flex_1().min_w(px(160.)).max_w(px(360.)).child(
                        Input::new(&app.search_input)
                            .small()
                            .cleanable(true)
                            .prefix(Icon::new(LucideIcon::Search).small()),
                    ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .px_2()
                                .py_1()
                                .rounded_md()
                                .bg(theme.muted)
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(count_text),
                        )
                        .child(
                            Button::new("proc-view-flat")
                                .small()
                                .icon(Icon::new(LucideIcon::List).small())
                                .label(s.processes_view_flat)
                                .with_variant(if !app.tree_mode {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_tree_mode(false, cx);
                                })),
                        )
                        .child(
                            Button::new("proc-view-tree")
                                .small()
                                .icon(Icon::new(LucideIcon::ListTree).small())
                                .label(s.processes_view_tree)
                                .with_variant(if app.tree_mode {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Secondary
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_tree_mode(true, cx);
                                })),
                        ),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(preset_bar)
                .child(scope_bar),
        )
}

fn render_table_header(
    app: &RtopApp,
    columns: &[ProcessColumn],
    total_width: Pixels,
    s: &'static Strings,
    cx: &mut Context<RtopApp>,
) -> impl IntoElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let table_head = cx.theme().table_head;
    let border = cx.theme().border;
    let primary = cx.theme().primary;

    let mut header_row = h_flex()
        .w(total_width)
        .min_w_full()
        .flex_shrink_0()
        .items_center()
        .px_1p5();

    for (col_idx, &col) in columns.iter().enumerate() {
        let sort_key = col.sort_key();
        let active = sort_key == app.sort_key;
        let col_w = app.column_width(col);
        let is_resizing = app
            .proc_resizing_col
            .is_some_and(|(active_col, _, _)| active_col == col);
        let arrow = if active {
            match app.sort_order {
                SortOrder::Asc => " ↑",
                SortOrder::Desc => " ↓",
            }
        } else {
            ""
        };
        let divider_color = if is_resizing {
            primary
        } else {
            border.opacity(0.6)
        };

        let sort_area = h_flex()
            .id(col.id())
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .pl_1p5()
            .pr_2p5()
            .py_1p5()
            .text_xs()
            .font_semibold()
            .text_color(if active { fg } else { muted_fg })
            .cursor_pointer()
            .when(col.align_right(), |el| el.justify_end())
            .hover(move |el| el.text_color(fg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_sort(sort_key, cx);
            }))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(format!("{}{arrow}", col.label(s))),
            );

        let resize_handle = div()
            .id(("col-resize", col_idx))
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(7.))
            .flex()
            .items_center()
            .justify_end()
            .pr(px(1.))
            .occlude()
            .cursor_col_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if e.click_count == 2 {
                        this.reset_col_width(col, cx);
                    } else {
                        this.start_col_resize(col, e.position.x, cx);
                    }
                }),
            )
            .on_drag(ColResizeDrag(col), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| *drag)
            })
            .child(
                div()
                    .w(if is_resizing { px(2.) } else { px(1.) })
                    .h(px(14.))
                    .rounded_full()
                    .bg(divider_color)
                    .hover(move |el| el.w(px(2.)).bg(primary)),
            );

        let cell = h_flex()
            .relative()
            .w(col_w)
            .flex_shrink_0()
            .items_center()
            .overflow_hidden()
            .child(sort_area)
            .child(resize_handle);

        header_row = header_row.child(cell);
    }

    h_flex()
        .id("proc-table-head-scroll")
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .overflow_x_scroll()
        .track_scroll(&app.proc_h_scroll)
        .bg(table_head)
        .border_b_1()
        .border_color(border)
        .child(header_row)
}

fn render_virtual_rows(app: &RtopApp, cx: &mut Context<RtopApp>) -> Div {
    let view = cx.entity();
    let item_sizes = app.process_row_sizes.clone();

    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            v_virtual_list(
                view,
                "proc-virtual-list",
                item_sizes,
                |this, range, _, cx| {
                    let s = this.locale.strings();
                    let theme = cx.theme();
                    let selected_pid = this.selected_pid;
                    let columns = columns_for_preset(this.process_preset);
                    let total_width = table_total_width(this, columns);
                    let viewport_w = this.proc_h_scroll.bounds().size.width;
                    let max_scroll = (total_width - viewport_w).max(px(0.));
                    let offset_x = this.proc_h_scroll.offset().x.clamp(-max_scroll, px(0.));

                    range
                        .filter_map(|ix| this.process_rows.get(ix).map(|row| (ix, row)))
                        .map(|(ix, row)| {
                            let pid = row.info.pid;
                            let is_selected = selected_pid == Some(pid);
                            let row_bg = if is_selected {
                                theme.table_active
                            } else if ix % 2 == 1 {
                                theme.table_even
                            } else {
                                theme.transparent
                            };

                            let mut cells = h_flex()
                                .h_full()
                                .w(total_width)
                                .min_w_full()
                                .flex_shrink_0()
                                .items_center()
                                .ml(offset_x)
                                .px_1p5();

                            for &col in columns {
                                let col_w = this.column_width(col);
                                cells = cells.child(col.render_cell(row, col_w, s, cx));
                            }

                            h_flex()
                                .id(("proc-row", ix))
                                .w_full()
                                .min_w_0()
                                .overflow_hidden()
                                .h(PROCESS_ROW_HEIGHT)
                                .items_center()
                                .bg(row_bg)
                                .border_b_1()
                                .border_color(theme.table_row_border.opacity(0.45))
                                .cursor_pointer()
                                .hover(|el| {
                                    if is_selected {
                                        el
                                    } else {
                                        el.bg(theme.table_hover)
                                    }
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.select_process(pid, cx);
                                }))
                                .child(cells)
                        })
                        .collect()
                },
            )
            .track_scroll(&app.proc_scroll)
            .size_full(),
        )
        .child(ScrollableMask::new(Axis::Horizontal, &app.proc_h_scroll))
        .child(Scrollbar::vertical(&app.proc_scroll))
        .child(
            div()
                .absolute()
                .left_0()
                .right(Scrollbar::width())
                .bottom_0()
                .h(Scrollbar::width())
                .child(Scrollbar::horizontal(&app.proc_h_scroll).viewport_from_layout()),
        )
}

/// Activity Monitor-style bottom summary strip aggregating live totals across processes.
fn render_summary_footer(app: &RtopApp, s: &'static Strings, cx: &App) -> Div {
    let theme = cx.theme();
    let snap = &app.snapshot;
    let total_procs = snap.processes.len();
    let total_threads: u64 = snap
        .processes
        .iter()
        .map(|p| u64::from(p.threads.unwrap_or(0)))
        .sum();
    let mono = theme.mono_font_family.clone();

    let stat_chip = |label: &'static str, value: String, color: Hsla| {
        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .text_xs()
            .child(div().text_color(theme.muted_foreground).child(label))
            .child(
                div()
                    .font_semibold()
                    .font_family(mono.clone())
                    .text_color(color)
                    .child(value),
            )
    };

    h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .overflow_hidden()
        .items_center()
        .justify_between()
        .gap_x_4()
        .gap_y_1()
        .px_3()
        .py_1p5()
        .bg(theme.table_head)
        .border_t_1()
        .border_color(theme.border)
        .child(stat_chip(
            s.processes_count,
            total_procs.to_string(),
            theme.foreground,
        ))
        .child(stat_chip(
            s.summary_threads,
            total_threads.to_string(),
            theme.foreground,
        ))
        .child(stat_chip(
            "CPU",
            format_pct(snap.cpu.total_usage_pct),
            usage_color(snap.cpu.total_usage_pct, cx),
        ))
        .child(stat_chip(
            s.memory_usage,
            format!(
                "{} / {}",
                format_bytes(snap.memory.used_bytes),
                format_bytes(snap.memory.total_bytes),
            ),
            theme.magenta,
        ))
        .child(stat_chip(
            s.disk_io,
            format!(
                "R {} · W {}",
                format_rate(snap.disk_read_bytes_per_sec),
                format_rate(snap.disk_write_bytes_per_sec),
            ),
            theme.blue,
        ))
        .child(stat_chip(
            s.proc_preset_network,
            format!(
                "↓ {} · ↑ {}",
                format_rate(snap.total_net_rx_per_sec),
                format_rate(snap.total_net_tx_per_sec),
            ),
            theme.cyan,
        ))
}

fn inspector_section_title(title: &'static str, cx: &App) -> Div {
    div()
        .w_full()
        .min_w_0()
        .truncate()
        .pt_1()
        .text_size(px(11.))
        .font_semibold()
        .text_color(cx.theme().muted_foreground)
        .child(title)
}

fn render_inspector(
    app: &RtopApp,
    selected: Option<&ProcessInfo>,
    s: &'static Strings,
    cx: &mut Context<RtopApp>,
) -> Div {
    let theme = cx.theme();
    let base = card(cx).size_full().min_w_0().overflow_hidden();

    let Some(proc) = selected else {
        return base
            .child(card_header(
                LucideIcon::Terminal,
                theme.blue,
                s.inspector_title,
                None,
                cx,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_4()
                    .text_center()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(s.inspector_empty),
            );
    };

    let pid = proc.pid;
    let ppid_text = proc
        .ppid
        .map(|p| p.to_string())
        .unwrap_or_else(|| "-".to_string());
    let kind_accent = match proc.kind {
        ProcessKind::Apple => theme.cyan,
        ProcessKind::Intel => theme.yellow,
    };
    let priority_text = match proc.priority {
        Some(pri) => format!("{pri} / {}", proc.nice),
        None => format!("- / {}", proc.nice),
    };
    let threads_text = match (proc.threads, proc.running_threads) {
        (Some(t), Some(r)) if r > 0 => format!("{t} ({r} {})", s.proc_state_run),
        (Some(t), _) => t.to_string(),
        _ => "-".to_string(),
    };
    let open_fds_text = match (app.selected_fd_summary.as_ref(), proc.open_files) {
        (Some(fd), _) => format!("{} ({})", fd.total_fds, fd.socket_count),
        (None, Some(n)) => n.to_string(),
        (None, None) => "-".to_string(),
    };

    base.child(card_header(
        LucideIcon::Terminal,
        theme.blue,
        s.inspector_title,
        Some(format!("PID {pid}").into()),
        cx,
    ))
    .child(
        v_flex()
            .id("inspector-scroll")
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .gap_3()
            // Top summary header
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p_3()
                    .gap_1p5()
                    .rounded_lg()
                    .bg(theme.background.opacity(0.6))
                    .border_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_base()
                                    .font_semibold()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(proc.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(kind_accent.opacity(0.14))
                                    .text_size(px(10.))
                                    .font_semibold()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(kind_accent)
                                    .child(proc.kind.label()),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .flex_wrap()
                            .items_center()
                            .gap_x_2()
                            .gap_y_1()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_color(usage_color(proc.cpu_pct, cx))
                                    .child(format!("CPU {}", format_pct(proc.cpu_pct))),
                            )
                            .child(div().text_color(theme.muted_foreground).child("·"))
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_color(theme.magenta)
                                    .child(format_bytes(proc.memory_bytes)),
                            )
                            .child(div().text_color(theme.muted_foreground).child("·"))
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .text_color(theme.muted_foreground)
                                    .child(proc.state.label(s)),
                            ),
                    ),
            )
            // Section 1: Identity
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .child(inspector_section_title(s.inspector_sec_identity, cx))
                    .child(key_value_row(s.col_pid, pid.to_string(), cx))
                    .child(key_value_row(s.inspector_ppid, ppid_text, cx))
                    .child(key_value_row(
                        s.inspector_user,
                        if proc.user.is_empty() {
                            "-".to_string()
                        } else {
                            proc.user.clone()
                        },
                        cx,
                    ))
                    .child(key_value_row(s.inspector_kind, proc.kind.label(), cx))
                    .child(key_value_row(s.inspector_priority, priority_text, cx))
                    .child(key_value_row(
                        s.col_runtime,
                        format_duration(proc.run_time_secs),
                        cx,
                    )),
            )
            // Section 2: CPU & Energy
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .child(inspector_section_title(s.inspector_sec_cpu_energy, cx))
                    .child(key_value_row(
                        s.inspector_cpu_time,
                        format!(
                            "{} ({}/{})",
                            format_cpu_time(proc.cpu_time_secs),
                            format_cpu_time(proc.cpu_user_secs),
                            format_cpu_time(proc.cpu_sys_secs),
                        ),
                        cx,
                    ))
                    .child(key_value_row(s.inspector_threads, threads_text, cx))
                    .child(key_value_row(
                        s.inspector_idle_wakeups,
                        format!(
                            "{}/s ({})",
                            format_rate_count(proc.idle_wakeups_per_sec),
                            format_count(proc.idle_wakeups_total),
                        ),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_int_wakeups,
                        format!(
                            "{}/s ({})",
                            format_rate_count(proc.interrupt_wakeups_per_sec),
                            format_count(proc.interrupt_wakeups_total),
                        ),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_energy_impact,
                        format!(
                            "{} · {}",
                            format_energy_impact(proc.energy_impact),
                            format_energy_mw(proc.energy_mw),
                        ),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_billed_energy,
                        format_energy_nj(proc.billed_energy_nj),
                        cx,
                    ))
                    .when_some(proc.context_switches, |this, csw| {
                        this.child(key_value_row(
                            s.inspector_csw,
                            format!(
                                "{}/s ({})",
                                format_rate_count(proc.csw_per_sec),
                                format_count(csw),
                            ),
                            cx,
                        ))
                    })
                    .when_some(
                        proc.syscalls_mach.zip(proc.syscalls_unix),
                        |this, (mach_sc, unix_sc)| {
                            this.child(key_value_row(
                                s.inspector_syscalls,
                                format!("{} / {}", format_count(mach_sc), format_count(unix_sc)),
                                cx,
                            ))
                        },
                    ),
            )
            // Section 3: Memory
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .child(inspector_section_title(s.inspector_sec_memory, cx))
                    .child(key_value_row(
                        s.inspector_physical_mem,
                        format_bytes(proc.memory_bytes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_real_mem,
                        format_bytes(proc.real_memory_bytes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_peak_mem,
                        format_bytes(proc.peak_memory_bytes),
                        cx,
                    ))
                    .when(proc.wired_memory_bytes > 0, |this| {
                        this.child(key_value_row(
                            s.inspector_wired_mem,
                            format_bytes(proc.wired_memory_bytes),
                            cx,
                        ))
                    })
                    .child(key_value_row(
                        s.inspector_virtual_mem,
                        format_bytes(proc.virtual_bytes),
                        cx,
                    ))
                    .when_some(proc.page_faults, |this, faults| {
                        let pageins = proc.pageins.unwrap_or(0);
                        this.child(key_value_row(
                            s.inspector_faults,
                            format!("{} / {}", format_count(faults), format_count(pageins)),
                            cx,
                        ))
                    }),
            )
            // Section 4: Disk & Network
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .child(inspector_section_title(s.inspector_sec_disk_net, cx))
                    .child(key_value_row(
                        s.inspector_disk_rate,
                        format!(
                            "R {} · W {}",
                            format_rate(proc.disk_read_bps),
                            format_rate(proc.disk_write_bps)
                        ),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_disk_read,
                        format_bytes(proc.disk_read_bytes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_disk_write,
                        format_bytes(proc.disk_write_bytes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_logical_writes,
                        format_bytes(proc.disk_logical_writes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_net_rate,
                        format!(
                            "↓ {} · ↑ {}",
                            format_rate(proc.net_rx_bps),
                            format_rate(proc.net_tx_bps),
                        ),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_net_rx,
                        format!(
                            "{} ({})",
                            format_bytes(proc.net_rx_bytes),
                            format_count(proc.net_rx_packets),
                        ),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_net_tx,
                        format!(
                            "{} ({})",
                            format_bytes(proc.net_tx_bytes),
                            format_count(proc.net_tx_packets),
                        ),
                        cx,
                    ))
                    .child(key_value_row(s.inspector_open_fds, open_fds_text, cx)),
            )
            .when_some(app.selected_fd_summary.as_ref(), |this, fd| {
                let mut port_chips = h_flex().w_full().min_w_0().flex_wrap().gap_1p5();
                if fd.endpoints.is_empty() {
                    port_chips = port_chips.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(s.inspector_no_ports),
                    );
                } else {
                    for ep in fd.endpoints.iter().take(12) {
                        let accent = if ep.listening {
                            theme.green
                        } else {
                            theme.cyan
                        };
                        let label = if ep.listening {
                            format!("{} :{} {}", ep.proto, ep.local_port, s.inspector_listening)
                        } else if ep.remote_port > 0 {
                            format!("{} :{} → :{}", ep.proto, ep.local_port, ep.remote_port)
                        } else {
                            format!("{} :{}", ep.proto, ep.local_port)
                        };
                        port_chips = port_chips.child(
                            div()
                                .max_w_full()
                                .min_w_0()
                                .truncate()
                                .px_2()
                                .py_0p5()
                                .rounded_md()
                                .bg(accent.opacity(0.14))
                                .border_1()
                                .border_color(accent.opacity(0.3))
                                .text_size(px(11.))
                                .font_family(theme.mono_font_family.clone())
                                .text_color(accent)
                                .child(label),
                        );
                    }
                }
                this.child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.muted_foreground)
                                .child(s.inspector_ports),
                        )
                        .child(port_chips),
                )
            })
            .when_some(app.selected_exe_path.as_ref(), |this, path| {
                this.child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.muted_foreground)
                                .child(s.inspector_exe_path),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .line_clamp(4)
                                .text_ellipsis()
                                .p_2()
                                .rounded_lg()
                                .bg(theme.background.opacity(0.65))
                                .border_1()
                                .border_color(theme.border.opacity(0.6))
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.foreground)
                                .child(path.clone()),
                        ),
                )
            })
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_medium()
                            .text_color(theme.muted_foreground)
                            .child(s.inspector_command),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .line_clamp(8)
                            .text_ellipsis()
                            .p_2p5()
                            .rounded_lg()
                            .bg(theme.background.opacity(0.65))
                            .border_1()
                            .border_color(theme.border.opacity(0.6))
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.foreground)
                            .child(proc.cmd.clone()),
                    ),
            )
            .when_some(app.signal_notice.as_ref(), |this, (ok, message)| {
                let accent = if *ok { theme.green } else { theme.red };
                this.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .px_2p5()
                        .py_2()
                        .rounded_lg()
                        .bg(accent.opacity(0.14))
                        .border_1()
                        .border_color(accent.opacity(0.35))
                        .text_xs()
                        .text_color(accent)
                        .child(message.clone()),
                )
            }),
    )
    .child(
        v_flex()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .gap_2()
            .pt_2()
            .border_t_1()
            .border_color(theme.border.opacity(0.6))
            .child(
                Button::new("btn-sigterm")
                    .w_full()
                    .small()
                    .warning()
                    .icon(Icon::new(LucideIcon::OctagonX).small())
                    .label(s.inspector_terminate)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send_signal(pid, false, cx);
                    })),
            )
            .child(
                Button::new("btn-sigkill")
                    .w_full()
                    .small()
                    .danger()
                    .icon(Icon::new(LucideIcon::Skull).small())
                    .label(s.inspector_force_kill)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.send_signal(pid, true, cx);
                    })),
            ),
    )
}
