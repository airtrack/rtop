//! Shared macOS dashboard card primitives, charts, and visual helpers.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::chart::AreaChart;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::format_pct;
use crate::model::{HistoryPoint, MemoryPressureLevel};

/// Returns a semantic utilization color (blue -> amber -> red).
pub fn usage_color(pct: f32, cx: &App) -> Hsla {
    let theme = cx.theme();
    if pct >= 85.0 {
        theme.red
    } else if pct >= 60.0 {
        theme.yellow
    } else {
        theme.blue
    }
}

/// Returns a semantic thermal color (green -> amber -> red).
pub fn temp_color(celsius: f32, cx: &App) -> Hsla {
    let theme = cx.theme();
    if celsius >= 80.0 {
        theme.red
    } else if celsius >= 60.0 {
        theme.yellow
    } else {
        theme.green
    }
}

/// Returns a semantic color for macOS kernel memory pressure.
pub fn pressure_color(level: MemoryPressureLevel, cx: &App) -> Hsla {
    let theme = cx.theme();
    match level {
        MemoryPressureLevel::Normal => theme.green,
        MemoryPressureLevel::Warning => theme.yellow,
        MemoryPressureLevel::Critical => theme.red,
    }
}

/// Base surface for macOS-style dashboard cards.
pub fn card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .min_w_0()
        .overflow_hidden()
        .bg(theme.group_box)
        .border_1()
        .border_color(theme.border)
        .rounded_xl()
        .p_4()
        .gap_3()
}

/// Header row for a dashboard card with an icon badge, title, and optional right-hand detail.
pub fn card_header(
    icon: LucideIcon,
    accent: Hsla,
    title: impl Into<SharedString>,
    trailing: Option<SharedString>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded_md()
                        .bg(accent.opacity(0.14))
                        .text_color(accent)
                        .child(Icon::new(icon).small()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(title.into()),
                ),
        )
        .when_some(trailing, |this, text| {
            this.child(
                div()
                    .min_w_0()
                    .max_w(relative(0.55))
                    .truncate()
                    .text_right()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(text),
            )
        })
}

/// Top-level KPI metric card with value, subtitle, and optional progress bar.
#[allow(clippy::too_many_arguments)]
pub fn kpi_card(
    id: impl Into<ElementId>,
    icon: LucideIcon,
    accent: Hsla,
    title: impl Into<SharedString>,
    value: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    progress_pct: Option<f32>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let id = id.into();
    card(cx)
        .flex_1()
        .min_w(px(170.))
        .gap_2()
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
                        .text_color(theme.muted_foreground)
                        .child(title.into()),
                )
                .child(
                    div()
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded_md()
                        .bg(accent.opacity(0.14))
                        .text_color(accent)
                        .child(Icon::new(icon).small()),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_xl()
                .font_bold()
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.foreground)
                .child(value.into()),
        )
        .when_some(progress_pct, |this, pct| {
            this.child(
                Progress::new((id.clone(), "bar"))
                    .value(pct)
                    .color(accent)
                    .xsmall(),
            )
        })
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .truncate()
                .child(subtitle.into()),
        )
}

/// Single-series live area chart without re-entry animation jitter.
#[allow(clippy::too_many_arguments)]
pub fn single_area_chart(
    id: impl Into<ElementId>,
    history: Vec<HistoryPoint>,
    series_name: &'static str,
    y_fn: impl Fn(&HistoryPoint) -> f64 + 'static,
    color: Hsla,
    y_domain: Option<(f64, f64)>,
    height: Pixels,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    if history.len() < 2 {
        return div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .h(height)
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child("...");
    }

    let fill = linear_gradient(
        0.,
        linear_color_stop(color.opacity(0.32), 1.),
        linear_color_stop(color.opacity(0.02), 0.),
    );

    let mut chart = AreaChart::new(history)
        .id(id)
        .appear(false)
        .x(|p: &HistoryPoint| SharedString::from(format!("#{}", p.tick)))
        .y(y_fn)
        .name(series_name)
        .stroke(color)
        .fill(fill)
        .linear()
        .x_axis(false)
        .y_axis(true)
        .y_tick_count(4)
        .grid(true);

    if let Some((min, max)) = y_domain {
        chart = chart
            .y_domain(min, max)
            .y_tick_format(|v| format!("{v:.0}%"));
    }

    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .h(height)
        .child(chart)
}

/// Dual-series live area chart for paired metrics such as Download/Upload or Read/Write.
#[allow(clippy::too_many_arguments)]
pub fn dual_area_chart(
    id: impl Into<ElementId>,
    history: Vec<HistoryPoint>,
    name_a: &'static str,
    y_a: impl Fn(&HistoryPoint) -> f64 + 'static,
    color_a: Hsla,
    name_b: &'static str,
    y_b: impl Fn(&HistoryPoint) -> f64 + 'static,
    color_b: Hsla,
    height: Pixels,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    if history.len() < 2 {
        return div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .h(height)
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child("...");
    }

    let fill_a = linear_gradient(
        0.,
        linear_color_stop(color_a.opacity(0.28), 1.),
        linear_color_stop(color_a.opacity(0.02), 0.),
    );
    let fill_b = linear_gradient(
        0.,
        linear_color_stop(color_b.opacity(0.24), 1.),
        linear_color_stop(color_b.opacity(0.02), 0.),
    );

    let chart = AreaChart::new(history)
        .id(id)
        .appear(false)
        .x(|p: &HistoryPoint| SharedString::from(format!("#{}", p.tick)))
        .y(y_a)
        .name(name_a)
        .stroke(color_a)
        .fill(fill_a)
        .linear()
        .y(y_b)
        .name(name_b)
        .stroke(color_b)
        .fill(fill_b)
        .linear()
        .x_axis(false)
        .y_axis(true)
        .y_tick_count(4)
        .y_tick_format(|v| {
            if v >= 1024.0 {
                format!("{:.1}M", v / 1024.0)
            } else {
                format!("{v:.0}K")
            }
        })
        .grid(true);

    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .h(height)
        .child(chart)
}

