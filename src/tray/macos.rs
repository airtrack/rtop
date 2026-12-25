//! AppKit `NSStatusItem` + CoreGraphics/CoreText Retina bar-chart menu bar implementation.

use std::collections::VecDeque;
use std::ffi::{CStr, c_char, c_void};
use std::mem::transmute;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};

use crate::format::{format_bytes, format_pct, format_temp, format_watts};
use crate::i18n::Locale;
use crate::model::SystemSnapshot;
use crate::tray::TrayCommand;
use crate::ui::MonitorTab;

type Id = *mut c_void;
type Sel = *mut c_void;
type Class = *mut c_void;
type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFStringRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFAttributedStringRef = *const c_void;
type CGColorSpaceRef = *mut c_void;
type CGContextRef = *mut c_void;
type CGImageRef = *mut c_void;
type CGColorRef = *mut c_void;
type CGPathRef = *const c_void;
type CTFontRef = *const c_void;
type CTLineRef = *const c_void;

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_NS_UTF8_STRING_ENCODING: usize = 4;
const K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST: u32 = 1;
const K_CT_FONT_UI_FONT_SYSTEM: u32 = 2;
const K_CT_FONT_TRAIT_BOLD: u32 = 2;
const NS_APPLICATION_ACTIVATION_POLICY_REGULAR: isize = 0;
const NS_APPLICATION_ACTIVATION_POLICY_ACCESSORY: isize = 1;
const NS_IMAGE_ONLY: usize = 1;

const MENU_HEIGHT_PT: f64 = 22.0;
const RETINA_SCALE: f64 = 2.0;
const BOX_STROKE_PT: f64 = 0.75;
const HALF_STROKE_PT: f64 = BOX_STROKE_PT * 0.5;
const EDGE_PAD_PT: f64 = 1.5;
const CPU_BOX_W: f64 = 19.0;
const MEM_BOX_W: f64 = 8.0;
const ICON_TEXT_GAP_PT: f64 = 3.0;
const DIVIDER_GAP_PT: f64 = 4.5;
const DIVIDER_W: f64 = 0.75;

const TAG_OPEN_MAIN: isize = 1;
const TAG_TAB_OVERVIEW: isize = 10;
const TAG_TAB_CPU: isize = 11;
const TAG_TAB_MEMORY: isize = 12;
const TAG_TAB_GPU_POWER: isize = 13;
const TAG_TAB_PROCESSES: isize = 14;
const TAG_TAB_STORAGE_NET: isize = 15;
const TAG_TOGGLE_PAUSE: isize = 20;
const TAG_QUIT: isize = 30;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGAffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

const IDENTITY_TRANSFORM: CGAffineTransform = CGAffineTransform {
    a: 1.0,
    b: 0.0,
    c: 0.0,
    d: 1.0,
    tx: 0.0,
    ty: 0.0,
};

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Class;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra_bytes: usize) -> Class;
    fn class_addMethod(cls: Class, name: Sel, imp: *const c_void, types: *const c_char) -> bool;
    fn objc_registerClassPair(cls: Class);
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFAllocatorDefault: CFAllocatorRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(cf: CFTypeRef);
    fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external: u8,
    ) -> CFStringRef;
    fn CFDictionaryCreate(
        allocator: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    fn CFAttributedStringCreate(
        alloc: CFAllocatorRef,
        str: CFStringRef,
        attributes: CFDictionaryRef,
    ) -> CFAttributedStringRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> CGColorSpaceRef;
    fn CGColorSpaceRelease(space: CGColorSpaceRef);
    fn CGColorCreateGenericRGB(r: f64, g: f64, b: f64, a: f64) -> CGColorRef;
    fn CGColorRelease(color: CGColorRef);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CGColorSpaceRef,
        bitmap_info: u32,
    ) -> CGContextRef;
    fn CGBitmapContextCreateImage(context: CGContextRef) -> CGImageRef;
    fn CGContextRelease(c: CGContextRef);
    fn CGImageRelease(image: CGImageRef);
    fn CGContextScaleCTM(c: CGContextRef, sx: f64, sy: f64);
    fn CGContextSetShouldAntialias(c: CGContextRef, should_antialias: bool);
    fn CGContextSetAllowsFontSmoothing(c: CGContextRef, allows: bool);
    fn CGContextSetShouldSmoothFonts(c: CGContextRef, should_smooth: bool);
    fn CGContextSetRGBFillColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetRGBStrokeColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetLineWidth(c: CGContextRef, width: f64);
    fn CGContextFillRect(c: CGContextRef, rect: CGRect);
    fn CGContextAddPath(c: CGContextRef, path: CGPathRef);
    fn CGContextFillPath(c: CGContextRef);
    fn CGContextStrokePath(c: CGContextRef);
    fn CGContextSetTextMatrix(c: CGContextRef, t: CGAffineTransform);
    fn CGContextSetTextPosition(c: CGContextRef, x: f64, y: f64);
    fn CGPathCreateWithRoundedRect(
        rect: CGRect,
        corner_width: f64,
        corner_height: f64,
        transform: *const CGAffineTransform,
    ) -> CGPathRef;
    fn CGPathRelease(path: CGPathRef);
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: CFStringRef;
    static kCTForegroundColorAttributeName: CFStringRef;
    fn CTFontCreateUIFontForLanguage(ui_type: u32, size: f64, language: CFStringRef) -> CTFontRef;
    fn CTFontCreateWithName(
        name: CFStringRef,
        size: f64,
        matrix: *const CGAffineTransform,
    ) -> CTFontRef;
    fn CTFontCreateCopyWithSymbolicTraits(
        font: CTFontRef,
        size: f64,
        matrix: *const CGAffineTransform,
        sym_trait_value: u32,
        sym_trait_mask: u32,
    ) -> CTFontRef;
    fn CTLineCreateWithAttributedString(attr_string: CFAttributedStringRef) -> CTLineRef;
    fn CTLineGetTypographicBounds(
        line: CTLineRef,
        ascent: *mut f64,
        descent: *mut f64,
        leading: *mut f64,
    ) -> f64;
    fn CTLineDraw(line: CTLineRef, context: CGContextRef);
}

