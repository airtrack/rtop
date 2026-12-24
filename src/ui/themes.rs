//! Curated macOS and btop-inspired color themes layered over `gpui-kit`'s global `Theme`.

use gpui_kit::component::{Theme, ThemeColor, ThemeMode};
use gpui_kit::*;

use crate::config::ThemePreset;

struct Palette {
    bg: u32,
    surface: u32,
    sidebar: u32,
    elevated: u32,
    border: u32,
    fg: u32,
    muted_fg: u32,
    primary: u32,
    primary_fg: u32,
    blue: u32,
    cyan: u32,
    green: u32,
    yellow: u32,
    magenta: u32,
    red: u32,
}

/// Authentic macOS Dark Aqua palette (HIG window `#1E1E1E`, cards `#262626`, Apple system accents).
const MACOS_DARK: Palette = Palette {
    bg: 0x1e1e1e,
    surface: 0x262626,
    sidebar: 0x242426,
    elevated: 0x323235,
    border: 0x38383a,
    fg: 0xebebf0,
    muted_fg: 0x98989d,
    primary: 0x0a84ff,
    primary_fg: 0xffffff,
    blue: 0x0a84ff,
    cyan: 0x64d2ff,
    green: 0x30d158,
    yellow: 0xff9f0a,
    magenta: 0xbf5af2,
    red: 0xff453a,
};

const TOKYO_NIGHT: Palette = Palette {
    bg: 0x1a1b26,
    surface: 0x202333,
    sidebar: 0x16161e,
    elevated: 0x292e42,
    border: 0x333852,
    fg: 0xc0caf5,
    muted_fg: 0x7982a9,
    primary: 0x7aa2f7,
    primary_fg: 0x15161e,
    blue: 0x7aa2f7,
    cyan: 0x7dcfff,
    green: 0x9ece6a,
    yellow: 0xe0af68,
    magenta: 0xbb9af7,
    red: 0xf7768e,
};

const DRACULA: Palette = Palette {
    bg: 0x282a36,
    surface: 0x2f3241,
    sidebar: 0x21222c,
    elevated: 0x3b3e52,
    border: 0x44475a,
    fg: 0xf8f8f2,
    muted_fg: 0x96a2c7,
    primary: 0xbd93f9,
    primary_fg: 0x21222c,
    blue: 0x8be9fd,
    cyan: 0x8be9fd,
    green: 0x50fa7b,
    yellow: 0xf1fa8c,
    magenta: 0xff79c6,
    red: 0xff5555,
};

const NORD: Palette = Palette {
    bg: 0x2e3440,
    surface: 0x353c4a,
    sidebar: 0x272c36,
    elevated: 0x434c5e,
    border: 0x4c566a,
    fg: 0xeceff4,
    muted_fg: 0xa5b1c5,
    primary: 0x88c0d0,
    primary_fg: 0x242933,
    blue: 0x81a1c1,
    cyan: 0x88c0d0,
    green: 0xa3be8c,
    yellow: 0xebcb8b,
    magenta: 0xb48ead,
    red: 0xbf616a,
};

const CATPPUCCIN: Palette = Palette {
    bg: 0x1e1e2e,
    surface: 0x262638,
    sidebar: 0x181825,
    elevated: 0x313244,
    border: 0x45475a,
    fg: 0xcdd6f4,
    muted_fg: 0x9399b2,
    primary: 0xcba6f7,
    primary_fg: 0x181825,
    blue: 0x89b4fa,
    cyan: 0x89dceb,
    green: 0xa6e3a1,
    yellow: 0xf9e2af,
    magenta: 0xcba6f7,
    red: 0xf38ba8,
};

