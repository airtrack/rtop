//! Native macOS Menu Bar status item with mini live CPU/Memory bar charts and dropdown actions.

#[cfg(target_os = "macos")]
mod macos;

use crate::i18n::Locale;
use crate::model::SystemSnapshot;
use crate::ui::MonitorTab;

/// Commands emitted when the user clicks an action inside the macOS Menu Bar dropdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenWindow(Option<MonitorTab>),
    TogglePause,
    Quit,
}

/// Platform handle for the top macOS Menu Bar status item.
pub struct StatusBarTray {
    #[cfg(target_os = "macos")]
    inner: Option<macos::MacStatusBar>,
}

impl StatusBarTray {
    /// Creates and installs the Menu Bar status item. Must be called on the main thread.
    pub fn new(locale: Locale) -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                inner: macos::MacStatusBar::new(locale),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = locale;
            Self {}
        }
    }

    /// Updates the rendered Retina CPU/Memory bar-chart icon and dropdown telemetry rows.
    pub fn update(&mut self, snapshot: &SystemSnapshot, paused: bool, locale: Locale) {
        #[cfg(target_os = "macos")]
        if let Some(ref mut inner) = self.inner {
            inner.update(snapshot, paused, locale);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (snapshot, paused, locale);
        }
    }

    /// Drains any pending commands triggered from the Menu Bar dropdown.
    pub fn drain_commands(&self) -> Vec<TrayCommand> {
        #[cfg(target_os = "macos")]
        {
            macos::drain_commands()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Vec::new()
        }
    }
}

/// Shows (`Regular`) or hides (`Accessory`) the macOS Dock icon. Must be called on the main thread.
pub fn set_dock_icon_visible(visible: bool) {
    #[cfg(target_os = "macos")]
    macos::set_dock_icon_visible(visible);
    #[cfg(not(target_os = "macos"))]
    let _ = visible;
}
