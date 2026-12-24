//! Overview dashboard tab: macOS card grid summarizing CPU, memory, I/O, and top processes.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::format::{
    format_bytes, format_freq_mhz, format_pct, format_rate, format_temp, format_watts,
};
use crate::i18n::Strings;
use crate::model::{ProcessInfo, SystemSnapshot};
use crate::ui::cards::{
    card, card_header, core_bar_tile, dual_area_chart, kpi_card, legend_chip, segmented_bar,
    single_area_chart, usage_color,
};

/// Renders the Overview dashboard tab. Clicking a process row triggers `on_select_process`.
pub fn render_overview(
    snapshot: &SystemSnapshot,
    s: &'static Strings,
    on_select_process: impl Fn(u32, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let cpu = &snapshot.cpu;
    let mem = &snapshot.memory;

    let cpu_color = usage_color(cpu.total_usage_pct, cx);
    let mem_pct = mem.used_pct();
    let mem_color = usage_color(mem_pct, cx);

    let hw = &snapshot.hardware;
    let core_summary = match (cpu.perf_cores, cpu.eff_cores, hw.cpu_temp_c) {
        (Some(p), Some(e), Some(t)) => format!("{} ({p}P+{e}E · {})", cpu.brand, format_temp(t)),
        (Some(p), Some(e), None) => format!("{} ({p}P + {e}E)", cpu.brand),
        (_, _, Some(t)) => format!("{} ({})", cpu.brand, format_temp(t)),
        _ => format!("{} ({} {})", cpu.brand, cpu.logical_cores, s.cores),
    };

    let gpu_power_value = hw
        .gpu
        .utilization_pct
        .map(format_pct)
        .or_else(|| {
            hw.power
                .system_watts
                .or(hw.power.soc_watts)
                .map(format_watts)
        })
        .unwrap_or_else(|| s.metric_unavailable.to_string());
    let gpu_power_sub = {
        let mut parts = Vec::new();
        if let Some(w) = hw.power.system_watts.or(hw.power.soc_watts) {
            parts.push(format_watts(w));
        }
        if let Some(mhz) = hw.gpu.frequency_mhz {
            parts.push(format_freq_mhz(mhz));
        }
        if let Some(t) = hw.gpu_temp_c.or(hw.cpu_temp_c) {
            parts.push(format_temp(t));
        }
        if parts.is_empty() {
            hw.gpu.model.clone()
        } else {
            parts.join(" · ")
        }
    };

    let mut top_procs: Vec<&ProcessInfo> = snapshot.processes.iter().collect();
    top_procs.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct));
    top_procs.truncate(8);

    let total_mem_f = mem.total_bytes.max(1) as f32;
    let active_pct = mem.active_bytes as f32 / total_mem_f * 100.0;
    let wired_pct = mem.wired_bytes as f32 / total_mem_f * 100.0;
    let compressed_pct = mem.compressed_bytes as f32 / total_mem_f * 100.0;
    let cached_pct = mem.cached_bytes as f32 / total_mem_f * 100.0;

    let mut top_proc_rows = v_flex().w_full().min_w_0().gap_1();
    for (idx, proc) in top_procs.into_iter().enumerate() {
        let pid = proc.pid;
        let handler = on_select_process.clone();
        top_proc_rows = top_proc_rows.child(
            h_flex()
                .id(("ov-proc", idx))
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .justify_between()
                .gap_2()
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .hover(|el| el.bg(theme.list_hover))
                .on_click(move |_, window, cx| handler(pid, window, cx))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .flex_1()
                        .overflow_hidden()
                        .child(
                            div()
                                .w(px(48.))
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(proc.pid.to_string()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.foreground)
                                .truncate()
                                .child(proc.name.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            div()
                                .w(px(52.))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_right()
                                .text_xs()
                                .font_semibold()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(usage_color(proc.cpu_pct, cx))
                                .child(format_pct(proc.cpu_pct)),
                        )
                        .child(
                            div()
                                .w(px(68.))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_right()
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(format_bytes(proc.memory_bytes)),
                        ),
                ),
        );
    }

    let mut core_strip = h_flex().w_full().min_w_0().flex_wrap().gap_2();
    for core in &cpu.cores {
        core_strip = core_strip.child(core_bar_tile(
            ("ov-core", core.index),
            &core.name,
            core.usage_pct,
            core.frequency_mhz,
            cx,
        ));
    }

    let mut disk_strip = v_flex().w_full().min_w_0().gap_2();
    for (idx, disk) in snapshot.disks.iter().take(4).enumerate() {
        let pct = disk.used_pct();
        disk_strip = disk_strip.child(
            v_flex()
                .w_full()
                .min_w_0()
                .gap_1()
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
                                .truncate()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.foreground)
                                .child(format!("{} ({})", disk.name, disk.mount_point)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .max_w(relative(0.55))
                                .truncate()
                                .text_right()
                                .text_xs()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "{} / {}",
                                    format_bytes(disk.used_bytes),
                                    format_bytes(disk.total_bytes)
                                )),
                        ),
                )
                .child(
                    Progress::new(("ov-disk", idx))
                        .value(pct)
                        .color(usage_color(pct, cx))
                        .xsmall(),
                ),
        );
    }

    v_flex()
        .id("overview-scroll")
        .size_full()
        .min_w_0()
        .overflow_y_scrollbar()
        .p_4()
        .gap_4()
        // Row 1: KPI summary cards
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap_3()
                .child(kpi_card(
                    "kpi-cpu",
                    LucideIcon::Cpu,
                    cpu_color,
                    s.cpu_usage,
                    format_pct(cpu.total_usage_pct),
                    core_summary,
                    Some(cpu.total_usage_pct),
                    cx,
                ))
                .child(kpi_card(
                    "kpi-mem",
                    LucideIcon::MemoryStick,
                    mem_color,
                    s.memory_usage,
                    format_pct(mem_pct),
                    format!(
                        "{} / {} · {}",
                        format_bytes(mem.used_bytes),
                        format_bytes(mem.total_bytes),
                        mem.pressure_level.label(s),
                    ),
                    Some(mem_pct),
                    cx,
                ))
                .child(kpi_card(
                    "kpi-gpu-power",
                    LucideIcon::Zap,
                    theme.magenta,
                    s.tab_gpu_power,
                    gpu_power_value,
                    gpu_power_sub,
                    hw.gpu.utilization_pct,
                    cx,
                ))
                .child(kpi_card(
                    "kpi-net",
                    LucideIcon::Network,
                    theme.cyan,
                    s.network_throughput,
                    format!("↓ {}", format_rate(snapshot.total_net_rx_per_sec)),
                    format!("↑ {}", format_rate(snapshot.total_net_tx_per_sec)),
                    None,
                    cx,
                )),
        )
        // Row 2: CPU History card + Memory Breakdown card
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_4()
                .items_stretch()
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::Cpu,
                            cpu_color,
                            s.cpu_history,
                            Some(
                                format!(
                                    "{:.2} / {:.2} / {:.2}",
                                    cpu.load_avg[0], cpu.load_avg[1], cpu.load_avg[2]
                                )
                                .into(),
                            ),
                            cx,
                        ))
                        .child(single_area_chart(
                            "ov-cpu-chart",
                            snapshot.history.clone(),
                            s.cpu_usage,
                            |p| f64::from(p.cpu_pct),
                            theme.blue,
                            Some((0.0, 100.0)),
                            px(155.),
                            cx,
                        ))
                        .child(core_strip),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::MemoryStick,
                            mem_color,
                            s.memory_breakdown,
                            Some(
                                format!(
                                    "{}: {}",
                                    s.memory_pressure,
                                    format_pct(mem.pressure_pct())
                                )
                                .into(),
                            ),
                            cx,
                        ))
                        .child(segmented_bar(
                            &[
                                (active_pct, theme.blue),
                                (wired_pct, theme.yellow),
                                (compressed_pct, theme.magenta),
                                (cached_pct, theme.green),
                            ],
                            cx,
                        ))
                        .child(
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .gap_2()
                                        .child(
                                            legend_chip(
                                                theme.blue,
                                                s.memory_active,
                                                format_bytes(mem.active_bytes),
                                                cx,
                                            )
                                            .flex_1()
                                            .min_w_0(),
                                        )
                                        .child(
                                            legend_chip(
                                                theme.yellow,
                                                s.memory_wired,
                                                format_bytes(mem.wired_bytes),
                                                cx,
                                            )
                                            .flex_1()
                                            .min_w_0(),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .gap_2()
                                        .child(
                                            legend_chip(
                                                theme.magenta,
                                                s.memory_compressed,
                                                format_bytes(mem.compressed_bytes),
                                                cx,
                                            )
                                            .flex_1()
                                            .min_w_0(),
                                        )
                                        .child(
                                            legend_chip(
                                                theme.green,
                                                s.memory_cached,
                                                format_bytes(mem.cached_bytes),
                                                cx,
                                            )
                                            .flex_1()
                                            .min_w_0(),
                                        ),
                                ),
                        )
                        .child(single_area_chart(
                            "ov-mem-chart",
                            snapshot.history.clone(),
                            s.memory_usage,
                            |p| f64::from(p.mem_pct),
                            theme.magenta,
                            Some((0.0, 100.0)),
                            px(120.),
                            cx,
                        )),
                ),
        )
        // Row 3: Network & Storage card + Top Processes card
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_4()
                .items_stretch()
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::HardDrive,
                            theme.cyan,
                            s.tab_storage_net,
                            Some(
                                format!(
                                    "↓ {}  ↑ {}",
                                    format_rate(snapshot.total_net_rx_per_sec),
                                    format_rate(snapshot.total_net_tx_per_sec),
                                )
                                .into(),
                            ),
                            cx,
                        ))
                        .child(dual_area_chart(
                            "ov-net-chart",
                            snapshot.history.clone(),
                            s.network_download,
                            |p| p.net_rx_kib,
                            theme.cyan,
                            s.network_upload,
                            |p| p.net_tx_kib,
                            theme.green,
                            px(140.),
                            cx,
                        ))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .pt_1()
                                .border_t_1()
                                .border_color(theme.border.opacity(0.45))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(theme.muted_foreground)
                                        .child(s.disk_volumes),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .max_w(relative(0.65))
                                        .truncate()
                                        .text_right()
                                        .text_xs()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.muted_foreground)
                                        .child(format!(
                                            "{} {} · {} {}",
                                            s.disk_read,
                                            format_rate(snapshot.disk_read_bytes_per_sec),
                                            s.disk_write,
                                            format_rate(snapshot.disk_write_bytes_per_sec),
                                        )),
                                ),
                        )
                        .child(disk_strip),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::List,
                            theme.blue,
                            s.cpu_top_processes,
                            Some(
                                format!("{} {}", snapshot.processes.len(), s.processes_count)
                                    .into(),
                            ),
                            cx,
                        ))
                        .child(top_proc_rows),
                ),
        )
}
