//! Main macOS dashboard workspace: TitleBar, collapsible Sidebar, Multi-Tab Bar, and views.

mod cards;
mod cpu;
mod gpu_power;
mod memory;
mod overview;
mod processes;
mod storage_net;
mod themes;

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName as LucideIcon;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName as ComponentIcon, Placement, Sizable as _, StyledExt as _,
    TitleBar, VirtualListScrollHandle, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::collector::CollectorHandle;
use crate::config::{AppSettings, ThemePreset};
use crate::format::{format_bytes, format_duration, format_pct, format_rate_compact, format_watts};
use crate::i18n::{Locale, Strings};
use crate::model::{
    ProcessColumnPreset, ProcessFdSummary, ProcessInfo, ProcessRow, ProcessScope, ProcessSortKey,
    SocketProtoFilter, SocketSortKey, SocketStateFilter, SortOrder, SystemSnapshot,
    SystemSocketInfo, build_process_rows, filter_and_sort_sockets,
};
use crate::ui::cards::usage_color;
use crate::ui::processes::{PROCESS_ROW_HEIGHT, ProcessColumn};
use crate::ui::storage_net::{SOCKET_ROW_HEIGHT, SocketColumn};

actions!(
    rtop,
    [
        ShowMainWindow,
        ToggleSidebar,
        ToggleLocale,
        CycleTheme,
        ToggleAppearance,
        ToggleBgThrottle,
        TogglePause,
        CloseActiveTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        QuitApp,
    ]
);

/// Registers application-wide keyboard shortcuts.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-n", ShowMainWindow, None),
        KeyBinding::new("cmd-b", ToggleSidebar, None),
        KeyBinding::new("cmd-l", ToggleLocale, None),
        KeyBinding::new("cmd-t", CycleTheme, None),
        KeyBinding::new("cmd-shift-d", ToggleAppearance, None),
        KeyBinding::new("cmd-.", TogglePause, None),
        KeyBinding::new("cmd-w", CloseActiveTab, None),
        KeyBinding::new("cmd-1", SelectTab1, None),
        KeyBinding::new("cmd-2", SelectTab2, None),
        KeyBinding::new("cmd-3", SelectTab3, None),
        KeyBinding::new("cmd-4", SelectTab4, None),
        KeyBinding::new("cmd-5", SelectTab5, None),
        KeyBinding::new("cmd-6", SelectTab6, None),
        KeyBinding::new("cmd-q", QuitApp, None),
    ]);
}

/// App-global current UI locale so windowless subsystems (e.g. Menu Bar) stay in sync.
#[derive(Debug, Clone, Copy)]
pub struct CurrentLocale(pub Locale);

impl Global for CurrentLocale {}

/// Tracks the live main window's root view so Menu Bar tab shortcuts can focus it directly.
#[derive(Default)]
struct MainViewHandle(Option<WeakEntity<RtopApp>>);

impl Global for MainViewHandle {}

/// Focuses the existing main window if one is open, or creates a new one from saved preferences.
pub fn show_or_open_main_window(
    collector: &CollectorHandle,
    target_tab: Option<MonitorTab>,
    cx: &mut App,
) {
    crate::tray::set_dock_icon_visible(true);
    collector.set_window_hidden(false);
    collector.set_throttled(false);

    if let Some(handle) = cx.windows().into_iter().next() {
        if let Some(tab) = target_tab
            && let Some(weak) = cx.try_global::<MainViewHandle>().and_then(|g| g.0.clone())
        {
            let _ = weak.update(cx, |this, cx| this.open_or_focus_tab(tab, cx));
        }
        let _ = handle.update(cx, |_, window, _| {
            window.activate_window();
        });
        cx.activate(true);
        return;
    }

    let settings = AppSettings::load();
    let bounds = Bounds::centered(None, size(px(1260.), px(820.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(900.), px(620.))),
        ..TitleBar::window_options()
    };

    let handle = collector.clone();
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        let view = cx.new(|cx| RtopApp::new(handle, settings, target_tab, window, cx));
        cx.set_global(MainViewHandle(Some(view.downgrade())));
        view
    });
    cx.spawn(async move |cx| {
        if let Ok((win, _)) = task.await {
            cx.update(|cx| {
                let _ = win.update(cx, |_, window, _| window.activate_window());
                cx.activate(true);
            });
        }
    })
    .detach();

    cx.activate(true);
}