static COMMAND_QUEUE: OnceLock<Mutex<VecDeque<TrayCommand>>> = OnceLock::new();

fn command_queue() -> &'static Mutex<VecDeque<TrayCommand>> {
    COMMAND_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn drain_commands() -> Vec<TrayCommand> {
    let Ok(mut guard) = command_queue().lock() else {
        return Vec::new();
    };
    guard.drain(..).collect()
}

fn push_command(cmd: TrayCommand) {
    if let Ok(mut guard) = command_queue().lock() {
        guard.push_back(cmd);
    }
}

unsafe fn sel(name: &[u8]) -> Sel {
    unsafe { sel_registerName(name.as_ptr().cast()) }
}

unsafe fn cls(name: &[u8]) -> Class {
    unsafe { objc_getClass(name.as_ptr().cast()) }
}

unsafe fn msg_id(obj: Id, s: Sel) -> Id {
    let f: unsafe extern "C" fn(Id, Sel) -> Id = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s) }
}

unsafe fn msg_void(obj: Id, s: Sel) {
    let f: unsafe extern "C" fn(Id, Sel) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s) }
}

unsafe fn msg_void_id(obj: Id, s: Sel, a: Id) {
    let f: unsafe extern "C" fn(Id, Sel, Id) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_void_bool(obj: Id, s: Sel, a: bool) {
    let f: unsafe extern "C" fn(Id, Sel, bool) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_void_isize(obj: Id, s: Sel, a: isize) {
    let f: unsafe extern "C" fn(Id, Sel, isize) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_void_usize(obj: Id, s: Sel, a: usize) {
    let f: unsafe extern "C" fn(Id, Sel, usize) = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_isize(obj: Id, s: Sel) -> isize {
    let f: unsafe extern "C" fn(Id, Sel) -> isize = unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s) }
}

unsafe fn msg_bool_isize(obj: Id, s: Sel, a: isize) -> bool {
    let f: unsafe extern "C" fn(Id, Sel, isize) -> bool =
        unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_id_f64(obj: Id, s: Sel, a: f64) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, f64) -> Id =
        unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_cstr(obj: Id, s: Sel) -> *const c_char {
    let f: unsafe extern "C" fn(Id, Sel) -> *const c_char =
        unsafe { transmute(objc_msgSend as *const ()) };
    unsafe { f(obj, s) }
}

/// Allocates an owned `NSString` from a Rust `&str`. Caller must send `release`.
unsafe fn new_nsstring(text: &str) -> Id {
    unsafe {
        let alloc = msg_id(cls(b"NSString\0"), sel(b"alloc\0"));
        let init: unsafe extern "C" fn(Id, Sel, *const u8, usize, usize) -> Id =
            transmute(objc_msgSend as *const ());
        init(
            alloc,
            sel(b"initWithBytes:length:encoding:\0"),
            text.as_ptr(),
            text.len(),
            K_NS_UTF8_STRING_ENCODING,
        )
    }
}

unsafe fn cf_string(text: &str) -> CFStringRef {
    unsafe {
        CFStringCreateWithBytes(
            kCFAllocatorDefault,
            text.as_ptr(),
            text.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    }
}

/// Switches the macOS Dock icon visibility (`Regular` vs `Accessory` activation policy).
pub fn set_dock_icon_visible(visible: bool) {
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let ns_app = msg_id(cls(b"NSApplication\0"), sel(b"sharedApplication\0"));
        if !ns_app.is_null() {
            let policy = if visible {
                NS_APPLICATION_ACTIVATION_POLICY_REGULAR
            } else {
                NS_APPLICATION_ACTIVATION_POLICY_ACCESSORY
            };
            let _ = msg_bool_isize(ns_app, sel(b"setActivationPolicy:\0"), policy);
        }
        objc_autoreleasePoolPop(pool);
    }
}

extern "C" fn on_menu_action(_this: Id, _cmd: Sel, sender: Id) {
    if sender.is_null() {
        return;
    }
    let tag = unsafe { msg_isize(sender, sel(b"tag\0")) };
    let cmd = match tag {
        TAG_OPEN_MAIN => TrayCommand::OpenWindow(None),
        TAG_TAB_OVERVIEW => TrayCommand::OpenWindow(Some(MonitorTab::Overview)),
        TAG_TAB_CPU => TrayCommand::OpenWindow(Some(MonitorTab::Cpu)),
        TAG_TAB_MEMORY => TrayCommand::OpenWindow(Some(MonitorTab::Memory)),
        TAG_TAB_GPU_POWER => TrayCommand::OpenWindow(Some(MonitorTab::GpuPower)),
        TAG_TAB_PROCESSES => TrayCommand::OpenWindow(Some(MonitorTab::Processes)),
        TAG_TAB_STORAGE_NET => TrayCommand::OpenWindow(Some(MonitorTab::StorageNet)),
        TAG_TOGGLE_PAUSE => TrayCommand::TogglePause,
        TAG_QUIT => TrayCommand::Quit,
        _ => return,
    };
    push_command(cmd);
}

fn target_class() -> Class {
    static CLASS_ADDR: OnceLock<usize> = OnceLock::new();
    let addr = *CLASS_ADDR.get_or_init(|| unsafe {
        let existing = cls(b"RtopStatusBarTarget\0");
        if !existing.is_null() {
            return existing as usize;
        }
        let super_cls = cls(b"NSObject\0");
        let new_cls = objc_allocateClassPair(super_cls, c"RtopStatusBarTarget".as_ptr(), 0);
        if new_cls.is_null() {
            return 0;
        }
        let _ = class_addMethod(
            new_cls,
            sel(b"onMenuAction:\0"),
            on_menu_action as *const c_void,
            c"v@:@".as_ptr(),
        );
        objc_registerClassPair(new_cls);
        new_cls as usize
    });
    addr as Class
}

/// Manages a native macOS `NSStatusItem`, its `NSMenu`, and cached CoreText fonts.
pub struct MacStatusBar {
    status_item: Id,
    menu: Id,
    target: Id,
    cpu_summary_item: Id,
    mem_summary_item: Id,
    hw_summary_item: Id,
    open_item: Id,
    tab_items: [Id; 6],
    pause_item: Id,
    quit_item: Id,
    label_font: CTFontRef,
    value_font: CTFontRef,
    last_locale: Option<Locale>,
}

impl MacStatusBar {
    pub fn new(locale: Locale) -> Option<Self> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let status_bar = msg_id(cls(b"NSStatusBar\0"), sel(b"systemStatusBar\0"));
            if status_bar.is_null() {
                objc_autoreleasePoolPop(pool);
                return None;
            }

            // `NSVariableStatusItemLength = -1.0`.
            let status_item = msg_id_f64(status_bar, sel(b"statusItemWithLength:\0"), -1.0);
            if status_item.is_null() {
                objc_autoreleasePoolPop(pool);
                return None;
            }
            let _ = msg_id(status_item, sel(b"retain\0"));

            let button = msg_id(status_item, sel(b"button\0"));
            if !button.is_null() {
                msg_void_usize(button, sel(b"setImagePosition:\0"), NS_IMAGE_ONLY);
            }

            let t_cls = target_class();
            if t_cls.is_null() {
                msg_void(status_item, sel(b"release\0"));
                objc_autoreleasePoolPop(pool);
                return None;
            }
            let target = msg_id(msg_id(t_cls, sel(b"alloc\0")), sel(b"init\0"));

            let title_ns = new_nsstring("rtop");
            let menu_alloc = msg_id(cls(b"NSMenu\0"), sel(b"alloc\0"));
            let init_menu: unsafe extern "C" fn(Id, Sel, Id) -> Id =
                transmute(objc_msgSend as *const ());
            let menu = init_menu(menu_alloc, sel(b"initWithTitle:\0"), title_ns);
            msg_void(title_ns, sel(b"release\0"));
            msg_void_bool(menu, sel(b"setAutoenablesItems:\0"), false);

            let cpu_summary_item = add_info_item(menu, "CPU: --");
            let mem_summary_item = add_info_item(menu, "MEM: --");
            let hw_summary_item = add_info_item(menu, "GPU / Power: --");
            add_separator(menu);

            let open_item = add_action_item(menu, target, "Open Main Window", TAG_OPEN_MAIN);
            add_separator(menu);

            let tab_items = [
                add_action_item(menu, target, "Overview", TAG_TAB_OVERVIEW),
                add_action_item(menu, target, "CPU", TAG_TAB_CPU),
                add_action_item(menu, target, "Memory", TAG_TAB_MEMORY),
                add_action_item(menu, target, "GPU & Power", TAG_TAB_GPU_POWER),
                add_action_item(menu, target, "Storage & Net", TAG_TAB_STORAGE_NET),
                add_action_item(menu, target, "Processes", TAG_TAB_PROCESSES),
            ];
            add_separator(menu);

            let pause_item = add_action_item(menu, target, "Pause", TAG_TOGGLE_PAUSE);
            let quit_item = add_action_item(menu, target, "Quit rtop", TAG_QUIT);

            msg_void_id(status_item, sel(b"setMenu:\0"), menu);

            let label_font = create_label_font(7.0);
            let value_font = create_value_font(9.5);

            objc_autoreleasePoolPop(pool);

            let mut bar = Self {
                status_item,
                menu,
                target,
                cpu_summary_item,
                mem_summary_item,
                hw_summary_item,
                open_item,
                tab_items,
                pause_item,
                quit_item,
                label_font,
                value_font,
                last_locale: None,
            };
            bar.apply_locale(locale, false);
            bar.render_icon(&[0.0; 5], 0.0, 0.0, false);
            Some(bar)
        }
    }

    pub fn update(&mut self, snapshot: &SystemSnapshot, paused: bool, locale: Locale) {
        let s = locale.strings();
        if self.last_locale != Some(locale) {
            self.apply_locale(locale, paused);
        } else {
            unsafe {
                let pool = objc_autoreleasePoolPush();
                set_item_title(
                    self.pause_item,
                    if paused {
                        s.action_resume
                    } else {
                        s.action_pause
                    },
                );
                objc_autoreleasePoolPop(pool);
            }
        }

        let cpu_pct = snapshot.cpu.total_usage_pct;
        let mem_pct = snapshot.memory.used_pct();
        let cpu_bars = recent_cpu_bars(snapshot, 5);
        self.render_icon(&cpu_bars, cpu_pct, mem_pct, paused);

        let cpu_line = match snapshot.hardware.cpu_temp_c {
            Some(t) => format!(
                "{}: {}  ·  {}",
                s.cpu_usage,
                format_pct(cpu_pct),
                format_temp(t)
            ),
            None => format!("{}: {}", s.cpu_usage, format_pct(cpu_pct)),
        };
        let mem_line = format!(
            "{}: {}  ({} / {} · {})",
            s.memory_usage,
            format_pct(mem_pct),
            format_bytes(snapshot.memory.used_bytes),
            format_bytes(snapshot.memory.total_bytes),
            snapshot.memory.pressure_level.label(s),
        );
        let hw_line = {
            let mut parts = Vec::new();
            if let Some(gpu_u) = snapshot.hardware.gpu.utilization_pct {
                parts.push(format!("GPU {}", format_pct(gpu_u)));
            }
            if let Some(w) = snapshot
                .hardware
                .power
                .system_watts
                .or(snapshot.hardware.power.soc_watts)
            {
                parts.push(format_watts(w));
            }
            if let Some(fan) = snapshot.hardware.fans.first() {
                parts.push(format!("{} RPM", fan.actual_rpm));
            }
            if parts.is_empty() {
                format!("{}: {}", s.host, snapshot.hostname)
            } else {
                parts.join("  ·  ")
            }
        };

        unsafe {
            let pool = objc_autoreleasePoolPush();
            set_item_title(self.cpu_summary_item, &cpu_line);
            set_item_title(self.mem_summary_item, &mem_line);
            set_item_title(self.hw_summary_item, &hw_line);
            objc_autoreleasePoolPop(pool);
        }
    }

    fn apply_locale(&mut self, locale: Locale, paused: bool) {
        let s = locale.strings();
        unsafe {
            let pool = objc_autoreleasePoolPush();
            set_item_title(self.open_item, s.menu_show_window);
            let tab_labels = [
                s.tab_overview,
                s.tab_cpu,
                s.tab_memory,
                s.tab_gpu_power,
                s.tab_storage_net,
                s.tab_processes,
            ];
            for (item, label) in self.tab_items.iter().zip(tab_labels) {
                set_item_title(*item, label);
            }
            set_item_title(
                self.pause_item,
                if paused {
                    s.action_resume
                } else {
                    s.action_pause
                },
            );
            set_item_title(self.quit_item, s.menu_quit);
            objc_autoreleasePoolPop(pool);
        }
        self.last_locale = Some(locale);
    }

    fn render_icon(&self, cpu_bars: &[f32], cpu_pct: f32, mem_pct: f32, paused: bool) {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let button = msg_id(self.status_item, sel(b"button\0"));
            if button.is_null() {
                objc_autoreleasePoolPop(pool);
                return;
            }

            let is_dark = is_button_dark(button);
            if let Some(rendered) = render_status_cg_image(
                cpu_bars,
                cpu_pct,
                mem_pct,
                paused,
                is_dark,
                self.label_font,
                self.value_font,
            ) {
                let img_alloc = msg_id(cls(b"NSImage\0"), sel(b"alloc\0"));
                let init_cg: unsafe extern "C" fn(Id, Sel, CGImageRef, CGSize) -> Id =
                    transmute(objc_msgSend as *const ());
                let ns_img = init_cg(
                    img_alloc,
                    sel(b"initWithCGImage:size:\0"),
                    rendered.cg_image,
                    CGSize {
                        width: rendered.width_pt,
                        height: MENU_HEIGHT_PT,
                    },
                );
                if !ns_img.is_null() {
                    msg_void_id(button, sel(b"setImage:\0"), ns_img);
                    msg_void(ns_img, sel(b"release\0"));
                }
                CGImageRelease(rendered.cg_image);
            }
            objc_autoreleasePoolPop(pool);
        }
    }
}

