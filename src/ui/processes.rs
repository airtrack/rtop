//! Processes tab: resizable split pane with virtualized sortable process list and inspector panel.

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar};
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, h_resizable, resizable_panel,
    v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::{format_bytes, format_duration, format_pct, format_rate};
use crate::i18n::Strings;
use crate::model::{ProcessInfo, ProcessSortKey, ProcessState, SortOrder};
use crate::ui::RtopApp;
use crate::ui::cards::{card, card_header, key_value_row, usage_color};

pub const PROCESS_ROW_HEIGHT: Pixels = px(30.);

const COL_PID_W: Pixels = px(54.);
const COL_NAME_MIN_W: Pixels = px(90.);
const COL_STATE_W: Pixels = px(54.);
const COL_CPU_W: Pixels = px(64.);
const COL_MEM_W: Pixels = px(74.);
const COL_IO_W: Pixels = px(76.);
const COL_TIME_W: Pixels = px(58.);

/// Renders the Processes split-pane tab (left virtualized table, right inspector).
pub fn render_processes(app: &RtopApp, cx: &mut Context<RtopApp>) -> impl IntoElement {
    let s = app.locale.strings();
    let group_box = cx.theme().group_box;
    let border = cx.theme().border;

    let left_panel = v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .p_3()
        .gap_2p5()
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
                .child(render_table_header(app, s, cx))
                .child(render_virtual_rows(app, cx)),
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
                .size(px(310.))
                .size_range(px(250.)..px(480.))
                .child(right_panel),
        )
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

    h_flex()
        .w_full()
        .min_w_0()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div().flex_1().min_w(px(160.)).max_w(px(340.)).child(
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
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Secondary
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
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Secondary
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_tree_mode(true, cx);
                        })),
                ),
        )
}

