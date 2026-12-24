//! Storage and Network tab: throughput charts, mounted disk volumes, interfaces, and live sockets.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::{ScrollableElement as _, ScrollableMask, Scrollbar};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::{format_bytes, format_pct, format_rate};
use crate::i18n::Strings;
use crate::model::{
    SocketProtoFilter, SocketSortKey, SocketState, SocketStateFilter, SortOrder, SystemSocketInfo,
};
use crate::ui::RtopApp;
use crate::ui::cards::{card, card_header, dual_area_chart, key_value_row, usage_color};

pub const SOCKET_ROW_HEIGHT: Pixels = px(28.);

const SOCK_COL_PROTO_W: Pixels = px(58.);
const SOCK_COL_STATE_W: Pixels = px(102.);
const SOCK_COL_LOCAL_W: Pixels = px(185.);
const SOCK_COL_REMOTE_W: Pixels = px(195.);
const SOCK_COL_PROC_W: Pixels = px(168.);
const SOCK_COL_PID_W: Pixels = px(64.);
const SOCK_COL_USER_W: Pixels = px(92.);
const SOCK_COL_TRAFFIC_W: Pixels = px(136.);
const SOCK_TOTAL_W: Pixels = px(58. + 102. + 185. + 195. + 168. + 64. + 92. + 136. + 12.);

pub fn render_storage_net(app: &RtopApp, cx: &mut Context<RtopApp>) -> impl IntoElement {
    let s = app.locale.strings();
    let theme = cx.theme();
    let snapshot = &app.snapshot;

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
        // Row 1: Network & Disk throughput charts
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
        // Row 2: Disk volumes + Network interfaces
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
        // Row 3: System-wide Network Sockets table with filtering and process drill-down
        .child(render_sockets_card(app, s, cx))
}

fn render_sockets_card(app: &RtopApp, s: &'static Strings, cx: &mut Context<RtopApp>) -> Div {
    let muted = cx.theme().muted;
    let muted_fg = cx.theme().muted_foreground;
    let border = cx.theme().border;
    let background = cx.theme().background;
    let cyan = cx.theme().cyan;
    let mono = cx.theme().mono_font_family.clone();
    let total = app.snapshot.sockets.len();
    let listen_count = app
        .snapshot
        .sockets
        .iter()
        .filter(|sock| sock.state == SocketState::Listen)
        .count();
    let estab_count = app
        .snapshot
        .sockets
        .iter()
        .filter(|sock| sock.state == SocketState::Established)
        .count();
    let shown = app.socket_rows.len();

    let summary_text = format!(
        "{total} · {listen_count} {} · {estab_count} {}",
        s.sockets_filter_listen, s.sockets_filter_established,
    );
    let count_badge = if shown == total {
        total.to_string()
    } else {
        format!("{shown} / {total}")
    };

    let mut proto_bar = h_flex().min_w_0().flex_wrap().items_center().gap_1();
    for filter in SocketProtoFilter::ALL {
        let label = match filter {
            SocketProtoFilter::All => s.sockets_filter_all,
            SocketProtoFilter::Tcp => "TCP",
            SocketProtoFilter::Udp => "UDP",
        };
        let active = app.socket_proto_filter == filter;
        proto_bar = proto_bar.child(
            Button::new(SharedString::from(format!("sock-proto-{filter:?}")))
                .xsmall()
                .label(label)
                .with_variant(if active {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_socket_proto_filter(filter, cx);
                })),
        );
    }

    let mut state_bar = h_flex().min_w_0().flex_wrap().items_center().gap_1();
    for filter in SocketStateFilter::ALL {
        let label = match filter {
            SocketStateFilter::All => s.sockets_filter_all,
            SocketStateFilter::Listen => s.sockets_filter_listen,
            SocketStateFilter::Established => s.sockets_filter_established,
        };
        let active = app.socket_state_filter == filter;
        state_bar = state_bar.child(
            Button::new(SharedString::from(format!("sock-state-{filter:?}")))
                .xsmall()
                .label(label)
                .with_variant(if active {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_socket_state_filter(filter, cx);
                })),
        );
    }

    let toolbar = h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            h_flex()
                .flex_1()
                .min_w(px(200.))
                .max_w(px(420.))
                .items_center()
                .gap_2()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&app.socket_search_input)
                            .small()
                            .cleanable(true)
                            .prefix(Icon::new(LucideIcon::Search).small()),
                    ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(muted)
                        .text_xs()
                        .font_family(mono)
                        .text_color(muted_fg)
                        .child(count_badge),
                ),
        )
        .child(
            h_flex()
                .min_w_0()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(proto_bar)
                .child(state_bar),
        );

    let table_box = v_flex()
        .w_full()
        .min_w_0()
        .h(px(360.))
        .rounded_lg()
        .border_1()
        .border_color(border)
        .bg(background.opacity(0.45))
        .overflow_hidden()
        .child(render_socket_table_header(app, s, cx))
        .child(if app.socket_rows.is_empty() {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(muted_fg)
                .child(s.sockets_empty)
                .into_any_element()
        } else {
            render_socket_rows(app, cx).into_any_element()
        });

    card(cx)
        .w_full()
        .child(card_header(
            LucideIcon::Network,
            cyan,
            s.sockets_title,
            Some(summary_text.into()),
            cx,
        ))
        .child(toolbar)
        .child(table_box)
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(muted_fg)
                .child(s.sockets_click_hint),
        )
}