impl Drop for MacStatusBar {
    fn drop(&mut self) {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let status_bar = msg_id(cls(b"NSStatusBar\0"), sel(b"systemStatusBar\0"));
            if !status_bar.is_null() && !self.status_item.is_null() {
                msg_void_id(status_bar, sel(b"removeStatusItem:\0"), self.status_item);
            }
            if !self.status_item.is_null() {
                msg_void(self.status_item, sel(b"release\0"));
            }
            if !self.menu.is_null() {
                msg_void(self.menu, sel(b"release\0"));
            }
            if !self.target.is_null() {
                msg_void(self.target, sel(b"release\0"));
            }
            if !self.label_font.is_null() {
                CFRelease(self.label_font);
            }
            if !self.value_font.is_null() {
                CFRelease(self.value_font);
            }
            objc_autoreleasePoolPop(pool);
        }
    }
}

unsafe fn add_info_item(menu: Id, title: &str) -> Id {
    unsafe {
        let item = create_menu_item(title, null_mut(), null_mut(), 0);
        msg_void_bool(item, sel(b"setEnabled:\0"), false);
        msg_void_id(menu, sel(b"addItem:\0"), item);
        msg_void(item, sel(b"release\0"));
        item
    }
}

unsafe fn add_action_item(menu: Id, target: Id, title: &str, tag: isize) -> Id {
    unsafe {
        let item = create_menu_item(title, sel(b"onMenuAction:\0"), target, tag);
        msg_void_id(menu, sel(b"addItem:\0"), item);
        msg_void(item, sel(b"release\0"));
        item
    }
}