/// Applies the selected theme preset and light/dark mode to GPUI Kit's global `Theme`.
pub fn apply_theme(
    preset: ThemePreset,
    dark_mode: bool,
    window: Option<&mut Window>,
    cx: &mut App,
) {
    let mode = if preset == ThemePreset::System {
        if dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    } else {
        ThemeMode::Dark
    };

    Theme::change(mode, window, cx);

    let palette = match (preset, dark_mode) {
        (ThemePreset::System, false) => return,
        (ThemePreset::System, true) => &MACOS_DARK,
        (ThemePreset::TokyoNight, _) => &TOKYO_NIGHT,
        (ThemePreset::Dracula, _) => &DRACULA,
        (ThemePreset::Nord, _) => &NORD,
        (ThemePreset::Catppuccin, _) => &CATPPUCCIN,
    };

    Theme::update(cx, |theme| {
        apply_palette(&mut theme.colors, palette);
    });
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn apply_palette(colors: &mut ThemeColor, p: &Palette) {
    let bg = c(p.bg);
    let surface = c(p.surface);
    let sidebar = c(p.sidebar);
    let elevated = c(p.elevated);
    let border = c(p.border);
    let fg = c(p.fg);
    let muted_fg = c(p.muted_fg);
    let primary = c(p.primary);
    let primary_fg = c(p.primary_fg);

    colors.background = bg;
    colors.foreground = fg;
    colors.border = border;
    colors.input = border;
    colors.ring = primary;

    colors.group_box = surface;
    colors.group_box_foreground = fg;
    colors.popover = surface;
    colors.popover_foreground = fg;

    colors.title_bar = sidebar;
    colors.title_bar_border = border;
    colors.status_bar = sidebar;
    colors.status_bar_border = border;

    colors.sidebar = sidebar;
    colors.sidebar_border = border;
    colors.sidebar_foreground = fg;
    colors.sidebar_accent = elevated;
    colors.sidebar_accent_foreground = fg;
    colors.sidebar_primary = primary;
    colors.sidebar_primary_foreground = primary_fg;

    colors.tab_bar = sidebar;
    colors.tab = sidebar;
    colors.tab_active = bg;
    colors.tab_foreground = muted_fg;
    colors.tab_active_foreground = fg;

    colors.muted = elevated;
    colors.muted_foreground = muted_fg;
    colors.accent = elevated;
    colors.accent_foreground = fg;
    colors.secondary = elevated;
    colors.secondary_hover = border;
    colors.secondary_active = border;
    colors.secondary_foreground = fg;

    colors.primary = primary;
    colors.primary_hover = primary.opacity(0.88);
    colors.primary_active = primary.opacity(0.78);
    colors.primary_foreground = primary_fg;

    colors.button = elevated;
    colors.button_hover = border;
    colors.button_active = border;
    colors.button_foreground = fg;
    colors.button_primary = primary;
    colors.button_primary_hover = primary.opacity(0.88);
    colors.button_primary_active = primary.opacity(0.78);
    colors.button_primary_foreground = primary_fg;
    colors.button_secondary = elevated;
    colors.button_secondary_hover = border;
    colors.button_secondary_active = border;
    colors.button_secondary_foreground = fg;

    colors.table = surface;
    colors.table_head = sidebar;
    colors.table_head_foreground = muted_fg;
    colors.table_even = bg.opacity(0.45);
    colors.table_hover = elevated.opacity(0.75);
    colors.table_active = primary.opacity(0.22);
    colors.table_active_border = primary;
    colors.table_row_border = border;

    colors.list = surface;
    colors.list_hover = elevated.opacity(0.75);
    colors.list_active = primary.opacity(0.22);
    colors.list_active_border = primary;

    colors.progress_bar = primary;
    colors.chart_grid = border.opacity(0.5);
    colors.chart_1 = c(p.blue);
    colors.chart_2 = c(p.cyan);
    colors.chart_3 = c(p.green);
    colors.chart_4 = c(p.yellow);
    colors.chart_5 = c(p.magenta);

    colors.blue = c(p.blue);
    colors.cyan = c(p.cyan);
    colors.green = c(p.green);
    colors.yellow = c(p.yellow);
    colors.magenta = c(p.magenta);
    colors.red = c(p.red);

    colors.warning = c(p.yellow);
    colors.warning_hover = c(p.yellow).opacity(0.85);
    colors.warning_active = c(p.yellow).opacity(0.75);
    colors.warning_foreground = primary_fg;
    colors.button_warning = c(p.yellow);
    colors.button_warning_hover = c(p.yellow).opacity(0.85);
    colors.button_warning_active = c(p.yellow).opacity(0.75);
    colors.button_warning_foreground = primary_fg;

    colors.danger = c(p.red);
    colors.danger_hover = c(p.red).opacity(0.85);
    colors.danger_active = c(p.red).opacity(0.75);
    colors.danger_foreground = primary_fg;
    colors.button_danger = c(p.red);
    colors.button_danger_hover = c(p.red).opacity(0.85);
    colors.button_danger_active = c(p.red).opacity(0.75);
    colors.button_danger_foreground = primary_fg;
}