/// Installs native macOS top-level menus localized for `locale`.
pub fn sync_app_menus(locale: Locale, cx: &mut App) {
    let s = locale.strings();
    cx.set_menus([
        Menu::new(s.app_title).items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(s.menu_quit, QuitApp),
        ]),
        Menu::new(s.menu_view).items([
            MenuItem::action(s.menu_toggle_sidebar, ToggleSidebar),
            MenuItem::action(s.menu_cycle_theme, CycleTheme),
            MenuItem::action(s.menu_toggle_appearance, ToggleAppearance),
            MenuItem::action(s.menu_switch_lang, ToggleLocale),
            MenuItem::separator(),
            MenuItem::action(s.menu_toggle_throttle, ToggleBgThrottle),
            MenuItem::action(s.action_pause, TogglePause),
        ]),
        Menu::new(s.menu_tabs).items([
            MenuItem::action(s.tab_overview, SelectTab1),
            MenuItem::action(s.tab_cpu, SelectTab2),
            MenuItem::action(s.tab_memory, SelectTab3),
            MenuItem::action(s.tab_gpu_power, SelectTab4),
            MenuItem::action(s.tab_storage_net, SelectTab5),
            MenuItem::action(s.tab_processes, SelectTab6),
            MenuItem::separator(),
            MenuItem::action(s.menu_close_tab, CloseActiveTab),
        ]),
        Menu::new(s.menu_window).items([MenuItem::action(s.menu_show_window, ShowMainWindow)]),
    ]);
}

/// Logical dashboard sections that can be opened and closed as workspace tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MonitorTab {
    Overview,
    Cpu,
    Memory,
    GpuPower,
    Processes,
    StorageNet,
}

impl MonitorTab {
    pub const ALL: [Self; 6] = [
        Self::Overview,
        Self::Cpu,
        Self::Memory,
        Self::GpuPower,
        Self::StorageNet,
        Self::Processes,
    ];

    pub fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::Overview => s.tab_overview,
            Self::Cpu => s.tab_cpu,
            Self::Memory => s.tab_memory,
            Self::GpuPower => s.tab_gpu_power,
            Self::Processes => s.tab_processes,
            Self::StorageNet => s.tab_storage_net,
        }
    }

    pub fn icon(self) -> LucideIcon {
        match self {
            Self::Overview => LucideIcon::LayoutDashboard,
            Self::Cpu => LucideIcon::Cpu,
            Self::Memory => LucideIcon::MemoryStick,
            Self::GpuPower => LucideIcon::Zap,
            Self::Processes => LucideIcon::List,
            Self::StorageNet => LucideIcon::HardDrive,
        }
    }
}

/// Root GPUI view managing telemetry snapshots, tabs, locale, and process table state.
pub struct RtopApp {
    collector: CollectorHandle,
    settings: AppSettings,
    pub(crate) snapshot: Arc<SystemSnapshot>,
    last_generation: u64,
    pub(crate) locale: Locale,
    sidebar_collapsed: bool,
    open_tabs: Vec<MonitorTab>,
    active_tab: Option<MonitorTab>,
    pub(crate) search_input: Entity<InputState>,
    search_query: String,
    pub(crate) tree_mode: bool,
    pub(crate) process_scope: ProcessScope,
    pub(crate) process_preset: ProcessColumnPreset,
    pub(crate) sort_key: ProcessSortKey,
    pub(crate) sort_order: SortOrder,
    pub(crate) selected_pid: Option<u32>,
    pub(crate) selected_exe_path: Option<String>,
    pub(crate) selected_fd_summary: Option<ProcessFdSummary>,
    pub(crate) signal_notice: Option<(bool, String)>,
    pub(crate) process_rows: Vec<ProcessRow>,
    pub(crate) process_row_sizes: Rc<Vec<Size<Pixels>>>,
    pub(crate) proc_scroll: VirtualListScrollHandle,
    pub(crate) proc_h_scroll: ScrollHandle,
    pub(crate) proc_col_widths: HashMap<ProcessColumn, Pixels>,
    pub(crate) proc_resizing_col: Option<(ProcessColumn, Pixels, Pixels)>,
    pub(crate) socket_search_input: Entity<InputState>,
    socket_search_query: String,
    pub(crate) socket_proto_filter: SocketProtoFilter,
    pub(crate) socket_state_filter: SocketStateFilter,
    pub(crate) socket_sort_key: SocketSortKey,
    pub(crate) socket_sort_order: SortOrder,
    pub(crate) socket_rows: Vec<SystemSocketInfo>,
    pub(crate) socket_row_sizes: Rc<Vec<Size<Pixels>>>,
    pub(crate) socket_scroll: VirtualListScrollHandle,
    pub(crate) socket_h_scroll: ScrollHandle,
    pub(crate) socket_col_widths: HashMap<SocketColumn, Pixels>,
    pub(crate) socket_resizing_col: Option<(SocketColumn, Pixels, Pixels)>,
    refresh_interval_ms: u64,
    _subscriptions: Vec<Subscription>,
    _poll_task: Task<()>,
}