unsafe fn add_separator(menu: Id) {
    unsafe {
        let sep = msg_id(cls(b"NSMenuItem\0"), sel(b"separatorItem\0"));
        msg_void_id(menu, sel(b"addItem:\0"), sep);
    }
}

unsafe fn create_menu_item(title: &str, action: Sel, target: Id, tag: isize) -> Id {
    unsafe {
        let title_ns = new_nsstring(title);
        let empty_ns = new_nsstring("");
        let alloc = msg_id(cls(b"NSMenuItem\0"), sel(b"alloc\0"));
        let init: unsafe extern "C" fn(Id, Sel, Id, Sel, Id) -> Id =
            transmute(objc_msgSend as *const ());
        let item = init(
            alloc,
            sel(b"initWithTitle:action:keyEquivalent:\0"),
            title_ns,
            action,
            empty_ns,
        );
        msg_void(title_ns, sel(b"release\0"));
        msg_void(empty_ns, sel(b"release\0"));
        if !target.is_null() {
            msg_void_id(item, sel(b"setTarget:\0"), target);
        }
        if tag != 0 {
            msg_void_isize(item, sel(b"setTag:\0"), tag);
        }
        item
    }
}

unsafe fn set_item_title(item: Id, title: &str) {
    if item.is_null() {
        return;
    }
    unsafe {
        let ns = new_nsstring(title);
        msg_void_id(item, sel(b"setTitle:\0"), ns);
        msg_void(ns, sel(b"release\0"));
    }
}

