//! Memory tab: macOS virtual memory breakdown, history chart, and top memory processes.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::format::{format_bytes, format_pct};
use crate::i18n::Strings;
use crate::model::{ProcessInfo, SystemSnapshot};
use crate::ui::cards::{
    card, card_header, kpi_card, legend_chip, pressure_color, segmented_bar, single_area_chart,
    usage_color,
};

pub fn render_memory(
    snapshot: &SystemSnapshot,
    s: &'static Strings,
    on_select_process: impl Fn(u32, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let mem = &snapshot.memory;
    let used_pct = mem.used_pct();
    let pressure = mem.pressure_pct();
    let total_f = mem.total_bytes.max(1) as f32;

    let active_pct = mem.active_bytes as f32 / total_f * 100.0;
    let wired_pct = mem.wired_bytes as f32 / total_f * 100.0;
    let compressed_pct = mem.compressed_bytes as f32 / total_f * 100.0;
    let cached_pct = mem.cached_bytes as f32 / total_f * 100.0;

    let mut top_procs: Vec<&ProcessInfo> = snapshot.processes.iter().collect();
    top_procs.sort_by_key(|p| std::cmp::Reverse(p.memory_bytes));
    top_procs.truncate(12);

    let mut proc_rows = v_flex().w_full().min_w_0().gap_1();
    for (idx, proc) in top_procs.into_iter().enumerate() {
        let pid = proc.pid;
        let handler = on_select_process.clone();
        proc_rows = proc_rows.child(
            h_flex()
                .id(("mem-top-proc", idx))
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
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_right()
                        .text_xs()
                        .font_semibold()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.magenta)
                        .child(format_bytes(proc.memory_bytes)),
                ),
        );
    }

    v_flex()
        .id("memory-scroll")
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
                    "mem-kpi-used",
                    LucideIcon::MemoryStick,
                    usage_color(used_pct, cx),
                    s.memory_usage,
                    format_bytes(mem.used_bytes),
                    format!(
                        "{} / {}",
                        format_pct(used_pct),
                        format_bytes(mem.total_bytes)
                    ),
                    Some(used_pct),
                    cx,
                ))
                .child(kpi_card(
                    "mem-kpi-avail",
                    LucideIcon::Server,
                    theme.green,
                    s.memory_available,
                    format_bytes(mem.available_bytes),
                    format!("{}: {}", s.memory_cached, format_bytes(mem.cached_bytes)),
                    None,
                    cx,
                ))
                .child(kpi_card(
                    "mem-kpi-pressure",
                    LucideIcon::Gauge,
                    pressure_color(mem.pressure_level, cx),
                    s.memory_pressure,
                    mem.pressure_level.label(s),
                    format!(
                        "{} · {}: {}",
                        format_pct(pressure),
                        s.memory_compressed,
                        format_bytes(mem.compressed_bytes)
                    ),
                    Some(pressure),
                    cx,
                ))
                .child(kpi_card(
                    "mem-kpi-swap",
                    LucideIcon::HardDrive,
                    theme.yellow,
                    s.memory_swap,
                    format_bytes(mem.swap_used_bytes),
                    format!("/ {}", format_bytes(mem.swap_total_bytes)),
                    Some(mem.swap_pct()),
                    cx,
                )),
        )
        .child(
            card(cx)
                .w_full()
                .child(card_header(
                    LucideIcon::MemoryStick,
                    theme.magenta,
                    s.memory_breakdown,
                    Some(
                        format!(
                            "{} / {}",
                            format_bytes(mem.used_bytes),
                            format_bytes(mem.total_bytes)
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
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            legend_chip(
                                theme.blue,
                                s.memory_active,
                                format_bytes(mem.active_bytes),
                                cx,
                            )
                            .flex_1()
                            .min_w(px(145.)),
                        )
                        .child(
                            legend_chip(
                                theme.yellow,
                                s.memory_wired,
                                format_bytes(mem.wired_bytes),
                                cx,
                            )
                            .flex_1()
                            .min_w(px(145.)),
                        )
                        .child(
                            legend_chip(
                                theme.magenta,
                                s.memory_compressed,
                                format_bytes(mem.compressed_bytes),
                                cx,
                            )
                            .flex_1()
                            .min_w(px(145.)),
                        )
                        .child(
                            legend_chip(
                                theme.green,
                                s.memory_cached,
                                format_bytes(mem.cached_bytes),
                                cx,
                            )
                            .flex_1()
                            .min_w(px(145.)),
                        ),
                ),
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
                            LucideIcon::Activity,
                            theme.magenta,
                            s.memory_history,
                            Some(format_pct(used_pct).into()),
                            cx,
                        ))
                        .child(single_area_chart(
                            "mem-tab-chart",
                            snapshot.history.clone(),
                            s.memory_usage,
                            |p| f64::from(p.mem_pct),
                            theme.magenta,
                            Some((0.0, 100.0)),
                            px(230.),
                            cx,
                        )),
                )
                .child(
                    card(cx)
                        .w(px(330.))
                        .max_w(relative(0.45))
                        .min_w(px(220.))
                        .flex_shrink_0()
                        .child(card_header(
                            LucideIcon::List,
                            theme.blue,
                            s.memory_top_processes,
                            None,
                            cx,
                        ))
                        .child(proc_rows),
                ),
        )
}