impl RtopApp {
    pub fn new(
        collector: CollectorHandle,
        settings: AppSettings,
        initial_tab: Option<MonitorTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let locale = settings.locale.unwrap_or_else(Locale::detect);
        cx.set_global(CurrentLocale(locale));
        sync_component_locale(locale);
        sync_app_menus(locale, cx);

        let system_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let dark_mode = settings.dark_mode.unwrap_or(system_dark);
        themes::apply_theme(settings.theme_preset, dark_mode, Some(window), cx);

        collector.set_interval(Duration::from_millis(settings.interval_ms));
        collector.set_throttled(false);

        let placeholder = locale.strings().processes_search_placeholder;
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .clean_on_escape()
        });

        let search_sub = cx.subscribe_in(
            &search_input,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.search_query = state.read(cx).value().to_string();
                    this.rebuild_process_rows();
                    cx.notify();
                }
            },
        );

        let socket_placeholder = locale.strings().sockets_search_placeholder;
        let socket_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(socket_placeholder)
                .clean_on_escape()
        });

        let socket_search_sub = cx.subscribe_in(
            &socket_search_input,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.socket_search_query = state.read(cx).value().to_string();
                    this.rebuild_socket_rows();
                    cx.notify();
                }
            },
        );

        // Slow down sampling automatically while the window is in the background.
        let activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            let throttled = this.settings.background_throttle && !window.is_window_active();
            this.collector.set_throttled(throttled);
            cx.notify();
        });

        // Follow macOS appearance switches when using the native system theme.
        let appearance_sub = cx.observe_window_appearance(window, |this, window, cx| {
            if this.settings.theme_preset == ThemePreset::System
                && this.settings.dark_mode.is_none()
            {
                let dark = matches!(
                    window.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                );
                themes::apply_theme(ThemePreset::System, dark, Some(window), cx);
                cx.notify();
            }
        });

        let snapshot = collector.snapshot();
        let last_generation = collector.generation();
        let refresh_interval_ms = settings.interval_ms;
        let sidebar_collapsed = settings.sidebar_collapsed;

        // Poll the atomic generation counter so the UI only redraws when new telemetry arrives.
        let poll_task = cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;

                let updated = weak.update(cx, |this, cx| {
                    let generation = this.collector.generation();
                    if generation != this.last_generation {
                        this.last_generation = generation;
                        this.snapshot = this.collector.snapshot();
                        this.rebuild_process_rows();
                        this.rebuild_socket_rows();
                        if this.active_tab == Some(MonitorTab::Processes)
                            && let Some(pid) = this.selected_pid
                        {
                            this.selected_fd_summary = this.collector.process_fd_summary(pid);
                        }
                        cx.notify();
                    }
                });

                if updated.is_err() {
                    break;
                }
            }
        });

        let active_tab = Some(initial_tab.unwrap_or(MonitorTab::Overview));
        collector.set_collect_sockets(active_tab == Some(MonitorTab::StorageNet));

        let mut app = Self {
            collector,
            settings,
            snapshot,
            last_generation,
            locale,
            sidebar_collapsed,
            open_tabs: MonitorTab::ALL.to_vec(),
            active_tab,
            search_input,
            search_query: String::new(),
            tree_mode: false,
            process_scope: ProcessScope::All,
            process_preset: ProcessColumnPreset::Overview,
            sort_key: ProcessSortKey::Cpu,
            sort_order: SortOrder::Desc,
            selected_pid: None,
            selected_exe_path: None,
            selected_fd_summary: None,
            signal_notice: None,
            process_rows: Vec::new(),
            process_row_sizes: Rc::new(Vec::new()),
            proc_scroll: VirtualListScrollHandle::new(),
            proc_h_scroll: ScrollHandle::new(),
            proc_col_widths: HashMap::new(),
            proc_resizing_col: None,
            socket_search_input,
            socket_search_query: String::new(),
            socket_proto_filter: SocketProtoFilter::All,
            socket_state_filter: SocketStateFilter::All,
            socket_sort_key: SocketSortKey::State,
            socket_sort_order: SortOrder::Asc,
            socket_rows: Vec::new(),
            socket_row_sizes: Rc::new(Vec::new()),
            socket_scroll: VirtualListScrollHandle::new(),
            socket_h_scroll: ScrollHandle::new(),
            socket_col_widths: HashMap::new(),
            socket_resizing_col: None,
            refresh_interval_ms,
            _subscriptions: vec![
                search_sub,
                socket_search_sub,
                activation_sub,
                appearance_sub,
            ],
            _poll_task: poll_task,
        };
        app.rebuild_process_rows();
        app.rebuild_socket_rows();
        app
    }

    pub(crate) fn selected_process(&self) -> Option<&ProcessInfo> {
        let pid = self.selected_pid?;
        self.snapshot.processes.iter().find(|p| p.pid == pid)
    }

    pub(crate) fn set_tree_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.tree_mode != enabled {
            self.tree_mode = enabled;
            self.rebuild_process_rows();
            cx.notify();
        }
    }

    pub(crate) fn set_process_scope(&mut self, scope: ProcessScope, cx: &mut Context<Self>) {
        if self.process_scope != scope {
            self.process_scope = scope;
            self.rebuild_process_rows();
            cx.notify();
        }
    }

    pub(crate) fn set_process_preset(
        &mut self,
        preset: ProcessColumnPreset,
        cx: &mut Context<Self>,
    ) {
        if self.process_preset != preset {
            self.process_preset = preset;
            self.sort_key = preset.default_sort();
            self.sort_order = SortOrder::Desc;
            self.proc_h_scroll.set_offset(point(px(0.), px(0.)));
            self.rebuild_process_rows();
            cx.notify();
        }
    }

    pub(crate) fn column_width(&self, col: ProcessColumn) -> Pixels {
        self.proc_col_widths
            .get(&col)
            .copied()
            .unwrap_or_else(|| col.default_width())
    }

    pub(crate) fn start_col_resize(
        &mut self,
        col: ProcessColumn,
        origin_x: Pixels,
        cx: &mut Context<Self>,
    ) {
        let width = self.column_width(col);
        self.proc_resizing_col = Some((col, origin_x, width));
        cx.notify();
    }

    pub(crate) fn update_col_resize(
        &mut self,
        col: ProcessColumn,
        current_x: Pixels,
        cx: &mut Context<Self>,
    ) {
        if let Some((active_col, origin_x, origin_w)) = self.proc_resizing_col
            && active_col == col
        {
            let next = (origin_w + (current_x - origin_x)).clamp(col.min_width(), col.max_width());
            self.proc_col_widths.insert(col, next);
            cx.notify();
        }
    }

    pub(crate) fn finish_col_resize(&mut self, cx: &mut Context<Self>) {
        if self.proc_resizing_col.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn reset_col_width(&mut self, col: ProcessColumn, cx: &mut Context<Self>) {
        self.proc_resizing_col = None;
        if self.proc_col_widths.remove(&col).is_some() {
            cx.notify();
        }
    }

    pub(crate) fn toggle_sort(&mut self, key: ProcessSortKey, cx: &mut Context<Self>) {
        if self.sort_key == key {
            self.sort_order = self.sort_order.toggle();
        } else {
            self.sort_key = key;
            self.sort_order = match key {
                ProcessSortKey::Pid
                | ProcessSortKey::Name
                | ProcessSortKey::User
                | ProcessSortKey::Kind
                | ProcessSortKey::State => SortOrder::Asc,
                _ => SortOrder::Desc,
            };
        }
        self.rebuild_process_rows();
        cx.notify();
    }

    pub(crate) fn send_signal(&mut self, pid: u32, force: bool, cx: &mut Context<Self>) {
        let s = self.locale.strings();
        match self.collector.signal_process(pid, force) {
            Ok(()) => {
                let prefix = if force {
                    s.signal_sent_kill
                } else {
                    s.signal_sent_term
                };
                self.signal_notice = Some((true, format!("{prefix} {pid}")));
            }
            Err(err) => {
                self.signal_notice = Some((false, format!("{} {pid}: {err}", s.signal_failed)));
            }
        }
        cx.notify();
    }

    pub(crate) fn set_socket_proto_filter(
        &mut self,
        filter: SocketProtoFilter,
        cx: &mut Context<Self>,
    ) {
        if self.socket_proto_filter != filter {
            self.socket_proto_filter = filter;
            self.rebuild_socket_rows();
            cx.notify();
        }
    }

    pub(crate) fn socket_column_width(&self, col: SocketColumn) -> Pixels {
        self.socket_col_widths
            .get(&col)
            .copied()
            .unwrap_or_else(|| col.default_width())
    }

    pub(crate) fn start_socket_col_resize(
        &mut self,
        col: SocketColumn,
        origin_x: Pixels,
        cx: &mut Context<Self>,
    ) {
        let width = self.socket_column_width(col);
        self.socket_resizing_col = Some((col, origin_x, width));
        cx.notify();
    }

    pub(crate) fn update_socket_col_resize(
        &mut self,
        col: SocketColumn,
        current_x: Pixels,
        cx: &mut Context<Self>,
    ) {
        if let Some((active_col, origin_x, origin_w)) = self.socket_resizing_col
            && active_col == col
        {
            let next = (origin_w + (current_x - origin_x)).clamp(col.min_width(), col.max_width());
            self.socket_col_widths.insert(col, next);
            cx.notify();
        }
    }

    pub(crate) fn finish_socket_col_resize(&mut self, cx: &mut Context<Self>) {
        if self.socket_resizing_col.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn reset_socket_col_width(&mut self, col: SocketColumn, cx: &mut Context<Self>) {
        self.socket_resizing_col = None;
        if self.socket_col_widths.remove(&col).is_some() {
            cx.notify();
        }
    }

    pub(crate) fn set_socket_state_filter(
        &mut self,
        filter: SocketStateFilter,
        cx: &mut Context<Self>,
    ) {
        if self.socket_state_filter != filter {
            self.socket_state_filter = filter;
            self.rebuild_socket_rows();
            cx.notify();
        }
    }

    pub(crate) fn toggle_socket_sort(&mut self, key: SocketSortKey, cx: &mut Context<Self>) {
        if self.socket_sort_key == key {
            self.socket_sort_order = self.socket_sort_order.toggle();
        } else {
            self.socket_sort_key = key;
            self.socket_sort_order = match key {
                SocketSortKey::Traffic => SortOrder::Desc,
                _ => SortOrder::Asc,
            };
        }
        self.rebuild_socket_rows();
        cx.notify();
    }

    fn sync_socket_collection(&self) {
        self.collector
            .set_collect_sockets(self.active_tab == Some(MonitorTab::StorageNet));
    }

    fn open_or_focus_tab(&mut self, tab: MonitorTab, cx: &mut Context<Self>) {
        if !self.open_tabs.contains(&tab) {
            self.open_tabs.push(tab);
        }
        self.active_tab = Some(tab);
        self.sync_socket_collection();
        cx.notify();
    }

    fn close_tab(&mut self, tab: MonitorTab, cx: &mut Context<Self>) {
        if let Some(pos) = self.open_tabs.iter().position(|&t| t == tab) {
            self.open_tabs.remove(pos);
            if self.active_tab == Some(tab) {
                self.active_tab = if self.open_tabs.is_empty() {
                    None
                } else {
                    let next_idx = pos.min(self.open_tabs.len() - 1);
                    Some(self.open_tabs[next_idx])
                };
            }
            self.sync_socket_collection();
            cx.notify();
        }
    }

    pub(crate) fn select_process(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.selected_pid = Some(pid);
        self.selected_exe_path = self.collector.process_path(pid);
        self.selected_fd_summary = self.collector.process_fd_summary(pid);
        self.signal_notice = None;
        cx.notify();
    }

    pub(crate) fn inspect_process(&mut self, pid: u32, cx: &mut Context<Self>) {
        self.selected_pid = Some(pid);
        self.selected_exe_path = self.collector.process_path(pid);
        self.selected_fd_summary = self.collector.process_fd_summary(pid);
        self.signal_notice = None;
        self.open_or_focus_tab(MonitorTab::Processes, cx);
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.settings.sidebar_collapsed = self.sidebar_collapsed;
        self.settings.save();
        cx.notify();
    }

    fn toggle_locale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.locale = self.locale.toggle();
        self.settings.locale = Some(self.locale);
        self.settings.save();
        cx.set_global(CurrentLocale(self.locale));
        sync_component_locale(self.locale);
        sync_app_menus(self.locale, cx);
        let placeholder = self.locale.strings().processes_search_placeholder;
        self.search_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
        });
        let socket_placeholder = self.locale.strings().sockets_search_placeholder;
        self.socket_search_input.update(cx, |input, cx| {
            input.set_placeholder(socket_placeholder, window, cx);
        });
        cx.notify();
    }

    fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.settings.theme_preset.next();
        self.settings.theme_preset = next;
        let dark = self
            .settings
            .dark_mode
            .unwrap_or_else(|| cx.theme().mode.is_dark());
        themes::apply_theme(next, dark, Some(window), cx);
        self.settings.save();
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next_dark = !cx.theme().mode.is_dark();
        // Switching to Light while on a dark-only palette returns cleanly to macOS Native Light.
        if !next_dark && self.settings.theme_preset != ThemePreset::System {
            self.settings.theme_preset = ThemePreset::System;
        }
        self.settings.dark_mode = Some(next_dark);
        themes::apply_theme(self.settings.theme_preset, next_dark, Some(window), cx);
        self.settings.save();
        cx.notify();
    }

    fn toggle_bg_throttle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.background_throttle = !self.settings.background_throttle;
        let throttled = self.settings.background_throttle && !window.is_window_active();
        self.collector.set_throttled(throttled);
        self.settings.save();
        cx.notify();
    }

    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        let paused = !self.collector.is_paused();
        self.collector.set_paused(paused);
        cx.notify();
    }

    fn cycle_interval(&mut self, cx: &mut Context<Self>) {
        let next_ms = match self.refresh_interval_ms {
            500 => 1000,
            1000 => 2000,
            _ => 500,
        };
        self.refresh_interval_ms = next_ms;
        self.settings.interval_ms = next_ms;
        self.collector.set_interval(Duration::from_millis(next_ms));
        self.settings.save();
        cx.notify();
    }

    fn rebuild_process_rows(&mut self) {
        self.process_rows = build_process_rows(
            &self.snapshot.processes,
            &self.search_query,
            self.process_scope,
            self.snapshot.current_uid,
            self.sort_key,
            self.sort_order,
            self.tree_mode,
        );
        self.process_row_sizes = Rc::new(vec![
            size(px(1.), PROCESS_ROW_HEIGHT);
            self.process_rows.len()
        ]);
    }

    fn rebuild_socket_rows(&mut self) {
        self.socket_rows = filter_and_sort_sockets(
            &self.snapshot.sockets,
            &self.socket_search_query,
            self.socket_proto_filter,
            self.socket_state_filter,
            self.socket_sort_key,
            self.socket_sort_order,
        );
        self.socket_row_sizes = Rc::new(vec![
            size(px(1.), SOCKET_ROW_HEIGHT);
            self.socket_rows.len()
        ]);
    }

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.locale.strings();
        let theme = cx.theme();
        let paused = self.collector.is_paused();
        let throttled = self.collector.is_throttled();
        let is_dark = theme.mode.is_dark();

        let interval_label = match self.refresh_interval_ms {
            500 => "0.5s",
            1000 => "1.0s",
            _ => "2.0s",
        };
        let (status_dot, status_text) = if paused {
            (theme.yellow, s.status_paused)
        } else if throttled {
            (theme.cyan, s.status_low_power)
        } else {
            (theme.green, s.status_running)
        };

        TitleBar::new().child(
            h_flex()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .justify_between()
                .gap_2()
                .pr_3()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .items_center()
                        .gap_2()
                        .child(
                            Button::new("toggle-sidebar")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(LucideIcon::PanelLeft).small())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_sidebar(cx);
                                })),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .text_sm()
                                .font_bold()
                                .text_color(theme.foreground)
                                .child(s.app_title),
                        )
                        .when(!self.snapshot.cpu.brand.is_empty(), |this| {
                            this.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_md()
                                    .bg(theme.muted)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(self.snapshot.cpu.brand.clone()),
                            )
                        })
                        .child(
                            h_flex()
                                .flex_shrink_0()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(status_dot.opacity(0.14))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .size(px(6.))
                                        .rounded_full()
                                        .bg(status_dot),
                                )
                                .child(
                                    div()
                                        .whitespace_nowrap()
                                        .text_xs()
                                        .font_medium()
                                        .text_color(status_dot)
                                        .child(status_text),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("btn-eco")
                                .xsmall()
                                .icon(Icon::new(LucideIcon::Leaf).xsmall())
                                .label(s.status_low_power)
                                .with_variant(if self.settings.background_throttle {
                                    gpui_kit::component::button::ButtonVariant::Secondary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_bg_throttle(window, cx);
                                })),
                        )
                        .child(
                            Button::new("btn-interval")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(LucideIcon::Clock).xsmall())
                                .label(interval_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cycle_interval(cx);
                                })),
                        )
                        .child(
                            Button::new("btn-pause")
                                .ghost()
                                .xsmall()
                                .icon(
                                    Icon::new(if paused {
                                        LucideIcon::Play
                                    } else {
                                        LucideIcon::Pause
                                    })
                                    .xsmall(),
                                )
                                .label(if paused {
                                    s.action_resume
                                } else {
                                    s.action_pause
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_pause(cx);
                                })),
                        )
                        .child(
                            Button::new("btn-palette")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(LucideIcon::Palette).xsmall())
                                .label(self.settings.theme_preset.label(s))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cycle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("btn-locale")
                                .secondary()
                                .xsmall()
                                .icon(Icon::new(LucideIcon::Globe).xsmall())
                                .label(self.locale.badge())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_locale(window, cx);
                                })),
                        )
                        .child(
                            Button::new("btn-theme")
                                .ghost()
                                .xsmall()
                                .icon(
                                    Icon::new(if is_dark {
                                        LucideIcon::Sun
                                    } else {
                                        LucideIcon::Moon
                                    })
                                    .xsmall(),
                                )
                                .label(if is_dark {
                                    s.action_light_mode
                                } else {
                                    s.action_dark_mode
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        ),
                ),
        )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.locale.strings();
        let theme = cx.theme();
        let snap = &self.snapshot;

        let cpu_badge = format_pct(snap.cpu.total_usage_pct);
        let mem_badge = format_bytes(snap.memory.used_bytes);
        let gpu_power_badge = snap
            .hardware
            .power
            .system_watts
            .or(snap.hardware.power.soc_watts)
            .map(format_watts)
            .or_else(|| snap.hardware.gpu.utilization_pct.map(format_pct))
            .unwrap_or_default();
        let net_badge = if snap.total_net_tx_per_sec > snap.total_net_rx_per_sec
            && snap.total_net_tx_per_sec >= 1024.0
        {
            format!("↑{}", format_rate_compact(snap.total_net_tx_per_sec))
        } else {
            format!("↓{}", format_rate_compact(snap.total_net_rx_per_sec))
        };
        let proc_badge = snap.processes.len().to_string();
        let active_tab = self.active_tab;

        let menu = SidebarMenu::new()
            .child(
                SidebarMenuItem::new(MonitorTab::Overview.label(s))
                    .id("nav-overview")
                    .icon(Icon::new(MonitorTab::Overview.icon()))
                    .active(active_tab == Some(MonitorTab::Overview))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::Overview, cx);
                    })),
            )
            .child(
                SidebarMenuItem::new(MonitorTab::Cpu.label(s))
                    .id("nav-cpu")
                    .icon(Icon::new(MonitorTab::Cpu.icon()))
                    .active(active_tab == Some(MonitorTab::Cpu))
                    .suffix(move |_, cx| {
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(cpu_badge.clone())
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::Cpu, cx);
                    })),
            )
            .child(
                SidebarMenuItem::new(MonitorTab::Memory.label(s))
                    .id("nav-memory")
                    .icon(Icon::new(MonitorTab::Memory.icon()))
                    .active(active_tab == Some(MonitorTab::Memory))
                    .suffix(move |_, cx| {
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(mem_badge.clone())
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::Memory, cx);
                    })),
            )
            .child(
                SidebarMenuItem::new(MonitorTab::GpuPower.label(s))
                    .id("nav-gpu-power")
                    .icon(Icon::new(MonitorTab::GpuPower.icon()))
                    .active(active_tab == Some(MonitorTab::GpuPower))
                    .suffix(move |_, cx| {
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(gpu_power_badge.clone())
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::GpuPower, cx);
                    })),
            )
            .child(
                SidebarMenuItem::new(MonitorTab::StorageNet.label(s))
                    .id("nav-storage-net")
                    .icon(Icon::new(MonitorTab::StorageNet.icon()))
                    .active(active_tab == Some(MonitorTab::StorageNet))
                    .suffix(move |_, cx| {
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(net_badge.clone())
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::StorageNet, cx);
                    })),
            )
            .child(
                SidebarMenuItem::new(MonitorTab::Processes.label(s))
                    .id("nav-processes")
                    .icon(Icon::new(MonitorTab::Processes.icon()))
                    .active(active_tab == Some(MonitorTab::Processes))
                    .suffix(move |_, cx| {
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(cx.theme().muted_foreground)
                            .child(proc_badge.clone())
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::Processes, cx);
                    })),
            );

        let header: AnyElement = if self.sidebar_collapsed {
            Button::new("sb-header-expand")
                .ghost()
                .small()
                .w_full()
                .icon(Icon::new(ComponentIcon::PanelLeftOpen).small())
                .tooltip_with_action(s.menu_toggle_sidebar, &ToggleSidebar, None)
                .tooltip_placement(Placement::Right)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_sidebar(cx);
                }))
                .into_any_element()
        } else {
            SidebarHeader::new()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_or_focus_tab(MonitorTab::Overview, cx);
                    }),
                )
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap_0p5()
                        .overflow_hidden()
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.sidebar_foreground)
                                .truncate()
                                .child(if snap.hostname.is_empty() {
                                    s.app_title.to_string()
                                } else {
                                    snap.hostname.clone()
                                }),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(format!(
                                    "{} · {} {}",
                                    snap.os_version,
                                    s.uptime,
                                    format_duration(snap.uptime_secs)
                                )),
                        ),
                )
                .into_any_element()
        };

        let cpu_pct = snap.cpu.total_usage_pct;
        let mem_pct = snap.memory.used_pct();
        let footer: AnyElement = if self.sidebar_collapsed {
            let status_color = usage_color(cpu_pct.max(mem_pct), cx);
            let status_tip = format!(
                "{} · CPU {} · {} {}",
                s.sidebar_live_status,
                format_pct(cpu_pct),
                s.tab_memory,
                format_pct(mem_pct),
            );
            Button::new("sb-footer-status")
                .ghost()
                .small()
                .w_full()
                .icon(
                    Icon::new(LucideIcon::Activity)
                        .small()
                        .text_color(status_color),
                )
                .tooltip(status_tip)
                .tooltip_placement(Placement::Right)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_sidebar(cx);
                }))
                .into_any_element()
        } else {
            SidebarFooter::new()
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .overflow_hidden()
                        .gap_2()
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.muted_foreground)
                                .child(s.sidebar_live_status),
                        )
                        .child(
                            v_flex()
                                .id("sb-status-cpu")
                                .w_full()
                                .min_w_0()
                                .gap_1()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_or_focus_tab(MonitorTab::Cpu, cx);
                                }))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .text_xs()
                                        .child(div().min_w_0().truncate().child("CPU"))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .whitespace_nowrap()
                                                .font_family(theme.mono_font_family.clone())
                                                .child(format_pct(cpu_pct)),
                                        ),
                                )
                                .child(
                                    Progress::new("sb-cpu")
                                        .value(cpu_pct)
                                        .color(usage_color(cpu_pct, cx))
                                        .xsmall(),
                                ),
                        )
                        .child(
                            v_flex()
                                .id("sb-status-mem")
                                .w_full()
                                .min_w_0()
                                .gap_1()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_or_focus_tab(MonitorTab::Memory, cx);
                                }))
                                .child(
                                    h_flex()
                                        .w_full()
                                        .min_w_0()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .text_xs()
                                        .child(div().min_w_0().truncate().child(s.tab_memory))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .whitespace_nowrap()
                                                .font_family(theme.mono_font_family.clone())
                                                .child(format_pct(mem_pct)),
                                        ),
                                )
                                .child(
                                    Progress::new("sb-mem")
                                        .value(mem_pct)
                                        .color(usage_color(mem_pct, cx))
                                        .xsmall(),
                                ),
                        ),
                )
                .into_any_element()
        };

        Sidebar::new("rtop-sidebar")
            .w(px(230.))
            .collapsed(self.sidebar_collapsed)
            .header(header)
            .child(SidebarGroup::new(s.sidebar_monitor).child(menu))
            .footer(footer)
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.locale.strings();
        let selected_idx = self
            .active_tab
            .and_then(|active| self.open_tabs.iter().position(|&t| t == active));
        let can_close = self.open_tabs.len() > 1;

        let mut bar = TabBar::new("rtop-tabs")
            .w_full()
            .min_w_0()
            .underline()
            .small()
            .menu(true)
            .px_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().tab_bar)
            .on_click(cx.listener(|this, idx: &usize, _, cx| {
                if let Some(&tab) = this.open_tabs.get(*idx) {
                    this.active_tab = Some(tab);
                    this.sync_socket_collection();
                    cx.notify();
                }
            }));

        if let Some(idx) = selected_idx {
            bar = bar.selected_index(idx);
        }

        for &tab in &self.open_tabs {
            let mut item = Tab::new()
                .prefix(Icon::new(tab.icon()).xsmall().mr_1p5())
                .label(tab.label(s));

            if can_close {
                let close_id = SharedString::from(format!("close-tab-{tab:?}"));
                item = item.suffix(
                    Button::new(close_id)
                        .ghost()
                        .xsmall()
                        .compact()
                        .icon(Icon::new(LucideIcon::X).xsmall())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_tab(tab, cx);
                        })),
                );
            }
            bar = bar.child(item);
        }

        bar
    }

    fn render_active_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.locale.strings();
        let entity = cx.entity();
        let on_select_process = move |pid: u32, _window: &mut Window, cx: &mut App| {
            entity.update(cx, |this, cx| this.inspect_process(pid, cx));
        };

        match self.active_tab {
            Some(MonitorTab::Overview) => {
                overview::render_overview(&self.snapshot, s, on_select_process, cx)
                    .into_any_element()
            }
            Some(MonitorTab::Cpu) => {
                cpu::render_cpu(&self.snapshot, s, on_select_process, cx).into_any_element()
            }
            Some(MonitorTab::Memory) => {
                memory::render_memory(&self.snapshot, s, on_select_process, cx).into_any_element()
            }
            Some(MonitorTab::GpuPower) => {
                gpu_power::render_gpu_power(&self.snapshot, s, cx).into_any_element()
            }
            Some(MonitorTab::Processes) => processes::render_processes(self, cx).into_any_element(),
            Some(MonitorTab::StorageNet) => {
                storage_net::render_storage_net(self, cx).into_any_element()
            }
            None => v_flex()
                .size_full()
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .justify_center()
                .px_4()
                .gap_3()
                .child(
                    div()
                        .max_w_full()
                        .text_center()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(s.all_tabs_closed_hint),
                )
                .child(
                    Button::new("reopen-overview")
                        .primary()
                        .small()
                        .label(s.open_overview)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_or_focus_tab(MonitorTab::Overview, cx);
                        })),
                )
                .into_any_element(),
        }
    }
}