unsafe fn is_button_dark(button: Id) -> bool {
    unsafe {
        let appearance = msg_id(button, sel(b"effectiveAppearance\0"));
        if appearance.is_null() {
            return true;
        }
        let name_ns = msg_id(appearance, sel(b"name\0"));
        if name_ns.is_null() {
            return true;
        }
        let cstr = msg_cstr(name_ns, sel(b"UTF8String\0"));
        if cstr.is_null() {
            return true;
        }
        CStr::from_ptr(cstr).to_string_lossy().contains("Dark")
    }
}

unsafe fn create_label_font(size: f64) -> CTFontRef {
    unsafe {
        let base = CTFontCreateUIFontForLanguage(K_CT_FONT_UI_FONT_SYSTEM, size, null());
        let bold = CTFontCreateCopyWithSymbolicTraits(
            base,
            size,
            null(),
            K_CT_FONT_TRAIT_BOLD,
            K_CT_FONT_TRAIT_BOLD,
        );
        if !bold.is_null() {
            CFRelease(base);
            bold
        } else {
            base
        }
    }
}

unsafe fn create_value_font(size: f64) -> CTFontRef {
    unsafe {
        let name = cf_string("Menlo-Bold");
        let font = CTFontCreateWithName(name, size, null());
        CFRelease(name);
        if !font.is_null() {
            font
        } else {
            create_label_font(size)
        }
    }
}

/// Extracts the last `n` CPU percentage samples (left-padded with zeros) for the mini bar chart.
fn recent_cpu_bars(snapshot: &SystemSnapshot, n: usize) -> Vec<f32> {
    let mut out = vec![0.0; n];
    if snapshot.history.is_empty() {
        if let Some(last) = out.last_mut() {
            *last = snapshot.cpu.total_usage_pct;
        }
        return out;
    }
    let take = snapshot.history.len().min(n);
    let start_src = snapshot.history.len() - take;
    let start_dst = n - take;
    for i in 0..take {
        out[start_dst + i] = snapshot.history[start_src + i].cpu_pct;
    }
    out
}

fn bar_rgb(pct: f32, default_rgb: (f64, f64, f64), paused: bool) -> (f64, f64, f64) {
    if paused {
        return (0.58, 0.60, 0.64);
    }
    if pct >= 85.0 {
        (1.00, 0.27, 0.23) // Apple system red
    } else if pct >= 60.0 {
        (1.00, 0.62, 0.04) // Apple system amber
    } else {
        default_rgb
    }
}

struct RenderedStatusImage {
    cg_image: CGImageRef,
    width_pt: f64,
}

#[derive(Debug, Clone, Copy)]
struct StatusLayout {
    width_pt: f64,
    cpu_box_x: f64,
    cpu_text_x: f64,
    divider_x: f64,
    mem_box_x: f64,
    mem_text_x: f64,
}