/// Multi-series live area chart for hardware power (CPU W, GPU W, System/Total W).
pub fn watts_area_chart(
    id: impl Into<ElementId>,
    history: Vec<HistoryPoint>,
    label_total: &'static str,
    label_cpu: &'static str,
    label_gpu: &'static str,
    height: Pixels,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    if history.len() < 2 {
        return div()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .h(height)
            .flex()
            .items_center()
            .justify_center()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child("...");
    }

    let c_total = theme.yellow;
    let c_cpu = theme.blue;
    let c_gpu = theme.magenta;

    let fill_total = linear_gradient(
        0.,
        linear_color_stop(c_total.opacity(0.24), 1.),
        linear_color_stop(c_total.opacity(0.02), 0.),
    );
    let fill_cpu = linear_gradient(
        0.,
        linear_color_stop(c_cpu.opacity(0.22), 1.),
        linear_color_stop(c_cpu.opacity(0.02), 0.),
    );
    let fill_gpu = linear_gradient(
        0.,
        linear_color_stop(c_gpu.opacity(0.22), 1.),
        linear_color_stop(c_gpu.opacity(0.02), 0.),
    );

    let chart = AreaChart::new(history)
        .id(id)
        .appear(false)
        .x(|p: &HistoryPoint| SharedString::from(format!("#{}", p.tick)))
        .y(|p: &HistoryPoint| f64::from(p.total_watts))
        .name(label_total)
        .stroke(c_total)
        .fill(fill_total)
        .linear()
        .y(|p: &HistoryPoint| f64::from(p.cpu_watts))
        .name(label_cpu)
        .stroke(c_cpu)
        .fill(fill_cpu)
        .linear()
        .y(|p: &HistoryPoint| f64::from(p.gpu_watts))
        .name(label_gpu)
        .stroke(c_gpu)
        .fill(fill_gpu)
        .linear()
        .x_axis(false)
        .y_axis(true)
        .y_tick_count(4)
        .y_tick_format(|v| format!("{v:.1}W"))
        .grid(true);

    div()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .h(height)
        .child(chart)
}

/// Multi-segment horizontal breakdown bar modeled after macOS storage/memory bars.
pub fn segmented_bar(segments: &[(f32, Hsla)], cx: &App) -> Div {
    let theme = cx.theme();
    let mut bar = h_flex()
        .w_full()
        .min_w_0()
        .h(px(10.))
        .rounded_full()
        .overflow_hidden()
        .bg(theme.muted)
        .gap(px(1.));

    for &(pct, color) in segments {
        let clamped = pct.clamp(0.0, 100.0);
        if clamped > 0.3 {
            bar = bar.child(div().h_full().w(relative(clamped / 100.0)).bg(color));
        }
    }
    bar
}

/// Compact color-dot legend item with label and formatted metric value.
pub fn legend_chip(
    dot_color: Hsla,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .justify_between()
        .gap_2()
        .px_2p5()
        .py_1p5()
        .rounded_lg()
        .bg(theme.background.opacity(0.55))
        .border_1()
        .border_color(theme.border.opacity(0.6))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(8.))
                        .rounded_full()
                        .bg(dot_color),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label.into()),
                ),
        )
        .child(
            div()
                .min_w_0()
                .max_w(relative(0.6))
                .truncate()
                .text_right()
                .text_xs()
                .font_semibold()
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.foreground)
                .child(value.into()),
        )
}

/// Aligned label / value row for inspector and summary cards.
pub fn key_value_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    h_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .justify_between()
        .gap_2()
        .py_1()
        .border_b_1()
        .border_color(theme.border.opacity(0.45))
        .child(
            div()
                .min_w_0()
                .max_w(relative(0.5))
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(label.into()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .truncate()
                .text_xs()
                .font_medium()
                .font_family(theme.mono_font_family.clone())
                .text_color(theme.foreground)
                .child(value.into()),
        )
}

/// Compact per-core bar tile used inside CPU cards.
pub fn core_bar_tile(
    id: impl Into<ElementId>,
    name: &str,
    usage_pct: f32,
    freq_mhz: u64,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let color = usage_color(usage_pct, cx);
    let freq_text = if freq_mhz > 0 {
        format!("{:.2} GHz", freq_mhz as f64 / 1000.0)
    } else {
        String::new()
    };

    v_flex()
        .min_w(px(96.))
        .flex_1()
        .overflow_hidden()
        .p_2()
        .gap_1p5()
        .rounded_lg()
        .bg(theme.background.opacity(0.55))
        .border_1()
        .border_color(theme.border.opacity(0.55))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .justify_between()
                .gap_1()
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_xs()
                        .font_semibold()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.foreground)
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(color)
                        .child(format_pct(usage_pct)),
                ),
        )
        .child(Progress::new(id).value(usage_pct).color(color).xsmall())
        .when(!freq_text.is_empty(), |this| {
            this.child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .text_size(px(10.))
                    .font_family(theme.mono_font_family.clone())
                    .child(freq_text),
            )
        })
}
