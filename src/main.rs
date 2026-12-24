//! Binary entry point for `rtop`, a native macOS system monitor built with Rust and `gpui-kit`.

use std::time::Duration;

use rtop::collector::{CollectorConfig, CollectorHandle};
use rtop::config::AppSettings;
use rtop::i18n::Locale;
use rtop::ui::{QuitApp, ShowMainWindow, bind_keys, show_or_open_main_window, sync_app_menus};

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

    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);

    // Reopen the main window when clicking the macOS Dock icon or re-launching with no visible windows.
    app.on_reopen(move |cx| {
        show_or_open_main_window(&collector_for_reopen, cx);
    });

    app.run(move |cx| {
        gpui_kit::init(cx);
        bind_keys(cx);
        sync_app_menus(initial_locale, cx);

        // Global app-level actions keep Cmd+Q and Cmd+N working even when all windows are closed.
        cx.on_action(|_: &QuitApp, cx| cx.quit());
        cx.on_action(move |_: &ShowMainWindow, cx| {
            show_or_open_main_window(&collector_for_show, cx);
        });

        // Keep the process alive in the Dock when closed, but drop sampling to low-power mode.
        cx.on_window_closed(move |cx, _| {
            if cx.windows().is_empty() {
                collector_for_close.set_throttled(true);
            }
        })
        .detach();

        cx.on_app_quit(move |_| {
            collector_for_quit.shutdown();
            async {}
        })
        .detach();

        show_or_open_main_window(&collector, cx);
    });
}
