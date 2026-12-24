//! Binary entry point for `rtop`, a native macOS system monitor built with Rust and `gpui-kit`.

use std::time::Duration;

use rtop::collector::{CollectorConfig, CollectorHandle};
use rtop::config::AppSettings;
use rtop::i18n::Locale;
use rtop::tray::{StatusBarTray, TrayCommand, set_dock_icon_visible};
use rtop::ui::{
    CurrentLocale, QuitApp, ShowMainWindow, bind_keys, show_or_open_main_window, sync_app_menus,
};

fn main() {
    let settings = AppSettings::load();
    let initial_locale = settings.locale.unwrap_or_else(Locale::detect);
    let collector = CollectorHandle::spawn(CollectorConfig {
        interval: Duration::from_millis(settings.interval_ms),
        ..CollectorConfig::default()
    });

    let collector_for_quit = collector.clone();
    let collector_for_reopen = collector.clone();
    let collector_for_show = collector.clone();
    let collector_for_close = collector.clone();
    let collector_for_tray = collector.clone();

    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);

    // Reopen the main window and restore the Dock icon when launched again with no visible windows.
    app.on_reopen(move |cx| {
        show_or_open_main_window(&collector_for_reopen, None, cx);
    });

    app.run(move |cx| {
        gpui_kit::init(cx);
        cx.set_global(CurrentLocale(initial_locale));
        bind_keys(cx);
        sync_app_menus(initial_locale, cx);

        // Install the persistent macOS Menu Bar status item with mini CPU/Memory bar charts.
        let mut tray = StatusBarTray::new(initial_locale);

        // Global app-level actions keep Cmd+Q and Cmd+N working even when all windows are closed.
        cx.on_action(|_: &QuitApp, cx| cx.quit());
        cx.on_action(move |_: &ShowMainWindow, cx| {
            show_or_open_main_window(&collector_for_show, None, cx);
        });

        // When the last window closes, hide the Dock icon and keep lightweight Menu Bar sampling.
        cx.on_window_closed(move |cx, _| {
            if cx.windows().is_empty() {
                collector_for_close.set_window_hidden(true);
                set_dock_icon_visible(false);
            }
        })
        .detach();

        cx.on_app_quit(move |_| {
            collector_for_quit.shutdown();
            async {}
        })
        .detach();

        // Foreground app-lifetime loop keeping the Menu Bar icon, dropdown, and actions responsive.
        cx.spawn(async move |cx| {
            let mut last_gen: u64 = u64::MAX;
            let mut last_paused = false;
            let mut last_locale = initial_locale;

            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;

                let commands = tray.drain_commands();
                let keep_running = cx.update(|cx| {
                    for cmd in commands {
                        match cmd {
                            TrayCommand::OpenWindow(tab) => {
                                show_or_open_main_window(&collector_for_tray, tab, cx);
                            }
                            TrayCommand::TogglePause => {
                                let next = !collector_for_tray.is_paused();
                                collector_for_tray.set_paused(next);
                            }
                            TrayCommand::Quit => {
                                cx.quit();
                                return false;
                            }
                        }
                    }

                    let generation = collector_for_tray.generation();
                    let paused = collector_for_tray.is_paused();
                    let locale = cx
                        .try_global::<CurrentLocale>()
                        .map(|g| g.0)
                        .unwrap_or(initial_locale);

                    if generation != last_gen || paused != last_paused || locale != last_locale {
                        last_gen = generation;
                        last_paused = paused;
                        last_locale = locale;
                        let snap = collector_for_tray.snapshot();
                        tray.update(&snap, paused, locale);
                    }
                    true
                });

                if !keep_running {
                    break;
                }
            }
        })
        .detach();

        show_or_open_main_window(&collector, None, cx);
    });
}