/// Computes horizontal coordinates sized to measured CoreText metrics so left/right
/// margins stay symmetric and the width remains stable across all 0–99% values.
unsafe fn compute_status_layout(
    cpu_str: &str,
    mem_str: &str,
    label_font: CTFontRef,
    value_font: CTFontRef,
) -> StatusLayout {
    unsafe {
        let two_digit_w = measure_text_width("99%", value_font);
        let cpu_slot_w = measure_text_width("CPU", label_font)
            .max(two_digit_w)
            .max(measure_text_width(cpu_str, value_font));
        let mem_slot_w = measure_text_width("MEM", label_font)
            .max(two_digit_w)
            .max(measure_text_width(mem_str, value_font));

        // Measure all positions relative to the visual left edge of `cpu_box` (stroke included).
        let cpu_box_rel_x = HALF_STROKE_PT;
        let cpu_text_rel_x = cpu_box_rel_x + CPU_BOX_W + ICON_TEXT_GAP_PT;
        let divider_rel_x = cpu_text_rel_x + cpu_slot_w + DIVIDER_GAP_PT;
        let mem_box_rel_x = divider_rel_x + DIVIDER_W + DIVIDER_GAP_PT + HALF_STROKE_PT;
        let mem_text_rel_x = mem_box_rel_x + MEM_BOX_W + ICON_TEXT_GAP_PT;
        let content_w = mem_text_rel_x + mem_slot_w;

        let width_pt = (content_w + 2.0 * EDGE_PAD_PT).ceil();
        let origin_x = (width_pt - content_w) * 0.5;

        StatusLayout {
            width_pt,
            cpu_box_x: origin_x + cpu_box_rel_x,
            cpu_text_x: origin_x + cpu_text_rel_x,
            divider_x: origin_x + divider_rel_x,
            mem_box_x: origin_x + mem_box_rel_x,
            mem_text_x: origin_x + mem_text_rel_x,
        }
    }
}