fn render_socket_table_header(
    app: &RtopApp,
    s: &'static Strings,
    cx: &mut Context<RtopApp>,
) -> impl IntoElement {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let table_head = cx.theme().table_head;
    let border = cx.theme().border;

    let col_specs = [
        (
            "sock-col-proto",
            s.sockets_col_proto,
            SocketSortKey::Proto,
            SOCK_COL_PROTO_W,
            false,
        ),
        (
            "sock-col-state",
            s.sockets_col_state,
            SocketSortKey::State,
            SOCK_COL_STATE_W,
            false,
        ),
        (
            "sock-col-local",
            s.sockets_col_local,
            SocketSortKey::Local,
            SOCK_COL_LOCAL_W,
            false,
        ),
        (
            "sock-col-remote",
            s.sockets_col_remote,
            SocketSortKey::Remote,
            SOCK_COL_REMOTE_W,
            false,
        ),
        (
            "sock-col-proc",
            s.sockets_col_process,
            SocketSortKey::Process,
            SOCK_COL_PROC_W,
            false,
        ),
        (
            "sock-col-pid",
            s.col_pid,
            SocketSortKey::Pid,
            SOCK_COL_PID_W,
            true,
        ),
        (
            "sock-col-user",
            s.sockets_col_user,
            SocketSortKey::User,
            SOCK_COL_USER_W,
            false,
        ),
        (
            "sock-col-traffic",
            s.sockets_col_traffic,
            SocketSortKey::Traffic,
            SOCK_COL_TRAFFIC_W,
            true,
        ),
    ];

    let mut header_row = h_flex()
        .w(SOCK_TOTAL_W)
        .min_w_full()
        .flex_shrink_0()
        .items_center()
        .px_1p5();

    for (id, label, key, width, align_right) in col_specs {
        let active = app.socket_sort_key == key;
        let arrow = if active {
            match app.socket_sort_order {
                SortOrder::Asc => " ↑",
                SortOrder::Desc => " ↓",
            }
        } else {
            ""
        };
        header_row = header_row.child(
            h_flex()
                .id(id)
                .w(width)
                .flex_shrink_0()
                .overflow_hidden()
                .items_center()
                .px_1p5()
                .py_1p5()
                .text_xs()
                .font_semibold()
                .text_color(if active { fg } else { muted_fg })
                .cursor_pointer()
                .when(align_right, |el| el.justify_end())
                .hover(move |el| el.text_color(fg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_socket_sort(key, cx);
                }))
                .child(div().min_w_0().truncate().child(format!("{label}{arrow}"))),
        );
    }

    h_flex()
        .id("sock-table-head-scroll")
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .overflow_x_scroll()
        .track_scroll(&app.socket_h_scroll)
        .bg(table_head)
        .border_b_1()
        .border_color(border)
        .child(header_row)
}

