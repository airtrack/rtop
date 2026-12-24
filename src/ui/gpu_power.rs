//! GPU & Power tab: Apple Silicon GPU utilization, IOReport power, DVFS clocks, thermals, and fans.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::{format_bytes, format_freq_mhz, format_pct, format_temp, format_watts};
use crate::i18n::Strings;
use crate::model::{BatteryInfo, SystemSnapshot};
use crate::ui::cards::{
    card, card_header, key_value_row, kpi_card, legend_chip, single_area_chart, temp_color,
    usage_color, watts_area_chart,
};

pub fn render_gpu_power(
    snapshot: &SystemSnapshot,
    s: &'static Strings,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let hw = &snapshot.hardware;
    let gpu = &hw.gpu;
    let power = &hw.power;

    let gpu_util = gpu.utilization_pct.unwrap_or(0.0);
    let gpu_val = gpu
        .utilization_pct
        .map(format_pct)
        .unwrap_or_else(|| s.metric_unavailable.to_string());
    let gpu_sub = match gpu.frequency_mhz {
        Some(mhz) => format!("{} · {}", gpu.model, format_freq_mhz(mhz)),
        None => gpu.model.clone(),
    };

    let headline_watts = power.system_watts.or(power.soc_watts);
    let power_val = headline_watts
        .map(format_watts)
        .unwrap_or_else(|| s.metric_unavailable.to_string());
    let power_sub = format!(
        "CPU {} · GPU {} · ANE {}",
        power
            .cpu_watts
            .map(format_watts)
            .unwrap_or_else(|| "-".to_string()),
        power
            .gpu_watts
            .map(format_watts)
            .unwrap_or_else(|| "-".to_string()),
        power
            .ane_watts
            .map(format_watts)
            .unwrap_or_else(|| "-".to_string()),
    );

    let hottest_temp = hw
        .cpu_temp_c
        .or_else(|| hw.sensors.first().map(|t| t.celsius));
    let temp_val = hottest_temp
        .map(format_temp)
        .unwrap_or_else(|| s.metric_unavailable.to_string());
    let temp_accent = hottest_temp
        .map(|t| temp_color(t, cx))
        .unwrap_or(theme.green);
    let temp_sub = match hw.gpu_temp_c {
        Some(g) => format!("{}: {}", s.thermal_gpu, format_temp(g)),
        None => format!("{} {}", hw.sensors.len(), s.thermal_sensors),
    };

    let fourth_kpi = if let Some(batt) = &hw.battery {
        let icon = if batt.is_charging {
            LucideIcon::BatteryCharging
        } else {
            LucideIcon::Battery
        };
        let state = battery_state_label(batt, s);
        let detail = match batt.health_pct {
            Some(h) => format!("{state} · {}: {}", s.battery_health, format_pct(h)),
            None => state.to_string(),
        };
        kpi_card(
            "gp-kpi-batt",
            icon,
            if batt.charge_pct < 20.0 {
                theme.red
            } else {
                theme.green
            },
            s.battery_title,
            format_pct(batt.charge_pct),
            detail,
            Some(batt.charge_pct),
            cx,
        )
    } else if let Some(fan) = hw.fans.first() {
        kpi_card(
            "gp-kpi-fan",
            LucideIcon::Fan,
            theme.cyan,
            s.cooling_fans,
            format!("{} RPM", fan.actual_rpm),
            format!("{}–{} RPM", fan.min_rpm, fan.max_rpm),
            Some(fan.speed_pct()),
            cx,
        )
    } else {
        let cluster_val = match (hw.pcpu_freq_mhz, hw.ecpu_freq_mhz) {
            (Some(p), Some(e)) => format!("{} / {}", format_freq_mhz(p), format_freq_mhz(e)),
            (Some(p), None) => format_freq_mhz(p),
            (None, Some(e)) => format_freq_mhz(e),
            (None, None) => s.cooling_fanless.to_string(),
        };
        kpi_card(
            "gp-kpi-cooling",
            LucideIcon::Wind,
            theme.cyan,
            s.cooling_fans,
            cluster_val,
            s.cooling_fanless,
            None,
            cx,
        )
    };

    // Cluster clocks section
    let clock_rows = v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(cluster_clock_row(
            "clk-pcpu",
            s.cluster_pcpu,
            hw.pcpu_freq_mhz,
            hw.pcpu_max_mhz,
            hw.pcpu_active_pct,
            theme.blue,
            s,
            cx,
        ))
        .child(cluster_clock_row(
            "clk-ecpu",
            s.cluster_ecpu,
            hw.ecpu_freq_mhz,
            hw.ecpu_max_mhz,
            hw.ecpu_active_pct,
            theme.green,
            s,
            cx,
        ))
        .child(cluster_clock_row(
            "clk-gpu",
            s.gpu_frequency,
            gpu.frequency_mhz,
            gpu.max_frequency_mhz,
            gpu.utilization_pct,
            theme.magenta,
            s,
            cx,
        ));

    // Power domain chips
    let power_grid = v_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap_2()
                .child(
                    legend_chip(theme.blue, s.power_cpu, opt_watts(power.cpu_watts, s), cx)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    legend_chip(
                        theme.magenta,
                        s.power_gpu,
                        opt_watts(power.gpu_watts, s),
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
                    legend_chip(theme.cyan, s.power_ane, opt_watts(power.ane_watts, s), cx)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    legend_chip(
                        theme.green,
                        s.power_dram,
                        opt_watts(power.dram_watts, s),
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
                    legend_chip(theme.yellow, s.power_soc, opt_watts(power.soc_watts, s), cx)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    legend_chip(
                        theme.red,
                        s.power_total,
                        opt_watts(power.system_watts, s),
                        cx,
                    )
                    .flex_1()
                    .min_w_0(),
                ),
        );

    // Fans + battery + sensors card content
    let mut cooling_section = v_flex().w_full().min_w_0().gap_2();
    if hw.fans.is_empty() {
        cooling_section = cooling_section.child(
            div()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(theme.background.opacity(0.55))
                .border_1()
                .border_color(theme.border.opacity(0.55))
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(s.cooling_fanless),
        );
    } else {
        for fan in &hw.fans {
            let pct = fan.speed_pct();
            cooling_section = cooling_section.child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p_2p5()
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
                            .gap_2()
                            .text_xs()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(format!("Fan #{}", fan.index)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w(relative(0.7))
                                    .truncate()
                                    .text_right()
                                    .font_semibold()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.cyan)
                                    .child(format!(
                                        "{} RPM ({}–{})",
                                        fan.actual_rpm, fan.min_rpm, fan.max_rpm
                                    )),
                            ),
                    )
                    .child(
                        Progress::new(("fan-bar", fan.index))
                            .value(pct)
                            .color(theme.cyan)
                            .xsmall(),
                    ),
            );
        }
    }

    if let Some(batt) = &hw.battery {
        cooling_section = cooling_section.child(
            v_flex()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .p_2p5()
                .gap_1()
                .rounded_lg()
                .bg(theme.background.opacity(0.55))
                .border_1()
                .border_color(theme.border.opacity(0.55))
                .child(key_value_row(
                    s.battery_title,
                    format!(
                        "{} ({})",
                        format_pct(batt.charge_pct),
                        battery_state_label(batt, s)
                    ),
                    cx,
                ))
                .when_some(batt.health_pct, |this, h| {
                    this.child(key_value_row(s.battery_health, format_pct(h), cx))
                })
                .when_some(batt.cycle_count, |this, c| {
                    this.child(key_value_row(s.battery_cycles, c.to_string(), cx))
                })
                .when_some(batt.adapter_watts, |this, w| {
                    this.child(key_value_row(s.battery_adapter, format_watts(w), cx))
                }),
        );
    }

    let mut sensor_rows = v_flex().w_full().min_w_0().gap_1p5();
    if hw.sensors.is_empty() {
        sensor_rows = sensor_rows.child(
            div()
                .w_full()
                .min_w_0()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(s.metric_unavailable),
        );
    } else {
        for (idx, sensor) in hw.sensors.iter().take(12).enumerate() {
            let color = temp_color(sensor.celsius, cx);
            let bar_pct = ((sensor.celsius - 20.0) / 85.0 * 100.0).clamp(0.0, 100.0);
            sensor_rows = sensor_rows.child(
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
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .truncate()
                                    .child(sensor.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .font_semibold()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(color)
                                    .child(format_temp(sensor.celsius)),
                            ),
                    )
                    .child(
                        Progress::new(("temp-sensor", idx))
                            .value(bar_pct)
                            .color(color)
                            .xsmall(),
                    ),
            );
        }
    }

    v_flex()
        .id("gpu-power-scroll")
        .size_full()
        .min_w_0()
        .overflow_y_scrollbar()
        .p_4()
        .gap_4()
        // Row 1: Hardware KPI strip
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .flex_wrap()
                .gap_3()
                .child(kpi_card(
                    "gp-kpi-gpu",
                    LucideIcon::Sparkles,
                    usage_color(gpu_util, cx),
                    s.gpu_utilization,
                    gpu_val,
                    gpu_sub,
                    gpu.utilization_pct,
                    cx,
                ))
                .child(kpi_card(
                    "gp-kpi-power",
                    LucideIcon::Zap,
                    theme.yellow,
                    s.power_total,
                    power_val,
                    power_sub,
                    None,
                    cx,
                ))
                .child(kpi_card(
                    "gp-kpi-temp",
                    LucideIcon::Thermometer,
                    temp_accent,
                    s.thermal_cpu,
                    temp_val,
                    temp_sub,
                    hottest_temp.map(|t| ((t - 20.0) / 85.0 * 100.0).clamp(0.0, 100.0)),
                    cx,
                ))
                .child(fourth_kpi),
        )
        // Row 2: GPU History + Power History charts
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
                            LucideIcon::Sparkles,
                            theme.magenta,
                            s.gpu_history,
                            Some(gpu.model.clone().into()),
                            cx,
                        ))
                        .child(single_area_chart(
                            "gp-gpu-chart",
                            snapshot.history.clone(),
                            s.gpu_utilization,
                            |p| f64::from(p.gpu_pct),
                            theme.magenta,
                            Some((0.0, 100.0)),
                            px(180.),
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
                                        theme.magenta,
                                        s.gpu_renderer,
                                        gpu.renderer_pct
                                            .map(format_pct)
                                            .unwrap_or_else(|| s.metric_unavailable.to_string()),
                                        cx,
                                    )
                                    .flex_1()
                                    .min_w(px(135.)),
                                )
                                .child(
                                    legend_chip(
                                        theme.cyan,
                                        s.gpu_tiler,
                                        gpu.tiler_pct
                                            .map(format_pct)
                                            .unwrap_or_else(|| s.metric_unavailable.to_string()),
                                        cx,
                                    )
                                    .flex_1()
                                    .min_w(px(135.)),
                                )
                                .child(
                                    legend_chip(
                                        theme.blue,
                                        s.gpu_memory_in_use,
                                        gpu.in_use_memory_bytes
                                            .map(format_bytes)
                                            .unwrap_or_else(|| s.metric_unavailable.to_string()),
                                        cx,
                                    )
                                    .flex_1()
                                    .min_w(px(135.)),
                                )
                                .child(
                                    legend_chip(
                                        theme.green,
                                        s.gpu_memory_alloc,
                                        gpu.alloc_memory_bytes
                                            .map(format_bytes)
                                            .unwrap_or_else(|| s.metric_unavailable.to_string()),
                                        cx,
                                    )
                                    .flex_1()
                                    .min_w(px(135.)),
                                ),
                        ),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::Zap,
                            theme.yellow,
                            s.power_history,
                            headline_watts.map(|w| format_watts(w).into()),
                            cx,
                        ))
                        .child(watts_area_chart(
                            "gp-power-chart",
                            snapshot.history.clone(),
                            s.power_total,
                            s.power_cpu,
                            s.power_gpu,
                            px(180.),
                            cx,
                        ))
                        .child(power_grid),
                ),
        )
        // Row 3: Cluster Clocks + Thermals & Cooling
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
                            theme.blue,
                            s.cluster_freq_title,
                            Some(snapshot.cpu.brand.clone().into()),
                            cx,
                        ))
                        .child(clock_rows),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::Thermometer,
                            temp_accent,
                            s.thermal_sensors,
                            Some(format!("{} {}", hw.sensors.len(), s.thermal_sensors).into()),
                            cx,
                        ))
                        .child(cooling_section)
                        .child(sensor_rows),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn cluster_clock_row(
    id: &'static str,
    label: &'static str,
    freq_mhz: Option<u32>,
    max_mhz: Option<u32>,
    active_pct: Option<f32>,
    accent: Hsla,
    s: &'static Strings,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let freq_text = match (freq_mhz, max_mhz) {
        (Some(cur), Some(max)) if max > 0 => {
            format!("{} / {}", format_freq_mhz(cur), format_freq_mhz(max))
        }
        (Some(cur), _) => format_freq_mhz(cur),
        (None, Some(max)) => format!("max {}", format_freq_mhz(max)),
        (None, None) => s.metric_unavailable.to_string(),
    };
    let bar_pct = match (freq_mhz, max_mhz) {
        (Some(cur), Some(max)) if max > 0 => (cur as f32 / max as f32 * 100.0).clamp(0.0, 100.0),
        _ => active_pct.unwrap_or(0.0),
    };

    v_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .p_3()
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
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.foreground)
                        .child(label),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .max_w(relative(0.65))
                        .overflow_hidden()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .when_some(active_pct, |this, pct| {
                            this.child(
                                div()
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .text_color(theme.muted_foreground)
                                    .child(format_pct(pct)),
                            )
                        })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_semibold()
                                .text_color(accent)
                                .child(freq_text),
                        ),
                ),
        )
        .child(Progress::new(id).value(bar_pct).color(accent).xsmall())
}

fn opt_watts(val: Option<f32>, s: &'static Strings) -> String {
    val.map(format_watts)
        .unwrap_or_else(|| s.metric_unavailable.to_string())
}

fn battery_state_label(batt: &BatteryInfo, s: &'static Strings) -> &'static str {
    if batt.is_charging {
        s.battery_charging
    } else if batt.external_connected {
        s.battery_ac_power
    } else {
        s.battery_on_battery
    }
}