/// Renders a crisp `@2x` Retina image containing:
/// - CPU: 5-bar mini histogram (proportional to recent CPU %) + stacked `CPU` / `XX%`
/// - MEM: vertical proportion gauge bar (filled by Memory %) + stacked `MEM` / `XX%`
#[allow(clippy::too_many_arguments)]
unsafe fn render_status_cg_image(
    cpu_bars: &[f32],
    cpu_pct: f32,
    mem_pct: f32,
    paused: bool,
    is_dark: bool,
    label_font: CTFontRef,
    value_font: CTFontRef,
) -> Option<RenderedStatusImage> {
    unsafe {
        let cpu_str = format!("{:.0}%", cpu_pct.clamp(0.0, 100.0));
        let mem_str = format!("{:.0}%", mem_pct.clamp(0.0, 100.0));
        let layout = compute_status_layout(&cpu_str, &mem_str, label_font, value_font);

        let width_px = (layout.width_pt * RETINA_SCALE) as usize;
        let height_px = (MENU_HEIGHT_PT * RETINA_SCALE) as usize;
        let space = CGColorSpaceCreateDeviceRGB();
        let ctx = CGBitmapContextCreate(
            null_mut(),
            width_px,
            height_px,
            8,
            width_px * 4,
            space,
            K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST,
        );
        if ctx.is_null() {
            CGColorSpaceRelease(space);
            return None;
        }

        draw_status_contents(
            ctx, &layout, cpu_bars, &cpu_str, mem_pct, &mem_str, paused, is_dark, label_font,
            value_font,
        );

        let cg_image = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        CGColorSpaceRelease(space);
        if cg_image.is_null() {
            None
        } else {
            Some(RenderedStatusImage {
                cg_image,
                width_pt: layout.width_pt,
            })
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_status_contents(
    ctx: CGContextRef,
    layout: &StatusLayout,
    cpu_bars: &[f32],
    cpu_str: &str,
    mem_pct: f32,
    mem_str: &str,
    paused: bool,
    is_dark: bool,
    label_font: CTFontRef,
    value_font: CTFontRef,
) {
    unsafe {
        CGContextScaleCTM(ctx, RETINA_SCALE, RETINA_SCALE);
        CGContextSetShouldAntialias(ctx, true);
        CGContextSetAllowsFontSmoothing(ctx, true);
        CGContextSetShouldSmoothFonts(ctx, true);

        let (fg_rgb, muted_rgb, track_rgba, border_rgba) = if is_dark {
            (
                (0.96, 0.96, 0.98, 1.0),
                (0.82, 0.84, 0.88, 0.72),
                (1.0, 1.0, 1.0, 0.14),
                (1.0, 1.0, 1.0, 0.24),
            )
        } else {
            (
                (0.08, 0.08, 0.10, 1.0),
                (0.18, 0.20, 0.24, 0.70),
                (0.0, 0.0, 0.0, 0.10),
                (0.0, 0.0, 0.0, 0.20),
            )
        };

        // 1. CPU 5-bar mini histogram container
        let cpu_box = CGRect {
            origin: CGPoint {
                x: layout.cpu_box_x,
                y: 3.0,
            },
            size: CGSize {
                width: CPU_BOX_W,
                height: 16.0,
            },
        };
        draw_rounded_box(ctx, cpu_box, 2.5, track_rgba, border_rgba);

        let bar_count = cpu_bars.len().max(1);
        let inner_x = cpu_box.origin.x + 2.0;
        let inner_y = cpu_box.origin.y + 1.5;
        let inner_h = cpu_box.size.height - 3.0;
        let bar_w = 2.2;
        let gap = 1.0;
        let cpu_default = if is_dark {
            (0.04, 0.52, 1.00) // Apple dark blue
        } else {
            (0.00, 0.45, 0.95) // Apple light blue
        };
        for (i, &pct) in cpu_bars.iter().enumerate() {
            let clamped = pct.clamp(0.0, 100.0) as f64;
            let h = (inner_h * (clamped / 100.0)).max(1.2);
            let (r, g, b) = bar_rgb(pct, cpu_default, paused);
            let alpha = 0.45 + 0.55 * ((i + 1) as f64 / bar_count as f64);
            CGContextSetRGBFillColor(ctx, r, g, b, alpha);
            let rect = CGRect {
                origin: CGPoint {
                    x: inner_x + (i as f64) * (bar_w + gap),
                    y: inner_y,
                },
                size: CGSize {
                    width: bar_w,
                    height: h,
                },
            };
            let path = CGPathCreateWithRoundedRect(rect, 0.8, 0.8, null());
            CGContextAddPath(ctx, path);
            CGContextFillPath(ctx);
            CGPathRelease(path);
        }

        // CPU stacked text
        draw_text(ctx, "CPU", layout.cpu_text_x, 12.8, label_font, muted_rgb);
        draw_text(ctx, cpu_str, layout.cpu_text_x, 3.2, value_font, fg_rgb);

        // Subtle vertical divider
        CGContextSetRGBFillColor(ctx, border_rgba.0, border_rgba.1, border_rgba.2, 0.65);
        CGContextFillRect(
            ctx,
            CGRect {
                origin: CGPoint {
                    x: layout.divider_x,
                    y: 4.5,
                },
                size: CGSize {
                    width: DIVIDER_W,
                    height: 13.0,
                },
            },
        );

        // 2. Memory vertical proportion bar meter
        let mem_box = CGRect {
            origin: CGPoint {
                x: layout.mem_box_x,
                y: 3.0,
            },
            size: CGSize {
                width: MEM_BOX_W,
                height: 16.0,
            },
        };
        draw_rounded_box(ctx, mem_box, 2.5, track_rgba, border_rgba);

        let mem_clamped = mem_pct.clamp(0.0, 100.0) as f64;
        let mem_h = ((mem_box.size.height - 3.0) * (mem_clamped / 100.0)).max(1.4);
        let mem_default = if is_dark {
            (0.75, 0.35, 0.95) // Apple dark purple
        } else {
            (0.62, 0.25, 0.84) // Apple light purple
        };
        let (mr, mg, mb) = bar_rgb(mem_pct, mem_default, paused);
        CGContextSetRGBFillColor(ctx, mr, mg, mb, 1.0);
        let mem_fill = CGRect {
            origin: CGPoint {
                x: mem_box.origin.x + 1.5,
                y: mem_box.origin.y + 1.5,
            },
            size: CGSize {
                width: mem_box.size.width - 3.0,
                height: mem_h,
            },
        };
        let fill_path = CGPathCreateWithRoundedRect(mem_fill, 1.4, 1.4, null());
        CGContextAddPath(ctx, fill_path);
        CGContextFillPath(ctx);
        CGPathRelease(fill_path);

        // MEM stacked text
        draw_text(ctx, "MEM", layout.mem_text_x, 12.8, label_font, muted_rgb);
        draw_text(ctx, mem_str, layout.mem_text_x, 3.2, value_font, fg_rgb);
    }
}

unsafe fn draw_rounded_box(
    ctx: CGContextRef,
    rect: CGRect,
    radius: f64,
    fill_rgba: (f64, f64, f64, f64),
    stroke_rgba: (f64, f64, f64, f64),
) {
    unsafe {
        let path = CGPathCreateWithRoundedRect(rect, radius, radius, null());
        CGContextSetRGBFillColor(ctx, fill_rgba.0, fill_rgba.1, fill_rgba.2, fill_rgba.3);
        CGContextAddPath(ctx, path);
        CGContextFillPath(ctx);

        CGContextSetRGBStrokeColor(
            ctx,
            stroke_rgba.0,
            stroke_rgba.1,
            stroke_rgba.2,
            stroke_rgba.3,
        );
        CGContextSetLineWidth(ctx, BOX_STROKE_PT);
        CGContextAddPath(ctx, path);
        CGContextStrokePath(ctx);
        CGPathRelease(path);
    }
}

unsafe fn create_ct_line(text: &str, font: CTFontRef, color: Option<CGColorRef>) -> CTLineRef {
    unsafe {
        let cf_text = cf_string(text);
        if cf_text.is_null() {
            return null();
        }
        let attrs = if let Some(color) = color {
            let keys = [
                kCTFontAttributeName.cast(),
                kCTForegroundColorAttributeName.cast(),
            ];
            let vals = [font.cast(), color.cast()];
            CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                vals.as_ptr(),
                2,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            )
        } else {
            let keys = [kCTFontAttributeName.cast()];
            let vals = [font.cast()];
            CFDictionaryCreate(
                kCFAllocatorDefault,
                keys.as_ptr(),
                vals.as_ptr(),
                1,
                &kCFTypeDictionaryKeyCallBacks as *const c_void,
                &kCFTypeDictionaryValueCallBacks as *const c_void,
            )
        };
        let attr_str = CFAttributedStringCreate(kCFAllocatorDefault, cf_text, attrs);
        let line = CTLineCreateWithAttributedString(attr_str);
        CFRelease(attr_str);
        CFRelease(attrs);
        CFRelease(cf_text);
        line
    }
}

unsafe fn measure_text_width(text: &str, font: CTFontRef) -> f64 {
    unsafe {
        let line = create_ct_line(text, font, None);
        if line.is_null() {
            return 0.0;
        }
        let width = CTLineGetTypographicBounds(line, null_mut(), null_mut(), null_mut());
        CFRelease(line);
        width
    }
}

unsafe fn draw_text(
    ctx: CGContextRef,
    text: &str,
    x: f64,
    y: f64,
    font: CTFontRef,
    rgba: (f64, f64, f64, f64),
) {
    unsafe {
        let color = CGColorCreateGenericRGB(rgba.0, rgba.1, rgba.2, rgba.3);
        let line = create_ct_line(text, font, Some(color));
        if !line.is_null() {
            CGContextSetTextMatrix(ctx, IDENTITY_TRANSFORM);
            CGContextSetTextPosition(ctx, x, y);
            CTLineDraw(line, ctx);
            CFRelease(line);
        }
        CGColorRelease(color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HistoryPoint;

    #[test]
    fn recent_cpu_bars_pads_and_extracts_tail() {
        let snap = SystemSnapshot {
            history: vec![
                HistoryPoint {
                    tick: 1,
                    cpu_pct: 10.0,
                    mem_pct: 50.0,
                    gpu_pct: 0.0,
                    cpu_watts: 0.0,
                    gpu_watts: 0.0,
                    total_watts: 0.0,
                    net_rx_kib: 0.0,
                    net_tx_kib: 0.0,
                    disk_read_kib: 0.0,
                    disk_write_kib: 0.0,
                },
                HistoryPoint {
                    tick: 2,
                    cpu_pct: 42.0,
                    mem_pct: 55.0,
                    gpu_pct: 0.0,
                    cpu_watts: 0.0,
                    gpu_watts: 0.0,
                    total_watts: 0.0,
                    net_rx_kib: 0.0,
                    net_tx_kib: 0.0,
                    disk_read_kib: 0.0,
                    disk_write_kib: 0.0,
                },
            ],
            ..Default::default()
        };
        assert_eq!(recent_cpu_bars(&snap, 5), vec![0.0, 0.0, 0.0, 10.0, 42.0]);
    }

    #[test]
    fn cg_status_image_renders_valid_retina_bitmap() {
        unsafe {
            let label = create_label_font(7.0);
            let value = create_value_font(9.5);
            let rendered = render_status_cg_image(
                &[12.0, 28.0, 55.0, 74.0, 91.0],
                91.0,
                64.0,
                false,
                true,
                label,
                value,
            )
            .expect("status image should render");
            assert!(!rendered.cg_image.is_null());
            assert!(rendered.width_pt > 60.0 && rendered.width_pt < 95.0);
            CGImageRelease(rendered.cg_image);
            CFRelease(label);
            CFRelease(value);
        }
    }

    #[test]
    fn status_image_has_symmetric_horizontal_margins_and_stable_width() {
        unsafe {
            let label = create_label_font(7.0);
            let value = create_value_font(9.5);

            let measure_margins = |cpu_pct: f32, mem_pct: f32| -> (f64, usize, usize) {
                let cpu_str = format!("{:.0}%", cpu_pct);
                let mem_str = format!("{:.0}%", mem_pct);
                let layout = compute_status_layout(&cpu_str, &mem_str, label, value);
                let width_px = (layout.width_pt * RETINA_SCALE) as usize;
                let height_px = (MENU_HEIGHT_PT * RETINA_SCALE) as usize;
                let mut buf = vec![0u8; width_px * height_px * 4];
                let space = CGColorSpaceCreateDeviceRGB();
                let ctx = CGBitmapContextCreate(
                    buf.as_mut_ptr().cast(),
                    width_px,
                    height_px,
                    8,
                    width_px * 4,
                    space,
                    K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST,
                );
                assert!(!ctx.is_null());
                draw_status_contents(
                    ctx,
                    &layout,
                    &[12.0, 28.0, 55.0, 74.0, cpu_pct],
                    &cpu_str,
                    mem_pct,
                    &mem_str,
                    false,
                    true,
                    label,
                    value,
                );
                CGContextRelease(ctx);
                CGColorSpaceRelease(space);

                let mut min_x = width_px;
                let mut max_x = 0usize;
                for y in 0..height_px {
                    for x in 0..width_px {
                        let alpha = buf[(y * width_px + x) * 4 + 3];
                        if alpha > 8 {
                            min_x = min_x.min(x);
                            max_x = max_x.max(x);
                        }
                    }
                }
                let left_margin = min_x;
                let right_margin = width_px - 1 - max_x;
                (layout.width_pt, left_margin, right_margin)
            };

            let (w_typical, left_t, right_t) = measure_margins(12.0, 67.0);
            let (w_single, left_s, right_s) = measure_margins(5.0, 8.0);
            let (w_high, left_h, right_h) = measure_margins(99.0, 99.0);
            let (w_full, left_f, right_f) = measure_margins(100.0, 100.0);

            // Width must not jitter between 1-digit and 2-digit values.
            assert_eq!(w_typical, w_single);
            assert_eq!(w_typical, w_high);
            assert!(w_full > w_typical);

            // Visual left and right margins must be balanced within 1pt (2px @2x).
            for (left, right) in [
                (left_t, right_t),
                (left_s, right_s),
                (left_h, right_h),
                (left_f, right_f),
            ] {
                assert!(left >= 2, "left ink clipped: {left}px");
                assert!(right >= 2, "right ink clipped: {right}px");
                assert!(
                    left.abs_diff(right) <= 2,
                    "asymmetric margins: left={left}px, right={right}px"
                );
            }

            CFRelease(label);
            CFRelease(value);
        }
    }
}