fn render_table_header(app: &RtopApp, s: &'static Strings, cx: &mut Context<RtopApp>) -> Div {
    let fg = cx.theme().foreground;
    let muted_fg = cx.theme().muted_foreground;
    let table_head = cx.theme().table_head;
    let border = cx.theme().border;

    let header_cell = |id: &'static str,
                       label: &'static str,
                       key: Option<ProcessSortKey>,
                       width: Option<Pixels>,
                       align_right: bool,
                       cx: &mut Context<RtopApp>| {
        let active = key == Some(app.sort_key);
        let arrow = if active {
            match app.sort_order {
                SortOrder::Asc => " ↑",
                SortOrder::Desc => " ↓",
            }
        } else {
            ""
        };
        let mut cell = h_flex()
            .id(id)
            .items_center()
            .overflow_hidden()
            .px_1p5()
            .py_1p5()
            .text_xs()
            .font_semibold()
            .text_color(if active { fg } else { muted_fg })
            .child(div().min_w_0().truncate().child(format!("{label}{arrow}")));

        if let Some(w) = width {
            cell = cell.w(w).flex_shrink_0();
        } else {
            cell = cell.flex_1().min_w(COL_NAME_MIN_W);
        }
        if align_right {
            cell = cell.justify_end();
        }
        if let Some(sort_key) = key {
            cell = cell
                .cursor_pointer()
                .hover(move |el| el.text_color(fg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_sort(sort_key, cx);
                }));
        }
        cell
    };

    h_flex()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .items_center()
        .bg(table_head)
        .border_b_1()
        .border_color(border)
        .px_1p5()
        .child(header_cell(
            "col-pid",
            s.col_pid,
            Some(ProcessSortKey::Pid),
            Some(COL_PID_W),
            false,
            cx,
        ))
        .child(header_cell(
            "col-name",
            s.col_name,
            Some(ProcessSortKey::Name),
            None,
            false,
            cx,
        ))
        .child(header_cell(
            "col-state",
            s.col_status,
            None,
            Some(COL_STATE_W),
            false,
            cx,
        ))
        .child(header_cell(
            "col-cpu",
            s.col_cpu,
            Some(ProcessSortKey::Cpu),
            Some(COL_CPU_W),
            true,
            cx,
        ))
        .child(header_cell(
            "col-mem",
            s.col_memory,
            Some(ProcessSortKey::Memory),
            Some(COL_MEM_W),
            true,
            cx,
        ))
        .child(header_cell(
            "col-io",
            s.col_disk_io,
            Some(ProcessSortKey::DiskIo),
            Some(COL_IO_W),
            true,
            cx,
        ))
        .child(header_cell(
            "col-time",
            s.col_runtime,
            Some(ProcessSortKey::RunTime),
            Some(COL_TIME_W),
            true,
            cx,
        ))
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

                    range
                        .filter_map(|ix| this.process_rows.get(ix).map(|row| (ix, row)))
                        .map(|(ix, row)| {
                            let proc = &row.info;
                            let pid = proc.pid;
                            let is_selected = selected_pid == Some(pid);
                            let row_bg = if is_selected {
                                theme.table_active
                            } else if ix % 2 == 1 {
                                theme.table_even
                            } else {
                                theme.transparent
                            };
                            let state_color = match proc.state {
                                ProcessState::Running => theme.green,
                                ProcessState::Sleeping | ProcessState::Idle => {
                                    theme.muted_foreground
                                }
                                ProcessState::Stopped => theme.yellow,
                                ProcessState::Zombie => theme.red,
                                ProcessState::Other => theme.muted_foreground,
                            };
                            let display_name = if row.tree_prefix.is_empty() {
                                proc.name.clone()
                            } else {
                                format!("{}{}", row.tree_prefix, proc.name)
                            };
                            let total_io =
                                proc.disk_read_bytes.saturating_add(proc.disk_write_bytes);

                            h_flex()
                                .id(("proc-row", ix))
                                .w_full()
                                .min_w_0()
                                .overflow_hidden()
                                .h(PROCESS_ROW_HEIGHT)
                                .items_center()
                                .px_1p5()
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
                                .child(
                                    div()
                                        .w(COL_PID_W)
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .truncate()
                                        .text_xs()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.muted_foreground)
                                        .child(pid.to_string()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(COL_NAME_MIN_W)
                                        .px_1p5()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(theme.foreground)
                                        .truncate()
                                        .child(display_name),
                                )
                                .child(
                                    div()
                                        .w(COL_STATE_W)
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .truncate()
                                        .text_xs()
                                        .text_color(state_color)
                                        .child(proc.state.label(s)),
                                )
                                .child(
                                    div()
                                        .w(COL_CPU_W)
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .truncate()
                                        .text_right()
                                        .text_xs()
                                        .font_semibold()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(usage_color(proc.cpu_pct, cx))
                                        .child(format_pct(proc.cpu_pct)),
                                )
                                .child(
                                    div()
                                        .w(COL_MEM_W)
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .truncate()
                                        .text_right()
                                        .text_xs()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.foreground)
                                        .child(format_bytes(proc.memory_bytes)),
                                )
                                .child(
                                    div()
                                        .w(COL_IO_W)
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .truncate()
                                        .text_right()
                                        .text_xs()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.muted_foreground)
                                        .child(format_bytes(total_io)),
                                )
                                .child(
                                    div()
                                        .w(COL_TIME_W)
                                        .flex_shrink_0()
                                        .px_1p5()
                                        .truncate()
                                        .text_right()
                                        .text_xs()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_color(theme.muted_foreground)
                                        .child(format_duration(proc.run_time_secs)),
                                )
                        })
                        .collect()
                },
            )
            .track_scroll(&app.proc_scroll)
            .size_full(),
        )
        .child(Scrollbar::vertical(&app.proc_scroll))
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
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .p_3()
                    .gap_1()
                    .rounded_lg()
                    .bg(theme.background.opacity(0.6))
                    .border_1()
                    .border_color(theme.border.opacity(0.6))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_base()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .truncate()
                            .child(proc.name.clone()),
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
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap_0p5()
                    .child(key_value_row(s.col_pid, pid.to_string(), cx))
                    .child(key_value_row(s.inspector_ppid, ppid_text, cx))
                    .when_some(proc.threads, |this, threads| {
                        this.child(key_value_row(s.inspector_threads, threads.to_string(), cx))
                    })
                    .when_some(app.selected_fd_summary.as_ref(), |this, fd| {
                        this.child(key_value_row(
                            s.inspector_open_fds,
                            format!("{} ({})", fd.total_fds, fd.socket_count),
                            cx,
                        ))
                    })
                    .child(key_value_row(
                        s.inspector_physical_mem,
                        format_bytes(proc.memory_bytes),
                        cx,
                    ))
                    .child(key_value_row(
                        s.inspector_virtual_mem,
                        format_bytes(proc.virtual_bytes),
                        cx,
                    ))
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
                        s.col_runtime,
                        format_duration(proc.run_time_secs),
                        cx,
                    )),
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
