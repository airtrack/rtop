//! Storage and Network tab: throughput charts, mounted disk volume cards, and network interfaces.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::format::{format_bytes, format_pct, format_rate};
use crate::i18n::Strings;
use crate::model::SystemSnapshot;
use crate::ui::cards::{card, card_header, dual_area_chart, key_value_row, usage_color};

pub fn render_storage_net(
    snapshot: &SystemSnapshot,
    s: &'static Strings,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();

    let mut volume_cards = v_flex().w_full().min_w_0().gap_2p5();
    for (idx, vol) in snapshot.disks.iter().enumerate() {
        let pct = vol.used_pct();
        let bar_color = usage_color(pct, cx);
        volume_cards = volume_cards.child(
            v_flex()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .p_3()
                .gap_2()
                .rounded_lg()
                .bg(theme.background.opacity(0.55))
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
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(theme.foreground)
                                        .child(vol.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .max_w(px(72.))
                                        .truncate()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(theme.muted)
                                        .text_size(px(10.))
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.muted_foreground)
                                        .child(vol.fs_type.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_xs()
                                .font_semibold()
                                .font_family(theme.mono_font_family.clone())
                                .text_color(bar_color)
                                .child(format_pct(pct)),
                        ),
                )
                .child(
                    Progress::new(("sn-vol", idx))
                        .value(pct)
                        .color(bar_color)
                        .small(),
                )
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.muted_foreground)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_start()
                                .child(vol.mount_point.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .max_w(relative(0.65))
                                .truncate()
                                .text_right()
                                .child(format!(
                                    "{}: {}  ·  {}: {}",
                                    s.disk_used,
                                    format_bytes(vol.used_bytes),
                                    s.disk_free,
                                    format_bytes(vol.available_bytes),
                                )),
                        ),
                ),
        );
    }

    let mut iface_cards = v_flex().w_full().min_w_0().gap_2();
    for iface in &snapshot.networks {
        iface_cards =
            iface_cards.child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p_3()
                    .gap_1p5()
                    .rounded_lg()
                    .bg(theme.background.opacity(0.55))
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
                                    .truncate()
                                    .text_sm()
                                    .font_semibold()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(iface.name.clone()),
                            )
                            .child(
                                h_flex()
                                    .flex_shrink_0()
                                    .max_w(relative(0.65))
                                    .overflow_hidden()
                                    .gap_2()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .child(div().whitespace_nowrap().text_color(theme.cyan).child(
                                        format!("↓ {}", format_rate(iface.rx_bytes_per_sec)),
                                    ))
                                    .child(
                                        div().whitespace_nowrap().text_color(theme.green).child(
                                            format!("↑ {}", format_rate(iface.tx_bytes_per_sec)),
                                        ),
                                    ),
                            ),
                    )
                    .child(key_value_row(
                        s.network_total_rx,
                        format_bytes(iface.total_rx_bytes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.network_total_tx,
                        format_bytes(iface.total_tx_bytes),
                        cx,
                    )),
            );
    }

    v_flex()
        .id("storage-net-scroll")
        .size_full()
        .min_w_0()
        .overflow_y_scrollbar()
        .p_4()
        .gap_4()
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
                            LucideIcon::Network,
                            theme.cyan,
                            s.network_throughput,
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
                            "sn-net-chart",
                            snapshot.history.clone(),
                            s.network_download,
                            |p| p.net_rx_kib,
                            theme.cyan,
                            s.network_upload,
                            |p| p.net_tx_kib,
                            theme.green,
                            px(190.),
                            cx,
                        )),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::HardDrive,
                            theme.blue,
                            s.disk_io,
                            Some(
                                format!(
                                    "{} {}  {} {}",
                                    s.disk_read,
                                    format_rate(snapshot.disk_read_bytes_per_sec),
                                    s.disk_write,
                                    format_rate(snapshot.disk_write_bytes_per_sec),
                                )
                                .into(),
                            ),
                            cx,
                        ))
                        .child(dual_area_chart(
                            "sn-disk-chart",
                            snapshot.history.clone(),
                            s.disk_read,
                            |p| p.disk_read_kib,
                            theme.blue,
                            s.disk_write,
                            |p| p.disk_write_kib,
                            theme.yellow,
                            px(190.),
                            cx,
                        )),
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
                            LucideIcon::HardDrive,
                            theme.blue,
                            s.disk_volumes,
                            Some(snapshot.disks.len().to_string().into()),
                            cx,
                        ))
                        .child(volume_cards),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .child(card_header(
                            LucideIcon::Network,
                            theme.cyan,
                            s.network_interfaces,
                            Some(snapshot.networks.len().to_string().into()),
                            cx,
                        ))
                        .child(iface_cards),
                ),
        )
}