impl Render for RtopApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        v_flex()
            .size_full()
            .overflow_hidden()
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.toggle_sidebar(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleLocale, window, cx| {
                this.toggle_locale(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleTheme, window, cx| {
                this.cycle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleAppearance, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleBgThrottle, window, cx| {
                this.toggle_bg_throttle(window, cx);
            }))
            .on_action(cx.listener(|this, _: &TogglePause, _, cx| {
                this.toggle_pause(cx);
            }))
            .on_action(cx.listener(|this, _: &CloseActiveTab, _, cx| {
                if this.open_tabs.len() > 1
                    && let Some(active) = this.active_tab
                {
                    this.close_tab(active, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectTab1, _, cx| {
                this.open_or_focus_tab(MonitorTab::Overview, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab2, _, cx| {
                this.open_or_focus_tab(MonitorTab::Cpu, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab3, _, cx| {
                this.open_or_focus_tab(MonitorTab::Memory, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab4, _, cx| {
                this.open_or_focus_tab(MonitorTab::GpuPower, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab5, _, cx| {
                this.open_or_focus_tab(MonitorTab::StorageNet, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectTab6, _, cx| {
                this.open_or_focus_tab(MonitorTab::Processes, cx);
            }))
            .child(self.render_title_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(self.render_tab_bar(cx))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(self.render_active_body(cx)),
                            ),
                    ),
            )
    }
}

fn sync_component_locale(locale: Locale) {
    let code = match locale {
        Locale::En => "en",
        Locale::Zh => "zh-CN",
    };
    gpui_kit::component::set_locale(code);
}
