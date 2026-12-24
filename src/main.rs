//! Binary entry point for `rtop`, a native macOS system monitor built with Rust and `gpui-kit`.

use std::time::Duration;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use rtop::collector::{CollectorConfig, CollectorHandle};
use rtop::config::AppSettings;
use rtop::ui::{RtopApp, bind_keys};

fn main() {
    let settings = AppSettings::load();
    let collector = CollectorHandle::spawn(CollectorConfig {
        interval: Duration::from_millis(settings.interval_ms),
        ..CollectorConfig::default()
    });
    let collector_for_quit = collector.clone();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            bind_keys(cx);

            cx.on_app_quit(move |_| {
                collector_for_quit.shutdown();
                async {}
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1260.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(620.))),
                ..TitleBar::window_options()
            };

            let handle = collector.clone();
            let initial_settings = settings.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| RtopApp::new(handle, initial_settings, window, cx))
            })
            .detach_and_log_err(cx);

            cx.activate(true);
        });
}