fn render_socket_rows(app: &RtopApp, cx: &mut Context<RtopApp>) -> Div {
    let view = cx.entity();
    let item_sizes = app.socket_row_sizes.clone();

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
                "sock-virtual-list",
                item_sizes,
                |this, range, _, cx| {
                    let viewport_w = this.socket_h_scroll.bounds().size.width;
                    let max_scroll = (SOCK_TOTAL_W - viewport_w).max(px(0.));
                    let offset_x = this.socket_h_scroll.offset().x.clamp(-max_scroll, px(0.));

                    range
                        .filter_map(|ix| this.socket_rows.get(ix).map(|sock| (ix, sock)))
                        .map(|(ix, sock)| render_socket_row(ix, sock, offset_x, cx))
                        .collect()
                },
            )
            .track_scroll(&app.socket_scroll)
            .size_full(),
        )
        .child(ScrollableMask::new(Axis::Horizontal, &app.socket_h_scroll))
        .child(Scrollbar::vertical(&app.socket_scroll))
        .child(
            div()
                .absolute()
                .left_0()
                .right(Scrollbar::width())
                .bottom_0()
                .h(Scrollbar::width())
                .child(Scrollbar::horizontal(&app.socket_h_scroll).viewport_from_layout()),
        )
}

fn render_socket_row(
    ix: usize,
    sock: &SystemSocketInfo,
    offset_x: Pixels,
    cx: &mut Context<RtopApp>,
) -> Stateful<Div> {
    let theme = cx.theme();
    let mono = theme.mono_font_family.clone();
    let pid = sock.pid;
    let row_bg = if ix % 2 == 1 {
        theme.table_even
    } else {
        theme.transparent
    };
    let proto_color = if sock.proto.is_tcp() {
        theme.blue
    } else {
        theme.cyan
    };
    let state_color = match sock.state {
        SocketState::Listen => theme.green,
        SocketState::Established => theme.blue,
        SocketState::TimeWait
        | SocketState::CloseWait
        | SocketState::FinWait1
        | SocketState::FinWait2
        | SocketState::Closing
        | SocketState::LastAck
        | SocketState::SynSent
        | SocketState::SynReceived => theme.yellow,
        SocketState::Closed | SocketState::Bound => theme.muted_foreground,
    };
    let traffic_text = if sock.rx_bytes > 0 || sock.tx_bytes > 0 {
        format!(
            "↓{} · ↑{}",
            format_bytes(sock.rx_bytes),
            format_bytes(sock.tx_bytes)
        )
    } else {
        "-".to_string()
    };
    let proc_label = if sock.process_name.is_empty() {
        format!("PID {pid}")
    } else {
        format!("{} ↗", sock.process_name)
    };
    let user_label = if sock.user.is_empty() {
        "-".to_string()
    } else {
        sock.user.clone()
    };

    let cells = h_flex()
        .h_full()
        .w(SOCK_TOTAL_W)
        .min_w_full()
        .flex_shrink_0()
        .items_center()
        .ml(offset_x)
        .px_1p5()
        .child(
            div()
                .w(SOCK_COL_PROTO_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_xs()
                .font_semibold()
                .font_family(mono.clone())
                .text_color(proto_color)
                .child(sock.proto.label()),
        )
        .child(
            div()
                .w(SOCK_COL_STATE_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_xs()
                .font_medium()
                .font_family(mono.clone())
                .text_color(state_color)
                .child(sock.state.label()),
        )
        .child(
            div()
                .w(SOCK_COL_LOCAL_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_xs()
                .font_family(mono.clone())
                .text_color(theme.foreground)
                .child(sock.local_endpoint()),
        )
        .child(
            div()
                .w(SOCK_COL_REMOTE_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_xs()
                .font_family(mono.clone())
                .text_color(theme.muted_foreground)
                .child(sock.remote_endpoint()),
        )
        .child(
            div()
                .w(SOCK_COL_PROC_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_xs()
                .font_medium()
                .text_color(theme.blue)
                .child(proc_label),
        )
        .child(
            div()
                .w(SOCK_COL_PID_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_right()
                .text_xs()
                .font_family(mono.clone())
                .text_color(theme.muted_foreground)
                .child(pid.to_string()),
        )
        .child(
            div()
                .w(SOCK_COL_USER_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(user_label),
        )
        .child(
            div()
                .w(SOCK_COL_TRAFFIC_W)
                .flex_shrink_0()
                .px_1p5()
                .truncate()
                .text_right()
                .text_xs()
                .font_family(mono)
                .text_color(theme.muted_foreground)
                .child(traffic_text),
        );

    h_flex()
        .id(("sock-row", ix))
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .h(SOCKET_ROW_HEIGHT)
        .items_center()
        .bg(row_bg)
        .border_b_1()
        .border_color(theme.table_row_border.opacity(0.45))
        .cursor_pointer()
        .hover(|el| el.bg(theme.table_hover))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.inspect_process(pid, cx);
        }))
        .child(cells)
}
