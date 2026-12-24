//! CPU tab: full-width CPU history chart, Apple Silicon P/E core grid, and top CPU consumers.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::format::{format_bytes, format_freq_mhz, format_pct, format_temp, format_watts};
use crate::i18n::Strings;
use crate::model::{ProcessInfo, SystemSnapshot};
use crate::ui::cards::{
    card, card_header, core_bar_tile, kpi_card, single_area_chart, temp_color, usage_color,
};

pub fn render_cpu(
    snapshot: &SystemSnapshot,
    s: &'static Strings,
    on_select_process: impl Fn(u32, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let cpu = &snapshot.cpu;
    let hw = &snapshot.hardware;
    let cpu_color = usage_color(cpu.total_usage_pct, cx);

    let topo_value = match (cpu.perf_cores, cpu.eff_cores) {
        (Some(p), Some(e)) => format!("{p}P + {e}E"),
        _ => format!("{} / {}", cpu.physical_cores, cpu.logical_cores),
    };
    let clock_detail = match (hw.pcpu_freq_mhz, hw.ecpu_freq_mhz) {
        (Some(p), Some(e)) => format!("P {} · E {}", format_freq_mhz(p), format_freq_mhz(e)),
        (Some(p), None) => format!("P {}", format_freq_mhz(p)),
        _ => format!("{} ({})", cpu.logical_cores, cpu.arch),
    };
    let power_temp_val = match (hw.power.cpu_watts, hw.cpu_temp_c) {
        (Some(w), Some(t)) => format!("{} · {}", format_watts(w), format_temp(t)),
        (Some(w), None) => format_watts(w),
        (None, Some(t)) => format_temp(t),
        (None, None) => s.metric_unavailable.to_string(),
    };
    let power_temp_accent = hw
        .cpu_temp_c
        .map(|t| temp_color(t, cx))
        .unwrap_or(theme.yellow);

    let mut top_procs: Vec<&ProcessInfo> = snapshot.processes.iter().collect();
    top_procs.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct));
    top_procs.truncate(12);

    let mut core_grid = h_flex().w_full().min_w_0().flex_wrap().gap_2();
    for core in &cpu.cores {
        core_grid = core_grid.child(core_bar_tile(
            ("cpu-core", core.index),
            &core.name,
            core.usage_pct,
            core.frequency_mhz,
            cx,
        ));
    }

    let mut proc_list = v_flex().w_full().min_w_0().gap_1();
    for (idx, proc) in top_procs.into_iter().enumerate() {
        let pid = proc.pid;
        let handler = on_select_process.clone();
        proc_list = proc_list.child(
            h_flex()
                .id(("cpu-top-proc", idx))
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
                                .w(px(66.))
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

    v_flex()
        .id("cpu-scroll")
        .size_full()
        .min_w_0()
        .overflow_y_scrollbar()
        .p_4()
        .gap_4()
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap_3()
                .child(kpi_card(
                    "cpu-kpi-total",
                    LucideIcon::Cpu,
                    cpu_color,
                    s.cpu_usage,
                    format_pct(cpu.total_usage_pct),
                    cpu.brand.clone(),
                    Some(cpu.total_usage_pct),
                    cx,
                ))
                .child(kpi_card(
                    "cpu-kpi-topo",
                    LucideIcon::Layers,
                    theme.cyan,
                    s.perf_eff_cores,
                    topo_value,
                    clock_detail,
                    None,
                    cx,
                ))
                .child(kpi_card(
                    "cpu-kpi-power",
                    LucideIcon::Zap,
                    power_temp_accent,
                    s.power_cpu,
                    power_temp_val,
                    format!(
                        "{}: {}",
                        s.thermal_cpu,
                        hw.cpu_temp_c
                            .map(format_temp)
                            .unwrap_or_else(|| s.metric_unavailable.to_string())
                    ),
                    None,
                    cx,
                ))
                .child(kpi_card(
                    "cpu-kpi-load",
                    LucideIcon::Gauge,
                    theme.green,
                    s.load_average,
                    format!("{:.2}", cpu.load_avg[0]),
                    format!("5m: {:.2}  ·  15m: {:.2}", cpu.load_avg[1], cpu.load_avg[2]),
                    None,
                    cx,
                )),
        )
        .child(
            card(cx)
                .w_full()
                .child(card_header(
                    LucideIcon::Activity,
                    theme.blue,
                    s.cpu_history,
                    Some(format_pct(cpu.total_usage_pct).into()),
                    cx,
                ))
                .child(single_area_chart(
                    "cpu-tab-chart",
                    snapshot.history.clone(),
                    s.cpu_usage,
                    |p| f64::from(p.cpu_pct),
                    theme.blue,
                    Some((0.0, 100.0)),
                    px(210.),
                    cx,
                )),
        )
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_4()
                .items_start()
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::Cpu,
                            theme.cyan,
                            s.cpu_per_core,
                            Some(format!("{} {}", cpu.cores.len(), s.cores).into()),
                            cx,
                        ))
                        .child(core_grid),
                )
                .child(
                    card(cx)
                        .w(px(330.))
                        .max_w(relative(0.45))
                        .min_w(px(230.))
                        .flex_shrink_0()
                        .child(card_header(
                            LucideIcon::List,
                            cpu_color,
                            s.cpu_top_processes,
                            None,
                            cx,
                        ))
                        .child(proc_list),
                ),
        )
}
