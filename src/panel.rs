use crate::config::{set_startup_enabled, IslandConfig, MonitorTarget, ACCENT_PRESETS};
use crate::icons;
use crate::ui_draw::{
    copy_rgba_to_bgra, draw_text, fill_rounded, measure_text_width, mix_white, rounded_rect,
    set_ui_scale, stroke_rounded, ui_transform, RectF,
};
use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Pixmap, PixmapPaint,
    Point as SkiaPoint, RadialGradient, Shader, SpreadMode, Stroke, Transform,
};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_ESCAPE, VK_LBUTTON,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, LoadCursorW, LoadIconW,
    MsgWaitForMultipleObjectsEx, PeekMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, UpdateLayeredWindow, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL,
    IDC_ARROW, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SPI_GETWORKAREA, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WM_CLOSE, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_QUIT, WM_SETCURSOR, WM_SETICON, WNDCLASSEXW,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
};

const WIN_W: i32 = 800;
const WIN_H: i32 = 580;
const CARD_X: f32 = 10.0;
const CARD_Y: f32 = 10.0;
const CARD_W: f32 = 780.0;
const CARD_H: f32 = 560.0;

const GRADIENT_URL: &str = "https://gradientlabs-page.vercel.app/";
const INSTAGRAM_URL: &str = "https://www.instagram.com/gradient.ue?fqnt=OGJsejN1anZlajBk";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    Welcome = 1,
    Settings = 2,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General = 0,
    Position = 1,
    Appearance = 2,
    Behavior = 3,
    Modules = 4,
    System = 5,
    About = 6,
}

impl SettingsTab {
    const ALL: [SettingsTab; 7] = [
        SettingsTab::General,
        SettingsTab::Position,
        SettingsTab::Appearance,
        SettingsTab::Behavior,
        SettingsTab::Modules,
        SettingsTab::System,
        SettingsTab::About,
    ];

    fn title(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Position => "Position & Size",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Behavior => "Behavior",
            SettingsTab::Modules => "Modules",
            SettingsTab::System => "System & Reset",
            SettingsTab::About => "About",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            SettingsTab::General => "Startup, visibility, and core application behavior",
            SettingsTab::Position => "Monitor placement, screen offsets, and pill dimensions",
            SettingsTab::Appearance => "ColorOS 17 Luminous glass, comet beam, and album colors",
            SettingsTab::Behavior => "Auto-collapse timeouts, physics speed, and input response",
            SettingsTab::Modules => "Enable or disable island features and drawers",
            SettingsTab::System => "Configuration file, diagnostics, and factory defaults",
            SettingsTab::About => "Version signature, Gradient Labs links, and terms & conditions",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum SliderKey {
    TopMargin,
    HorizontalOffset,
    IdleWidth,
    MediaWidth,
    CollapsedHeight,
    ExpandedWidth,
    CornerRadius,
    AccentR,
    AccentG,
    AccentB,
    GlassOpacity,
    GlowIntensity,
    CometIntensity,
    MarqueeSpeed,
    AutoCollapse,
    NotifDuration,
    VolumeHudDuration,
    WheelStep,
    SpringSpeed,
}

#[derive(Clone, Copy)]
enum ActionKind {
    ToggleStartWithWindows,
    ToggleWelcomeOnStart,
    ToggleAutoHideFs,
    ToggleHideIdle,
    SetMonitor(MonitorTarget),
    ToggleAdaptiveAccent,
    SelectPreset([u8; 3]),
    ToggleAlbumArt,
    ToggleVisualizer,
    ToggleMarquee,
    ToggleNotifications,
    ToggleSideBubble,
    ToggleWheelVolume,
    ToggleTimelineScrub,
    ToggleSourceBadge,
    ToggleAudioOutputBtn,
    SwitchToSettings,
    SwitchToWelcome,
    TriggerTestNotif,
    OpenConfigFolder,
    OpenUrl(&'static str),
    ResetDefaults,
    QuitApp,
    WelcomeStep(u8),
    FinishWelcome,
}

struct HitItem {
    rect: RectF,
    kind: HitKind,
}

enum HitKind {
    Action(ActionKind),
    Slider {
        key: SliderKey,
        min: f32,
        max: f32,
        step: f32,
        track_x: f32,
        track_w: f32,
    },
}

static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
static PANEL_REQUESTED_MODE: AtomicU8 = AtomicU8::new(0);
static PANEL_SHOULD_CLOSE: AtomicBool = AtomicBool::new(false);

pub fn request_close_panel() {
    PANEL_SHOULD_CLOSE.store(true, Ordering::Relaxed);
}

fn bring_panel_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

pub fn open_panel(
    mode: PanelMode,
    config: Arc<Mutex<IslandConfig>>,
    test_notif_flag: Arc<AtomicBool>,
    quit_app_flag: Arc<AtomicBool>,
) {
    PANEL_REQUESTED_MODE.store(mode as u8, Ordering::Relaxed);
    PANEL_SHOULD_CLOSE.store(false, Ordering::Relaxed);

    if PANEL_OPEN
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        let raw = PANEL_HWND.load(Ordering::Relaxed);
        if raw != 0 {
            bring_panel_to_front(HWND(raw as *mut c_void));
        }
        return;
    }

    thread::spawn(move || {
        let _ = run_panel_window(mode, config, test_notif_flag, quit_app_flag);
        PANEL_HWND.store(0, Ordering::Relaxed);
        PANEL_OPEN.store(false, Ordering::SeqCst);
    });
}

unsafe extern "system" fn panel_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                let _ = SetCursor(Some(cur));
            }
            LRESULT(1)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[inline]
fn smooth_factor(speed: f32, dt: f32) -> f32 {
    1.0 - (-speed * dt).exp()
}

struct StaticBgCache {
    phys_w: i32,
    phys_h: i32,
    scale_bits: u32,
    ac: [u8; 3],
    bg: Pixmap,
    card_mask: Mask,
}

impl StaticBgCache {
    fn build(phys_w: i32, phys_h: i32, scale: f32, ac: [u8; 3]) -> Self {
        set_ui_scale(scale);
        let mut bg = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();
        let mut card_mask = Mask::new(phys_w as u32, phys_h as u32).unwrap();

        fill_rounded(
            &mut bg,
            RectF { x: CARD_X - 2.0, y: CARD_Y + 3.0, w: CARD_W + 4.0, h: CARD_H + 5.0 },
            24.0,
            Color::from_rgba8(3, 5, 10, 96),
        );

        if let Some(card_p) = rounded_rect(CARD_X, CARD_Y, CARD_W, CARD_H, 22.0) {
            let bg_sh = LinearGradient::new(
                SkiaPoint::from_xy(CARD_X, CARD_Y),
                SkiaPoint::from_xy(CARD_X, CARD_Y + CARD_H),
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(22, 26, 38, 246)),
                    GradientStop::new(0.5, Color::from_rgba8(14, 17, 26, 250)),
                    GradientStop::new(1.0, Color::from_rgba8(10, 12, 18, 252)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(14, 17, 25, 248)));
            let paint = Paint { shader: bg_sh, anti_alias: true, ..Default::default() };
            bg.fill_path(&card_p, &paint, FillRule::Winding, ui_transform(), None);

            card_mask.fill_path(&card_p, FillRule::Winding, true, ui_transform());

            if let Some(glow) = RadialGradient::new(
                SkiaPoint::from_xy(CARD_X + CARD_W * 0.75, CARD_Y + 40.0),
                1.0,
                SkiaPoint::from_xy(CARD_X + CARD_W * 0.75, CARD_Y + 40.0),
                340.0,
                vec![
                    GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], 32)),
                    GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let gp = Paint { shader: glow, anti_alias: true, ..Default::default() };
                bg.fill_path(&card_p, &gp, FillRule::Winding, ui_transform(), Some(&card_mask));
            }

            let rim = Paint {
                shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 42)),
                anti_alias: true,
                ..Default::default()
            };
            bg.stroke_path(
                &card_p,
                &rim,
                &Stroke { width: 1.2, ..Default::default() },
                ui_transform(),
                None,
            );
        }

        // Header divider
        fill_rounded(
            &mut bg,
            RectF { x: CARD_X + 16.0, y: CARD_Y + 48.0, w: CARD_W - 32.0, h: 1.0 },
            0.5,
            Color::from_rgba8(255, 255, 255, 20),
        );

        Self {
            phys_w,
            phys_h,
            scale_bits: scale.to_bits(),
            ac,
            bg,
            card_mask,
        }
    }

    fn ensure(&mut self, phys_w: i32, phys_h: i32, scale: f32, ac: [u8; 3]) {
        let sb = scale.to_bits();
        if self.phys_w != phys_w || self.phys_h != phys_h || self.scale_bits != sb || self.ac != ac {
            *self = Self::build(phys_w, phys_h, scale, ac);
        }
    }
}

fn slider_frac(val: f32, min: f32, max: f32) -> f32 {
    if (max - min).abs() < 0.0001 {
        return 0.0;
    }
    ((val - min) / (max - min)).clamp(0.0, 1.0)
}

fn apply_slider(cfg: &mut IslandConfig, key: SliderKey, val: f32) {
    match key {
        SliderKey::TopMargin => cfg.top_margin = val.round() as i32,
        SliderKey::HorizontalOffset => cfg.horizontal_offset = val.round() as i32,
        SliderKey::IdleWidth => cfg.collapsed_idle_width = val,
        SliderKey::MediaWidth => cfg.collapsed_media_width = val,
        SliderKey::CollapsedHeight => cfg.collapsed_height = val,
        SliderKey::ExpandedWidth => cfg.expanded_width = val,
        SliderKey::CornerRadius => cfg.expanded_corner_radius = val,
        SliderKey::AccentR => {
            cfg.accent_color[0] = val.round().clamp(0.0, 255.0) as u8;
            cfg.adaptive_album_accent = false;
        }
        SliderKey::AccentG => {
            cfg.accent_color[1] = val.round().clamp(0.0, 255.0) as u8;
            cfg.adaptive_album_accent = false;
        }
        SliderKey::AccentB => {
            cfg.accent_color[2] = val.round().clamp(0.0, 255.0) as u8;
            cfg.adaptive_album_accent = false;
        }
        SliderKey::GlassOpacity => cfg.glass_opacity = val,
        SliderKey::GlowIntensity => cfg.luminous_glow_intensity = val,
        SliderKey::CometIntensity => cfg.comet_trail_intensity = val,
        SliderKey::MarqueeSpeed => cfg.marquee_speed = val,
        SliderKey::AutoCollapse => cfg.auto_collapse_secs = val,
        SliderKey::NotifDuration => cfg.notif_banner_secs = val,
        SliderKey::VolumeHudDuration => cfg.volume_hud_secs = val,
        SliderKey::WheelStep => cfg.wheel_volume_step = val,
        SliderKey::SpringSpeed => cfg.spring_speed = val,
    }
    cfg.clamp_all();
}

fn apply_action(
    cfg: &mut IslandConfig,
    kind: ActionKind,
    mode: &mut PanelMode,
    welcome_step: &mut u8,
    scroll_y: &mut f32,
    test_notif_flag: &Arc<AtomicBool>,
    quit_app_flag: &Arc<AtomicBool>,
    should_close_win: &mut bool,
) {
    match kind {
        ActionKind::ToggleStartWithWindows => {
            cfg.start_with_windows = !cfg.start_with_windows;
            set_startup_enabled(cfg.start_with_windows);
            cfg.save();
        }
        ActionKind::ToggleWelcomeOnStart => {
            cfg.show_welcome_on_start = !cfg.show_welcome_on_start;
            cfg.save();
        }
        ActionKind::ToggleAutoHideFs => {
            cfg.auto_hide_fullscreen = !cfg.auto_hide_fullscreen;
            cfg.save();
        }
        ActionKind::ToggleHideIdle => {
            cfg.hide_when_idle = !cfg.hide_when_idle;
            cfg.save();
        }
        ActionKind::SetMonitor(m) => {
            cfg.monitor_target = m;
            cfg.save();
        }
        ActionKind::ToggleAdaptiveAccent => {
            cfg.adaptive_album_accent = !cfg.adaptive_album_accent;
            cfg.save();
        }
        ActionKind::SelectPreset(rgb) => {
            cfg.accent_color = rgb;
            cfg.adaptive_album_accent = false;
            cfg.save();
        }
        ActionKind::ToggleAlbumArt => {
            cfg.show_album_art = !cfg.show_album_art;
            cfg.save();
        }
        ActionKind::ToggleVisualizer => {
            cfg.show_visualizer = !cfg.show_visualizer;
            cfg.save();
        }
        ActionKind::ToggleMarquee => {
            cfg.marquee_enabled = !cfg.marquee_enabled;
            cfg.save();
        }
        ActionKind::ToggleNotifications => {
            cfg.enable_notifications = !cfg.enable_notifications;
            cfg.save();
        }
        ActionKind::ToggleSideBubble => {
            cfg.show_unseen_side_bubble = !cfg.show_unseen_side_bubble;
            cfg.save();
        }
        ActionKind::ToggleWheelVolume => {
            cfg.enable_wheel_volume = !cfg.enable_wheel_volume;
            cfg.save();
        }
        ActionKind::ToggleTimelineScrub => {
            cfg.enable_timeline_scrub = !cfg.enable_timeline_scrub;
            cfg.save();
        }
        ActionKind::ToggleSourceBadge => {
            cfg.show_source_badge = !cfg.show_source_badge;
            cfg.save();
        }
        ActionKind::ToggleAudioOutputBtn => {
            cfg.show_audio_output_btn = !cfg.show_audio_output_btn;
            cfg.save();
        }
        ActionKind::SwitchToSettings => {
            cfg.welcome_completed = true;
            cfg.save();
            *mode = PanelMode::Settings;
            *scroll_y = 0.0;
        }
        ActionKind::SwitchToWelcome => {
            *mode = PanelMode::Welcome;
            *welcome_step = 0;
        }
        ActionKind::TriggerTestNotif => {
            test_notif_flag.store(true, Ordering::Relaxed);
        }
        ActionKind::OpenConfigFolder => {
            let dir = IslandConfig::config_dir();
            let _ = std::fs::create_dir_all(&dir);
            let path_h = HSTRING::from(dir.as_os_str());
            unsafe {
                let _ = ShellExecuteW(None, w!("open"), &path_h, None, None, SW_SHOWNORMAL);
            }
        }
        ActionKind::OpenUrl(url) => {
            let url_h = HSTRING::from(url);
            unsafe {
                let _ = ShellExecuteW(None, w!("open"), &url_h, None, None, SW_SHOWNORMAL);
            }
        }
        ActionKind::ResetDefaults => {
            let startup = cfg.start_with_windows;
            *cfg = IslandConfig::default();
            cfg.start_with_windows = startup;
            cfg.welcome_completed = true;
            cfg.save();
        }
        ActionKind::QuitApp => {
            quit_app_flag.store(true, Ordering::Relaxed);
            *should_close_win = true;
        }
        ActionKind::WelcomeStep(s) => {
            *welcome_step = s.min(2);
        }
        ActionKind::FinishWelcome => {
            cfg.welcome_completed = true;
            cfg.save();
            *should_close_win = true;
        }
    }
}

struct PanelRipple {
    x: f32,
    y: f32,
    age: f32,
    duration: f32,
    max_r: f32,
    rgb: [u8; 3],
}

struct UiBuilder<'a> {
    pixmap: &'a mut Pixmap,
    logical_w: f32,
    view_h: f32,
    font: &'a Font,
    hits: &'a mut Vec<HitItem>,
    toggle_anims: &'a mut HashMap<&'static str, f32>,
    toggle_animating: &'a mut bool,
    dt: f32,
    cursor_x: f32,
    cursor_y: f32,
    offset_y: f32,
    view_x: f32,
    view_y: f32,
    ac: [u8; 3],
    ac_bright: [u8; 3],
}

impl<'a> UiBuilder<'a> {
    #[inline]
    fn is_visible(&self, y: f32, h: f32) -> bool {
        y + h >= -6.0 && y <= self.view_h + 6.0
    }

    fn to_win(&self, r: RectF) -> RectF {
        RectF {
            x: self.view_x + r.x,
            y: self.view_y + r.y + self.offset_y,
            w: r.w,
            h: r.h,
        }
    }

    fn is_hovered(&self, r: RectF) -> bool {
        self.to_win(r).contains(self.cursor_x, self.cursor_y)
    }

    fn section_header(&mut self, y: &mut f32, title: &str) {
        if self.is_visible(*y, 22.0) {
            draw_text(
                self.pixmap,
                self.font,
                title,
                11.5,
                4.0,
                *y + 12.0,
                self.logical_w - 12.0,
                self.ac_bright,
            );
        }
        *y += 22.0;
    }

    fn toggle_row(&mut self, y: &mut f32, label: &'static str, desc: &str, value: bool, kind: ActionKind) {
        let w = self.logical_w - 14.0;
        let card = RectF { x: 0.0, y: *y, w, h: 52.0 };
        let target = if value { 1.0 } else { 0.0 };
        let t_entry = self.toggle_anims.entry(label).or_insert(target);
        if (target - *t_entry).abs() > 0.005 {
            *t_entry += (target - *t_entry) * smooth_factor(18.0, self.dt);
            *self.toggle_animating = true;
        } else {
            *t_entry = target;
        }
        let t = t_entry.clamp(0.0, 1.0);

        if self.is_visible(card.y, card.h) {
            let hovered = self.is_hovered(card);

            fill_rounded(
                self.pixmap,
                card,
                13.0,
                Color::from_rgba8(255, 255, 255, if hovered { 20 } else { 12 }),
            );
            stroke_rounded(
                self.pixmap,
                card,
                13.0,
                1.0,
                Color::from_rgba8(255, 255, 255, if hovered { 38 } else { 18 }),
            );

            draw_text(self.pixmap, self.font, label, 13.5, 14.0, *y + 22.0, w - 76.0, [242, 244, 250]);
            draw_text(self.pixmap, self.font, desc, 11.0, 14.0, *y + 40.0, w - 76.0, [154, 158, 174]);

            let sw_rect = RectF { x: w - 58.0, y: *y + 14.0, w: 44.0, h: 24.0 };
            let r_c = (255.0 + (self.ac[0] as f32 - 255.0) * t).round() as u8;
            let g_c = (255.0 + (self.ac[1] as f32 - 255.0) * t).round() as u8;
            let b_c = (255.0 + (self.ac[2] as f32 - 255.0) * t).round() as u8;
            let a_c = (34.0 + 201.0 * t).round() as u8;
            fill_rounded(self.pixmap, sw_rect, 12.0, Color::from_rgba8(r_c, g_c, b_c, a_c));
            if t > 0.05 {
                stroke_rounded(
                    self.pixmap,
                    sw_rect,
                    12.0,
                    1.0,
                    Color::from_rgba8(self.ac_bright[0], self.ac_bright[1], self.ac_bright[2], (180.0 * t) as u8),
                );
            }

            let knob_x = sw_rect.x + 3.0 + t * 20.0;
            fill_rounded(
                self.pixmap,
                RectF { x: knob_x, y: sw_rect.y + 3.0, w: 18.0, h: 18.0 },
                9.0,
                Color::from_rgba8(255, 255, 255, 250),
            );

            self.hits.push(HitItem {
                rect: self.to_win(card),
                kind: HitKind::Action(kind),
            });
        }
        *y += 60.0;
    }

    fn slider_row(
        &mut self,
        y: &mut f32,
        label: &str,
        value_text: &str,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        key: SliderKey,
        bar_rgb: [u8; 3],
    ) {
        let w = self.logical_w - 14.0;
        let card = RectF { x: 0.0, y: *y, w, h: 58.0 };
        if self.is_visible(card.y, card.h) {
            let track_x = 14.0;
            let track_w = w - 28.0;
            let track_y = *y + 37.0;
            let hit_rect = RectF { x: track_x - 6.0, y: track_y - 10.0, w: track_w + 12.0, h: 24.0 };
            let hovered = self.is_hovered(card);

            fill_rounded(
                self.pixmap,
                card,
                13.0,
                Color::from_rgba8(255, 255, 255, if hovered { 18 } else { 12 }),
            );
            stroke_rounded(
                self.pixmap,
                card,
                13.0,
                1.0,
                Color::from_rgba8(255, 255, 255, if hovered { 34 } else { 18 }),
            );

            let vw = measure_text_width(self.font, value_text, 12.0);
            draw_text(self.pixmap, self.font, label, 13.0, 14.0, *y + 22.0, w - vw - 26.0, [240, 242, 248]);
            draw_text(
                self.pixmap,
                self.font,
                value_text,
                12.0,
                w - 14.0 - vw,
                *y + 22.0,
                w - 10.0,
                mix_white(bar_rgb, 0.55),
            );

            fill_rounded(
                self.pixmap,
                RectF { x: track_x, y: track_y, w: track_w, h: 5.0 },
                2.5,
                Color::from_rgba8(255, 255, 255, 32),
            );

            let frac = slider_frac(value, min, max);
            let fw = (track_w * frac).max(5.0);
            if frac > 0.0 {
                let fg_rect = RectF { x: track_x, y: track_y, w: fw, h: 5.0 };
                if let Some(p) = rounded_rect(fg_rect.x, fg_rect.y, fg_rect.w, fg_rect.h, 2.5) {
                    let br_bright = mix_white(bar_rgb, 0.65);
                    let sh = LinearGradient::new(
                        SkiaPoint::from_xy(track_x, track_y),
                        SkiaPoint::from_xy(track_x + fw, track_y),
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(bar_rgb[0], bar_rgb[1], bar_rgb[2], 240)),
                            GradientStop::new(0.85, Color::from_rgba8(br_bright[0], br_bright[1], br_bright[2], 255)),
                            GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 255)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    )
                    .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(bar_rgb[0], bar_rgb[1], bar_rgb[2], 245)));
                    let paint = Paint {
                        shader: sh,
                        anti_alias: true,
                        ..Default::default()
                    };
                    self.pixmap.fill_path(&p, &paint, FillRule::Winding, ui_transform(), None);
                }
            }

            let kx = track_x + track_w * frac;
            fill_rounded(
                self.pixmap,
                RectF { x: kx - 7.0, y: track_y - 4.5, w: 14.0, h: 14.0 },
                7.0,
                Color::from_rgba8(255, 255, 255, 248),
            );

            let win_hit = self.to_win(hit_rect);
            self.hits.push(HitItem {
                rect: win_hit,
                kind: HitKind::Slider {
                    key,
                    min,
                    max,
                    step,
                    track_x: self.view_x + track_x,
                    track_w,
                },
            });
        }
        *y += 66.0;
    }

    fn segmented_monitor(&mut self, y: &mut f32, current: MonitorTarget) {
        let w = self.logical_w - 14.0;
        let card = RectF { x: 0.0, y: *y, w, h: 56.0 };
        if self.is_visible(card.y, card.h) {
            fill_rounded(self.pixmap, card, 13.0, Color::from_rgba8(255, 255, 255, 12));
            stroke_rounded(self.pixmap, card, 13.0, 1.0, Color::from_rgba8(255, 255, 255, 18));

            draw_text(self.pixmap, self.font, "Display Monitor", 13.5, 14.0, *y + 23.0, w - 250.0, [242, 244, 250]);
            draw_text(self.pixmap, self.font, "Screen where Dynamic Island appears", 11.0, 14.0, *y + 41.0, w - 250.0, [154, 158, 174]);

            let seg_bg = RectF { x: w - 236.0, y: *y + 11.0, w: 224.0, h: 34.0 };
            fill_rounded(self.pixmap, seg_bg, 10.0, Color::from_rgba8(0, 0, 0, 80));

            for (idx, target) in [MonitorTarget::Primary, MonitorTarget::FollowCursor].iter().enumerate() {
                let btn = RectF {
                    x: seg_bg.x + 3.0 + idx as f32 * 109.0,
                    y: seg_bg.y + 3.0,
                    w: 109.0,
                    h: 28.0,
                };
                let active = *target == current;
                let hov = self.is_hovered(btn);
                if active {
                    fill_rounded(self.pixmap, btn, 8.0, Color::from_rgba8(self.ac[0], self.ac[1], self.ac[2], 70));
                    stroke_rounded(self.pixmap, btn, 8.0, 1.0, Color::from_rgba8(self.ac_bright[0], self.ac_bright[1], self.ac_bright[2], 140));
                } else if hov {
                    fill_rounded(self.pixmap, btn, 8.0, Color::from_rgba8(255, 255, 255, 20));
                }
                let lbl = target.label();
                let tw = measure_text_width(self.font, lbl, 11.5);
                draw_text(
                    self.pixmap,
                    self.font,
                    lbl,
                    11.5,
                    btn.x + (btn.w - tw) * 0.5,
                    btn.y + 18.0,
                    btn.x + btn.w - 4.0,
                    if active { [245, 248, 255] } else { [180, 185, 200] },
                );
                self.hits.push(HitItem {
                    rect: self.to_win(btn),
                    kind: HitKind::Action(ActionKind::SetMonitor(*target)),
                });
            }
        }
        *y += 64.0;
    }

    fn swatches_row(&mut self, y: &mut f32, active_rgb: [u8; 3], adaptive: bool) {
        let w = self.logical_w - 14.0;
        let card = RectF { x: 0.0, y: *y, w, h: 74.0 };
        if self.is_visible(card.y, card.h) {
            fill_rounded(self.pixmap, card, 13.0, Color::from_rgba8(255, 255, 255, 12));
            stroke_rounded(self.pixmap, card, 13.0, 1.0, Color::from_rgba8(255, 255, 255, 18));

            draw_text(self.pixmap, self.font, "Luminous Accent Presets", 13.0, 14.0, *y + 21.0, w - 20.0, [240, 242, 248]);
            let sw_w = ((w - 28.0 - 5.0 * 8.0) / 6.0).max(52.0);
            for (i, (name, rgb)) in ACCENT_PRESETS.iter().enumerate() {
                let sx = 14.0 + i as f32 * (sw_w + 8.0);
                let sy = *y + 30.0;
                let r = RectF { x: sx, y: sy, w: sw_w, h: 32.0 };
                let selected = !adaptive && *rgb == active_rgb;
                let hov = self.is_hovered(r);
                fill_rounded(
                    self.pixmap,
                    r,
                    9.0,
                    Color::from_rgba8(rgb[0], rgb[1], rgb[2], if selected { 70 } else if hov { 45 } else { 26 }),
                );
                stroke_rounded(
                    self.pixmap,
                    r,
                    9.0,
                    if selected { 1.6 } else { 1.0 },
                    Color::from_rgba8(rgb[0], rgb[1], rgb[2], if selected { 245 } else { 100 }),
                );
                fill_rounded(
                    self.pixmap,
                    RectF { x: sx + 8.0, y: sy + 9.0, w: 14.0, h: 14.0 },
                    7.0,
                    Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255),
                );
                let short = name.split_whitespace().last().unwrap_or(name);
                draw_text(self.pixmap, self.font, short, 10.5, sx + 26.0, sy + 20.0, sx + sw_w - 4.0, [232, 236, 245]);
                self.hits.push(HitItem {
                    rect: self.to_win(r),
                    kind: HitKind::Action(ActionKind::SelectPreset(*rgb)),
                });
            }
        }
        *y += 82.0;
    }

    fn action_button(&mut self, rect: RectF, label: &str, primary: bool, danger: bool, kind: ActionKind) {
        if !self.is_visible(rect.y, rect.h) {
            return;
        }
        let hov = self.is_hovered(rect);
        let fill_col = if danger {
            Color::from_rgba8(239, 68, 68, if hov { 72 } else { 42 })
        } else if primary {
            Color::from_rgba8(self.ac[0], self.ac[1], self.ac[2], if hov { 95 } else { 62 })
        } else {
            Color::from_rgba8(255, 255, 255, if hov { 34 } else { 20 })
        };
        let border_col = if danger {
            Color::from_rgba8(248, 113, 113, if hov { 200 } else { 115 })
        } else if primary {
            Color::from_rgba8(self.ac_bright[0], self.ac_bright[1], self.ac_bright[2], if hov { 220 } else { 145 })
        } else {
            Color::from_rgba8(255, 255, 255, if hov { 65 } else { 32 })
        };
        fill_rounded(self.pixmap, rect, 11.0, fill_col);
        stroke_rounded(self.pixmap, rect, 11.0, 1.1, border_col);

        let tw = measure_text_width(self.font, label, 12.5);
        let text_col = if danger {
            [254, 202, 202]
        } else if primary {
            [245, 250, 255]
        } else {
            [225, 230, 242]
        };
        draw_text(
            self.pixmap,
            self.font,
            label,
            12.5,
            rect.x + (rect.w - tw) * 0.5,
            rect.y + rect.h * 0.5 + 4.5,
            rect.x + rect.w - 8.0,
            text_col,
        );
        self.hits.push(HitItem {
            rect: self.to_win(rect),
            kind: HitKind::Action(kind),
        });
    }
}

fn run_panel_window(
    initial_mode: PanelMode,
    config: Arc<Mutex<IslandConfig>>,
    test_notif_flag: Arc<AtomicBool>,
    quit_app_flag: Arc<AtomicBool>,
) -> windows::core::Result<()> {
    let font_bytes = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .expect("Could not load C:\\Windows\\Fonts\\segoeui.ttf");
    let font = Font::from_bytes(font_bytes, FontSettings::default()).unwrap();

    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("WinIslandControlPanelClass");
        let app_icon = LoadIconW(Some(hinstance.into()), PCWSTR(1 as *const u16)).unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(panel_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: app_icon,
            hIconSm: app_icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut wa as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let mut scale = (GetDpiForSystem().max(96) as f32) / 96.0;
        let mut phys_w = (WIN_W as f32 * scale).round() as i32;
        let mut phys_h = (WIN_H as f32 * scale).round() as i32;
        let mut win_x = wa.left + ((wa.right - wa.left) - phys_w) / 2;
        let mut win_y = wa.top + ((wa.bottom - wa.top) - phys_h) / 2;

        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            class_name,
            w!("Win Island"),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            win_x,
            win_y,
            phys_w,
            phys_h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;
        let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(app_icon.0 as isize)));
        let _ = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(app_icon.0 as isize)));
        let actual_dpi = GetDpiForWindow(hwnd);
        if actual_dpi >= 96 {
            scale = actual_dpi as f32 / 96.0;
            phys_w = (WIN_W as f32 * scale).round() as i32;
            phys_h = (WIN_H as f32 * scale).round() as i32;
            win_x = wa.left + ((wa.right - wa.left) - phys_w) / 2;
            win_y = wa.top + ((wa.bottom - wa.top) - phys_h) / 2;
            let _ = SetWindowPos(hwnd, None, win_x, win_y, phys_w, phys_h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        set_ui_scale(scale);
        PANEL_HWND.store(hwnd.0 as isize, Ordering::Relaxed);

        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let alloc_panel_dib = |mem_dc: HDC, pw: i32, ph: i32| -> windows::core::Result<(HBITMAP, HGDIOBJ, &'static mut [u8])> {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: pw,
                    biHeight: -ph,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits_ptr: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)?;
            let old_obj = SelectObject(mem_dc, hbmp.into());
            let dib_slice = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (pw * ph * 4) as usize);
            Ok((hbmp, old_obj, dib_slice))
        };

        let cfg_path_str = IslandConfig::config_path().to_string_lossy().into_owned();
        let (mut hbmp, old_obj, mut dib_slice) = alloc_panel_dib(mem_dc, phys_w, phys_h)?;
        let mut pixmap = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();

        let content_x = CARD_X + 206.0;
        let content_y = CARD_Y + 104.0;
        let content_w = 556u32;
        let content_h = 440u32;
        let mut scroll_pm = Pixmap::new(
            (content_w as f32 * scale).round() as u32,
            (content_h as f32 * scale).round() as u32,
        )
        .unwrap();

        let mut static_bg = StaticBgCache::build(phys_w, phys_h, scale, IslandConfig::default().accent_color);
        let mut mode = initial_mode;
        let mut tab = SettingsTab::General;
        let mut welcome_step: u8 = 0;
        let mut scroll_y: f32 = 0.0;
        let mut scroll_target: f32 = 0.0;
        let mut content_max_scroll: f32 = 0.0;
        let mut tab_ind_y: f32 = 0.0;
        let mut content_enter: f32 = 0.0;
        let mut open_anim: f32 = 0.0;
        let mut light_x: f32 = CARD_X + CARD_W * 0.5;
        let mut light_y: f32 = CARD_Y + 40.0;
        let mut ripples: Vec<PanelRipple> = Vec::new();
        let mut toggle_anims: HashMap<&'static str, f32> = HashMap::new();
        let mut test_notif_flash: f32 = 0.0;

        let mut hits: Vec<HitItem> = Vec::new();
        let mut tab_rects: Vec<(RectF, SettingsTab)> = Vec::new();
        let titlebar_rect = RectF { x: CARD_X, y: CARD_Y, w: CARD_W, h: 48.0 };
        let close_btn = RectF { x: CARD_X + CARD_W - 40.0, y: CARD_Y + 12.0, w: 26.0, h: 26.0 };
        let min_btn = RectF { x: CARD_X + CARD_W - 72.0, y: CARD_Y + 12.0, w: 26.0, h: 26.0 };

        let mut dragging_win: Option<(i32, i32, i32, i32)> = None;
        let mut dragging_slider: Option<(SliderKey, f32, f32, f32, f32, f32)> = None;
        let mut config_dirty = false;
        let mut last_config_edit = Instant::now();
        let mut prev_lx: f32 = -1.0;
        let mut prev_ly: f32 = -1.0;
        let mut prev_in_card = false;
        let mut prev_toggle_animating = false;
        let mut last_drawn_cfg = config.lock().map(|g| g.clone()).unwrap_or_default();
        let mut force_redraw = true;
        let mut first_present = true;
        let mut last_pulse_draw = Instant::now();
        let mut msg = MSG::default();
        let start_time = Instant::now();
        let mut last_frame = start_time;

        'panel_loop: loop {
            if PANEL_SHOULD_CLOSE.swap(false, Ordering::Relaxed) {
                break 'panel_loop;
            }
            let req = PANEL_REQUESTED_MODE.swap(0, Ordering::Relaxed);
            if req == PanelMode::Welcome as u8 {
                mode = PanelMode::Welcome;
                welcome_step = 0;
                content_enter = 0.0;
                force_redraw = true;
            } else if req == PanelMode::Settings as u8 {
                mode = PanelMode::Settings;
                content_enter = 0.0;
                force_redraw = true;
            }

            let mut clicked_pos: Option<(f32, f32)> = None;
            let mut mouse_up = false;
            let mut wheel_delta = 0.0f32;
            let mut close_now = false;

            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                match msg.message {
                    WM_QUIT => break 'panel_loop,
                    WM_LBUTTONDOWN => {
                        let cx = (msg.lParam.0 as i32 & 0xFFFF) as i16 as f32 / scale;
                        let cy = ((msg.lParam.0 as i32 >> 16) & 0xFFFF) as i16 as f32 / scale;
                        clicked_pos = Some((cx, cy));
                    }
                    WM_LBUTTONUP => {
                        mouse_up = true;
                    }
                    WM_MOUSEWHEEL => {
                        let raw = ((msg.wParam.0 >> 16) as u16) as i16;
                        wheel_delta += raw as f32 / 120.0;
                    }
                    WM_KEYDOWN => {
                        if msg.wParam.0 as u16 == VK_ESCAPE.0 {
                            close_now = true;
                        }
                    }
                    _ => {}
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if close_now {
                break 'panel_loop;
            }

            if IsIconic(hwnd).as_bool() {
                thread::sleep(Duration::from_millis(40));
                last_frame = Instant::now();
                continue;
            }

            let now = Instant::now();
            let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.001, 0.033);
            last_frame = now;
            let prev_open = open_anim;
            let prev_enter = content_enter;
            open_anim = (open_anim + dt / 0.22).min(1.0);
            content_enter = (content_enter + dt / 0.18).min(1.0);
            if test_notif_flash > 0.0 {
                test_notif_flash = (test_notif_flash - dt).max(0.0);
                force_redraw = true;
            }
            if !ripples.is_empty() {
                for r in &mut ripples {
                    r.age += dt;
                }
                ripples.retain(|r| r.age < r.duration);
                force_redraw = true;
            }

            if mouse_up || (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) == 0 {
                let ended_win = dragging_win.take().is_some();
                let ended_slider = dragging_slider.take().is_some();
                if ended_win || ended_slider {
                    let _ = ReleaseCapture();
                    force_redraw = true;
                }
                if ended_slider && config_dirty {
                    if let Ok(mut cfg) = config.lock() {
                        cfg.save();
                    }
                    config_dirty = false;
                }
            }

            if config_dirty && dragging_slider.is_none() && last_config_edit.elapsed() >= Duration::from_millis(260) {
                if let Ok(mut cfg) = config.lock() {
                    cfg.save();
                }
                config_dirty = false;
            }

            let cur_dpi = GetDpiForWindow(hwnd);
            let new_scale = if cur_dpi >= 96 { cur_dpi as f32 / 96.0 } else { scale };
            if (new_scale - scale).abs() > 0.01 {
                scale = new_scale;
                set_ui_scale(scale);
                phys_w = (WIN_W as f32 * scale).round() as i32;
                phys_h = (WIN_H as f32 * scale).round() as i32;
                let (new_hbmp, _, new_slice) = alloc_panel_dib(mem_dc, phys_w, phys_h)?;
                let _ = DeleteObject(hbmp.into());
                hbmp = new_hbmp;
                dib_slice = new_slice;
                pixmap = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();
                scroll_pm = Pixmap::new(
                    (content_w as f32 * scale).round() as u32,
                    (content_h as f32 * scale).round() as u32,
                )
                .unwrap();
                let _ = SetWindowPos(hwnd, None, win_x, win_y, phys_w, phys_h, SWP_NOZORDER | SWP_NOACTIVATE);
                force_redraw = true;
            }

            let mut cur = POINT::default();
            let _ = GetCursorPos(&mut cur);
            let lx = (cur.x - win_x) as f32 / scale;
            let ly = (cur.y - win_y) as f32 / scale;

            let mut moved_window = false;
            if let Some((sx, sy, ox, oy)) = dragging_win {
                let nx = ox + (cur.x - sx);
                let ny = oy + (cur.y - sy);
                if (nx, ny) != (win_x, win_y) {
                    win_x = nx;
                    win_y = ny;
                    moved_window = true;
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        win_x,
                        win_y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }

            if let Some((key, min, max, step, track_x, track_w)) = dragging_slider {
                let frac = ((lx - track_x) / track_w).clamp(0.0, 1.0);
                let mut v = min + frac * (max - min);
                if step > 0.0 {
                    v = (v / step).round() * step;
                }
                v = v.clamp(min, max);
                if let Ok(mut cfg) = config.lock() {
                    apply_slider(&mut cfg, key, v);
                }
                config_dirty = true;
                last_config_edit = now;
                force_redraw = true;
            }

            if wheel_delta.abs() > 0.005 && mode == PanelMode::Settings && content_max_scroll > 0.0 {
                scroll_target = (scroll_target - wheel_delta * 76.0).clamp(0.0, content_max_scroll);
                force_redraw = true;
            }
            scroll_target = scroll_target.clamp(0.0, content_max_scroll);
            let scroll_moving = (scroll_target - scroll_y).abs() > 0.12;
            if scroll_moving {
                scroll_y += (scroll_target - scroll_y) * smooth_factor(20.0, dt);
            } else {
                scroll_y = scroll_target;
            }

            let card_rect = RectF { x: CARD_X, y: CARD_Y, w: CARD_W, h: CARD_H };
            let in_card = card_rect.contains(lx, ly);
            let mut spotlight_moving = false;
            if in_card {
                let dx = lx - light_x;
                let dy = ly - light_y;
                if dx.abs() > 0.35 || dy.abs() > 0.35 {
                    let lp = smooth_factor(16.0, dt);
                    light_x += dx * lp;
                    light_y += dy * lp;
                    spotlight_moving = true;
                } else {
                    light_x = lx;
                    light_y = ly;
                }
            }

            let target_ind_y = (tab as usize) as f32 * 44.0;
            let tab_moving = (target_ind_y - tab_ind_y).abs() > 0.12;
            if tab_moving {
                tab_ind_y += (target_ind_y - tab_ind_y) * smooth_factor(20.0, dt);
            } else {
                tab_ind_y = target_ind_y;
            }

            let cursor_moved = !moved_window
                && (in_card != prev_in_card
                    || (in_card && ((lx - prev_lx).abs() > 0.25 || (ly - prev_ly).abs() > 0.25)));
            prev_lx = lx;
            prev_ly = ly;
            prev_in_card = in_card;

            let cfg_snap = config.lock().map(|g| g.clone()).unwrap_or_default();
            let cfg_changed = cfg_snap != last_drawn_cfg;
            let welcome_hero_anim = mode == PanelMode::Welcome && welcome_step == 0;
            let pulse_due = mode == PanelMode::Settings && last_pulse_draw.elapsed() >= Duration::from_millis(85);
            let opening = open_anim < 1.0 || (open_anim - prev_open).abs() > 0.0001;
            let entering = content_enter < 1.0 || (content_enter - prev_enter).abs() > 0.0001;

            let mut active_animating = opening
                || entering
                || !ripples.is_empty()
                || test_notif_flash > 0.0
                || scroll_moving
                || tab_moving
                || spotlight_moving
                || prev_toggle_animating
                || dragging_slider.is_some()
                || welcome_hero_anim;

            let should_render = force_redraw
                || active_animating
                || cursor_moved
                || cfg_changed
                || clicked_pos.is_some()
                || pulse_due;

            let elapsed = start_time.elapsed().as_secs_f32();
            let ac = cfg_snap.accent_color;
            let ac_bright = mix_white(ac, 0.45);
            let ac_pale = mix_white(ac, 0.78);
            let mut toggle_animating_now = false;

            if should_render {
                force_redraw = false;
                last_drawn_cfg = cfg_snap.clone();
                if mode == PanelMode::Settings {
                    last_pulse_draw = now;
                }

                static_bg.ensure(phys_w, phys_h, scale, ac);
                pixmap.data_mut().copy_from_slice(static_bg.bg.data());
                hits.clear();
                tab_rects.clear();

                // Pointer spotlight & click ripples rendered strictly inside tight local bounding circles
                if in_card {
                    if let Some(spot_p) = rounded_rect(light_x - 180.0, light_y - 180.0, 360.0, 360.0, 180.0) {
                        if let Some(spot) = RadialGradient::new(
                            SkiaPoint::from_xy(light_x, light_y),
                            1.0,
                            SkiaPoint::from_xy(light_x, light_y),
                            180.0,
                            vec![
                                GradientStop::new(0.0, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 24)),
                                GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                            ],
                            SpreadMode::Pad,
                            Transform::identity(),
                        ) {
                            let sp = Paint { shader: spot, anti_alias: true, ..Default::default() };
                            pixmap.fill_path(&spot_p, &sp, FillRule::Winding, ui_transform(), Some(&static_bg.card_mask));
                        }
                    }
                }

                for r in &ripples {
                    let t = (r.age / r.duration).clamp(0.0, 1.0);
                    let ease = 1.0 - (1.0 - t) * (1.0 - t);
                    let cur_r = (10.0 + ease * r.max_r).max(2.0);
                    let a_peak = (78.0 * (1.0 - t) * (1.0 - t)) as u8;
                    if a_peak > 0 {
                        if let Some(rip_p) = rounded_rect(r.x - cur_r, r.y - cur_r, cur_r * 2.0, cur_r * 2.0, cur_r) {
                            if let Some(rip_sh) = RadialGradient::new(
                                SkiaPoint::from_xy(r.x, r.y),
                                (cur_r * 0.15).max(0.5),
                                SkiaPoint::from_xy(r.x, r.y),
                                cur_r,
                                vec![
                                    GradientStop::new(0.0, Color::from_rgba8(r.rgb[0], r.rgb[1], r.rgb[2], 0)),
                                    GradientStop::new(0.65, Color::from_rgba8(r.rgb[0], r.rgb[1], r.rgb[2], a_peak)),
                                    GradientStop::new(1.0, Color::from_rgba8(r.rgb[0], r.rgb[1], r.rgb[2], 0)),
                                ],
                                SpreadMode::Pad,
                                Transform::identity(),
                            ) {
                                let rp = Paint { shader: rip_sh, anti_alias: true, ..Default::default() };
                                pixmap.fill_path(&rip_p, &rp, FillRule::Winding, ui_transform(), Some(&static_bg.card_mask));
                            }
                        }
                    }
                }

            // Header / Titlebar
            fill_rounded(
                &mut pixmap,
                RectF { x: CARD_X + 18.0, y: CARD_Y + 20.0, w: 12.0, h: 12.0 },
                6.0,
                Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 255),
            );
            let hdr_title = match mode {
                PanelMode::Welcome => "Win Island — Welcome Guide",
                PanelMode::Settings => "Win Island — Control Panel",
            };
            draw_text(&mut pixmap, &font, hdr_title, 13.5, CARD_X + 38.0, CARD_Y + 30.0, CARD_X + 430.0, [242, 245, 252]);

            // Close & Minimize buttons
            let close_hov = close_btn.contains(lx, ly);
            let min_hov = min_btn.contains(lx, ly);

            fill_rounded(
                &mut pixmap,
                min_btn,
                9.0,
                Color::from_rgba8(255, 255, 255, if min_hov { 38 } else { 18 }),
            );
            fill_rounded(
                &mut pixmap,
                RectF { x: min_btn.x + 8.0, y: min_btn.y + 12.5, w: 10.0, h: 1.6 },
                0.8,
                Color::from_rgba8(225, 228, 238, 235),
            );

            fill_rounded(
                &mut pixmap,
                close_btn,
                9.0,
                Color::from_rgba8(239, 68, 68, if close_hov { 195 } else { 28 }),
            );
            icons::draw_close_icon(
                &mut pixmap,
                close_btn.x + 13.0,
                close_btn.y + 13.0,
                9.0,
                [240, 242, 248, 240],
            );

            // Track tab clicks separately before generic hits
            if mode == PanelMode::Settings {
                // Mode switch pill in header
                let mode_btn = RectF { x: CARD_X + CARD_W - 214.0, y: CARD_Y + 12.0, w: 132.0, h: 26.0 };
                let mh = mode_btn.contains(lx, ly);
                fill_rounded(&mut pixmap, mode_btn, 9.0, Color::from_rgba8(255, 255, 255, if mh { 34 } else { 18 }));
                draw_text(&mut pixmap, &font, "Welcome Guide", 11.5, mode_btn.x + 22.0, mode_btn.y + 17.0, mode_btn.x + mode_btn.w - 8.0, [215, 222, 238]);
                hits.push(HitItem { rect: mode_btn, kind: HitKind::Action(ActionKind::SwitchToWelcome) });

                // Sidebar with gliding active indicator
                let sb_x = CARD_X + 16.0;
                let sb_y = CARD_Y + 62.0;
                let sb_w = 176.0;
                let ind_r = RectF { x: sb_x, y: sb_y + tab_ind_y, w: sb_w, h: 38.0 };
                fill_rounded(&mut pixmap, ind_r, 11.0, Color::from_rgba8(ac[0], ac[1], ac[2], 52));
                stroke_rounded(&mut pixmap, ind_r, 11.0, 1.1, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 140));
                fill_rounded(
                    &mut pixmap,
                    RectF { x: ind_r.x + 6.0, y: ind_r.y + 10.0, w: 3.5, h: 18.0 },
                    1.75,
                    Color::from_rgba8(ac_pale[0], ac_pale[1], ac_pale[2], 255),
                );
                for (i, t) in SettingsTab::ALL.iter().enumerate() {
                    let r = RectF { x: sb_x, y: sb_y + i as f32 * 44.0, w: sb_w, h: 38.0 };
                    let active = *t == tab;
                    let hov = r.contains(lx, ly);
                    if !active && hov {
                        fill_rounded(&mut pixmap, r, 11.0, Color::from_rgba8(255, 255, 255, 18));
                    }
                    draw_text(
                        &mut pixmap,
                        &font,
                        t.title(),
                        13.0,
                        r.x + 16.0,
                        r.y + 23.5,
                        r.x + r.w - 10.0,
                        if active { [248, 250, 255] } else { [186, 192, 208] },
                    );
                    tab_rects.push((r, *t));
                }

                // Bottom sidebar Test Banner + Live sync card with pulse shimmer
                let test_btn = RectF { x: sb_x, y: CARD_Y + CARD_H - 96.0, w: sb_w, h: 34.0 };
                let tb_hov = test_btn.contains(lx, ly);
                fill_rounded(&mut pixmap, test_btn, 11.0, Color::from_rgba8(251, 191, 36, if test_notif_flash > 0.0 { 72 } else if tb_hov { 54 } else { 28 }));
                stroke_rounded(&mut pixmap, test_btn, 11.0, 1.0, Color::from_rgba8(251, 191, 36, if test_notif_flash > 0.0 { 200 } else { 120 }));
                let test_lbl = if test_notif_flash > 0.0 { "Banner Sent!" } else { "Test Notification" };
                let tlw = measure_text_width(&font, test_lbl, 12.0);
                draw_text(&mut pixmap, &font, test_lbl, 12.0, test_btn.x + (test_btn.w - tlw) * 0.5, test_btn.y + 21.0, test_btn.x + test_btn.w - 8.0, [254, 226, 148]);
                hits.push(HitItem { rect: test_btn, kind: HitKind::Action(ActionKind::TriggerTestNotif) });

                let info_card = RectF { x: sb_x, y: CARD_Y + CARD_H - 54.0, w: sb_w, h: 40.0 };
                fill_rounded(&mut pixmap, info_card, 11.0, Color::from_rgba8(255, 255, 255, 10));
                let sync_pulse = (elapsed * 3.0).sin() * 0.5 + 0.5;
                fill_rounded(&mut pixmap, RectF { x: info_card.x + 10.0, y: info_card.y + 14.0, w: 12.0, h: 12.0 }, 6.0, Color::from_rgba8(74, 222, 128, (40.0 + sync_pulse * 50.0) as u8));
                fill_rounded(&mut pixmap, RectF { x: info_card.x + 12.0, y: info_card.y + 16.0, w: 8.0, h: 8.0 }, 4.0, Color::from_rgba8(74, 222, 128, 245));
                draw_text(&mut pixmap, &font, "Live sync enabled", 11.5, info_card.x + 26.0, info_card.y + 24.0, info_card.x + info_card.w - 8.0, [175, 184, 200]);

                // Vertical divider
                fill_rounded(
                    &mut pixmap,
                    RectF { x: CARD_X + 199.0, y: CARD_Y + 56.0, w: 1.0, h: CARD_H - 70.0 },
                    0.5,
                    Color::from_rgba8(255, 255, 255, 18),
                );

                let enter_ease = 1.0 - (1.0 - content_enter) * (1.0 - content_enter) * (1.0 - content_enter);
                let enter_dy = (1.0 - enter_ease) * 10.0;

                // Content header
                draw_text(&mut pixmap, &font, tab.title(), 18.0, content_x, CARD_Y + 78.0 + enter_dy * 0.4, CARD_X + CARD_W - 24.0, [245, 247, 252]);
                draw_text(&mut pixmap, &font, tab.subtitle(), 11.5, content_x, CARD_Y + 94.0 + enter_dy * 0.4, CARD_X + CARD_W - 24.0, [152, 158, 174]);

                // Scrollable content area
                scroll_pm.fill(Color::TRANSPARENT);
                let mut cy = -scroll_y + 4.0 + enter_dy;
                {
                    let mut ui = UiBuilder {
                        pixmap: &mut scroll_pm,
                        logical_w: content_w as f32,
                        view_h: content_h as f32,
                        font: &font,
                        hits: &mut hits,
                        toggle_anims: &mut toggle_anims,
                        toggle_animating: &mut toggle_animating_now,
                        dt,
                        cursor_x: lx,
                        cursor_y: ly,
                        offset_y: 0.0,
                        view_x: content_x,
                        view_y: content_y,
                        ac,
                        ac_bright,
                    };

                    match tab {
                        SettingsTab::General => {
                            ui.section_header(&mut cy, "STARTUP & VISIBILITY");
                            ui.toggle_row(
                                &mut cy,
                                "Start with Windows",
                                "Automatically launch Win Island when you sign in",
                                cfg_snap.start_with_windows,
                                ActionKind::ToggleStartWithWindows,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Show Welcome Screen on Startup",
                                "Open the quick-start guide each time Win Island starts",
                                cfg_snap.show_welcome_on_start,
                                ActionKind::ToggleWelcomeOnStart,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Auto-Hide in Fullscreen Apps",
                                "Automatically conceal the island over games and fullscreen video",
                                cfg_snap.auto_hide_fullscreen,
                                ActionKind::ToggleAutoHideFs,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Hide Pill When Completely Idle",
                                "Hide collapsed island when no music or unseen notifications are active",
                                cfg_snap.hide_when_idle,
                                ActionKind::ToggleHideIdle,
                            );
                            cy += 6.0;
                            ui.section_header(&mut cy, "QUICK ACTIONS");
                            let row_w = (content_w as f32 - 22.0) * 0.5;
                            ui.action_button(
                                RectF { x: 0.0, y: cy, w: row_w, h: 38.0 },
                                "Launch Welcome Guide",
                                true,
                                false,
                                ActionKind::SwitchToWelcome,
                            );
                            ui.action_button(
                                RectF { x: row_w + 8.0, y: cy, w: row_w, h: 38.0 },
                                "Trigger Test Notification",
                                false,
                                false,
                                ActionKind::TriggerTestNotif,
                            );
                            cy += 48.0;
                        }
                        SettingsTab::Position => {
                            ui.section_header(&mut cy, "SCREEN PLACEMENT");
                            ui.segmented_monitor(&mut cy, cfg_snap.monitor_target);
                            ui.slider_row(
                                &mut cy,
                                "Top Screen Margin",
                                &format!("{} px", cfg_snap.top_margin),
                                cfg_snap.top_margin as f32,
                                0.0,
                                64.0,
                                1.0,
                                SliderKey::TopMargin,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Horizontal Offset",
                                &format!("{:+} px", cfg_snap.horizontal_offset),
                                cfg_snap.horizontal_offset as f32,
                                -400.0,
                                400.0,
                                4.0,
                                SliderKey::HorizontalOffset,
                                ac,
                            );
                            cy += 4.0;
                            ui.section_header(&mut cy, "PILL DIMENSIONS");
                            ui.slider_row(
                                &mut cy,
                                "Collapsed Idle Width",
                                &format!("{:.0} px", cfg_snap.collapsed_idle_width),
                                cfg_snap.collapsed_idle_width,
                                110.0,
                                260.0,
                                2.0,
                                SliderKey::IdleWidth,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Collapsed Media Width",
                                &format!("{:.0} px", cfg_snap.collapsed_media_width),
                                cfg_snap.collapsed_media_width,
                                150.0,
                                300.0,
                                2.0,
                                SliderKey::MediaWidth,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Collapsed Pill Height",
                                &format!("{:.0} px", cfg_snap.collapsed_height),
                                cfg_snap.collapsed_height,
                                26.0,
                                48.0,
                                1.0,
                                SliderKey::CollapsedHeight,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Expanded Panel Width",
                                &format!("{:.0} px", cfg_snap.expanded_width),
                                cfg_snap.expanded_width,
                                300.0,
                                440.0,
                                4.0,
                                SliderKey::ExpandedWidth,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Expanded Corner Radius",
                                &format!("{:.0} px", cfg_snap.expanded_corner_radius),
                                cfg_snap.expanded_corner_radius,
                                12.0,
                                36.0,
                                1.0,
                                SliderKey::CornerRadius,
                                ac,
                            );
                        }
                        SettingsTab::Appearance => {
                            ui.section_header(&mut cy, "LUMINOUS ACCENT & COLORS");
                            ui.toggle_row(
                                &mut cy,
                                "Adaptive Album Art Accent",
                                "Automatically tint Luminous glow, comet, and ripples from track cover art",
                                cfg_snap.adaptive_album_accent,
                                ActionKind::ToggleAdaptiveAccent,
                            );
                            ui.swatches_row(&mut cy, cfg_snap.accent_color, cfg_snap.adaptive_album_accent);
                            ui.slider_row(
                                &mut cy,
                                "Custom Red Channel",
                                &format!("{}", cfg_snap.accent_color[0]),
                                cfg_snap.accent_color[0] as f32,
                                0.0,
                                255.0,
                                1.0,
                                SliderKey::AccentR,
                                [248, 113, 113],
                            );
                            ui.slider_row(
                                &mut cy,
                                "Custom Green Channel",
                                &format!("{}", cfg_snap.accent_color[1]),
                                cfg_snap.accent_color[1] as f32,
                                0.0,
                                255.0,
                                1.0,
                                SliderKey::AccentG,
                                [74, 222, 128],
                            );
                            ui.slider_row(
                                &mut cy,
                                "Custom Blue Channel",
                                &format!("{}", cfg_snap.accent_color[2]),
                                cfg_snap.accent_color[2] as f32,
                                0.0,
                                255.0,
                                1.0,
                                SliderKey::AccentB,
                                [96, 165, 250],
                            );
                            cy += 4.0;
                            ui.section_header(&mut cy, "GLASS & LUMINOUS EFFECTS");
                            ui.slider_row(
                                &mut cy,
                                "Glass Background Opacity",
                                &format!("{:.0}%", cfg_snap.glass_opacity * 100.0),
                                cfg_snap.glass_opacity,
                                0.45,
                                1.0,
                                0.01,
                                SliderKey::GlassOpacity,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Luminous Glow Intensity",
                                &format!("{:.0}%", cfg_snap.luminous_glow_intensity * 100.0),
                                cfg_snap.luminous_glow_intensity,
                                0.0,
                                2.0,
                                0.05,
                                SliderKey::GlowIntensity,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Comet Tail Beam Intensity",
                                &format!("{:.0}%", cfg_snap.comet_trail_intensity * 100.0),
                                cfg_snap.comet_trail_intensity,
                                0.0,
                                2.0,
                                0.05,
                                SliderKey::CometIntensity,
                                ac,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Show Album Art Thumbnail",
                                "Display mini album artwork in collapsed and expanded views",
                                cfg_snap.show_album_art,
                                ActionKind::ToggleAlbumArt,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Show Audio Visualizer Bars",
                                "Animated 4-bar equalizer dancing to active media playback",
                                cfg_snap.show_visualizer,
                                ActionKind::ToggleVisualizer,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Marquee Text Scrolling",
                                "Smoothly scroll long song titles and artist names",
                                cfg_snap.marquee_enabled,
                                ActionKind::ToggleMarquee,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Marquee Scroll Speed",
                                &format!("{:.0} px/s", cfg_snap.marquee_speed),
                                cfg_snap.marquee_speed,
                                12.0,
                                64.0,
                                2.0,
                                SliderKey::MarqueeSpeed,
                                ac,
                            );
                        }
                        SettingsTab::Behavior => {
                            ui.section_header(&mut cy, "TIMERS & AUTO-COLLAPSE");
                            let ac_txt = if cfg_snap.auto_collapse_secs < 0.05 {
                                "Never".to_string()
                            } else {
                                format!("{:.1}s", cfg_snap.auto_collapse_secs)
                            };
                            ui.slider_row(
                                &mut cy,
                                "Mouse-Leave Auto-Collapse",
                                &ac_txt,
                                cfg_snap.auto_collapse_secs,
                                0.0,
                                15.0,
                                0.5,
                                SliderKey::AutoCollapse,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Notification Banner Duration",
                                &format!("{:.1}s", cfg_snap.notif_banner_secs),
                                cfg_snap.notif_banner_secs,
                                1.0,
                                12.0,
                                0.5,
                                SliderKey::NotifDuration,
                                [251, 191, 36],
                            );
                            ui.slider_row(
                                &mut cy,
                                "Volume HUD Duration",
                                &format!("{:.1}s", cfg_snap.volume_hud_secs),
                                cfg_snap.volume_hud_secs,
                                0.5,
                                6.0,
                                0.2,
                                SliderKey::VolumeHudDuration,
                                ac,
                            );
                            cy += 4.0;
                            ui.section_header(&mut cy, "INPUT & PHYSICS");
                            ui.slider_row(
                                &mut cy,
                                "Scroll Wheel Volume Step",
                                &format!("{:.0}%", cfg_snap.wheel_volume_step),
                                cfg_snap.wheel_volume_step,
                                1.0,
                                12.0,
                                1.0,
                                SliderKey::WheelStep,
                                ac,
                            );
                            ui.slider_row(
                                &mut cy,
                                "Spring Animation Speed",
                                &format!("{:.2}x", cfg_snap.spring_speed),
                                cfg_snap.spring_speed,
                                0.5,
                                2.0,
                                0.05,
                                SliderKey::SpringSpeed,
                                ac,
                            );
                        }
                        SettingsTab::Modules => {
                            ui.section_header(&mut cy, "ISLAND MODULES & CONTROLS");
                            ui.toggle_row(
                                &mut cy,
                                "Windows Notifications & Drawer",
                                "Show live iOS-style toast banners and expandable alert history",
                                cfg_snap.enable_notifications,
                                ActionKind::ToggleNotifications,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Unseen Notification Side Bubble",
                                "Detached luminous amber bell bubble next to the collapsed island",
                                cfg_snap.show_unseen_side_bubble,
                                ActionKind::ToggleSideBubble,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Mouse Wheel Volume Control",
                                "Scroll anywhere over the pill to raise or lower Windows volume",
                                cfg_snap.enable_wheel_volume,
                                ActionKind::ToggleWheelVolume,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Interactive Comet Timeline Scrub",
                                "Click or drag along the glowing progress bar to seek media",
                                cfg_snap.enable_timeline_scrub,
                                ActionKind::ToggleTimelineScrub,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Source App Switcher Badge",
                                "Show active player app icon and cycle between multiple media tabs",
                                cfg_snap.show_source_badge,
                                ActionKind::ToggleSourceBadge,
                            );
                            ui.toggle_row(
                                &mut cy,
                                "Audio Output Selector Button",
                                "Show speaker/headphone button to switch output devices & mute",
                                cfg_snap.show_audio_output_btn,
                                ActionKind::ToggleAudioOutputBtn,
                            );
                        }
                        SettingsTab::System => {
                            ui.section_header(&mut cy, "CONFIGURATION & STORAGE");
                            let w = content_w as f32 - 14.0;
                            let path_card = RectF { x: 0.0, y: cy, w, h: 66.0 };
                            if ui.is_visible(path_card.y, path_card.h) {
                                fill_rounded(ui.pixmap, path_card, 13.0, Color::from_rgba8(255, 255, 255, 12));
                                stroke_rounded(ui.pixmap, path_card, 13.0, 1.0, Color::from_rgba8(255, 255, 255, 18));
                                draw_text(ui.pixmap, ui.font, "Config File Location", 13.0, 14.0, cy + 23.0, w - 20.0, [240, 242, 248]);
                                draw_text(ui.pixmap, ui.font, &cfg_path_str, 11.0, 14.0, cy + 45.0, w - 20.0, [154, 160, 178]);
                            }
                            cy += 76.0;

                            let btn_w = (w - 10.0) * 0.5;
                            ui.action_button(
                                RectF { x: 0.0, y: cy, w: btn_w, h: 40.0 },
                                "Open Config Folder",
                                true,
                                false,
                                ActionKind::OpenConfigFolder,
                            );
                            ui.action_button(
                                RectF { x: btn_w + 10.0, y: cy, w: btn_w, h: 40.0 },
                                "Launch Welcome Guide",
                                false,
                                false,
                                ActionKind::SwitchToWelcome,
                            );
                            cy += 54.0;

                            ui.section_header(&mut cy, "RESET & APPLICATION");
                            ui.action_button(
                                RectF { x: 0.0, y: cy, w: btn_w, h: 40.0 },
                                "Reset All Settings to Defaults",
                                false,
                                false,
                                ActionKind::ResetDefaults,
                            );
                            ui.action_button(
                                RectF { x: btn_w + 10.0, y: cy, w: btn_w, h: 40.0 },
                                "Quit Win Island",
                                false,
                                true,
                                ActionKind::QuitApp,
                            );
                            cy += 50.0;
                        }
                        SettingsTab::About => {
                            let w = content_w as f32 - 14.0;
                            let hero = RectF { x: 0.0, y: cy, w, h: 80.0 };
                            if ui.is_visible(hero.y, hero.h) {
                                let hero_hov = ui.is_hovered(hero);
                                fill_rounded(
                                    ui.pixmap,
                                    hero,
                                    14.0,
                                    Color::from_rgba8(ac[0], ac[1], ac[2], if hero_hov { 36 } else { 22 }),
                                );
                                stroke_rounded(
                                    ui.pixmap,
                                    hero,
                                    14.0,
                                    1.05,
                                    Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], if hero_hov { 170 } else { 95 }),
                                );

                                // Mini Win Island emblem badge
                                let badge_r = RectF { x: 14.0, y: cy + 14.0, w: 52.0, h: 52.0 };
                                fill_rounded(ui.pixmap, badge_r, 13.0, Color::from_rgba8(10, 12, 20, 235));
                                stroke_rounded(ui.pixmap, badge_r, 13.0, 1.0, Color::from_rgba8(255, 255, 255, 36));
                                let mini_pill = RectF { x: badge_r.x + 8.0, y: badge_r.y + 19.0, w: 36.0, h: 14.0 };
                                fill_rounded(ui.pixmap, mini_pill, 7.0, Color::from_rgba8(ac[0], ac[1], ac[2], 70));
                                stroke_rounded(ui.pixmap, mini_pill, 7.0, 1.1, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 235));
                                fill_rounded(
                                    ui.pixmap,
                                    RectF { x: mini_pill.x + 5.0, y: mini_pill.y + 4.5, w: 5.0, h: 5.0 },
                                    2.5,
                                    Color::from_rgba8(74, 222, 128, 255),
                                );
                                fill_rounded(
                                    ui.pixmap,
                                    RectF { x: mini_pill.x + 14.0, y: mini_pill.y + 5.5, w: 16.0, h: 3.0 },
                                    1.5,
                                    Color::from_rgba8(240, 245, 255, 220),
                                );

                                // App name + current version pill
                                let title_x = 78.0;
                                draw_text(ui.pixmap, ui.font, "Win Island", 16.5, title_x, cy + 32.0, title_x + 120.0, [246, 248, 255]);
                                let ver_lbl = format!("v{APP_VERSION}");
                                let vw = measure_text_width(ui.font, &ver_lbl, 11.0) + 16.0;
                                let vx = title_x + measure_text_width(ui.font, "Win Island", 16.5) + 10.0;
                                let vr = RectF { x: vx, y: cy + 17.0, w: vw, h: 20.0 };
                                fill_rounded(ui.pixmap, vr, 10.0, Color::from_rgba8(ac[0], ac[1], ac[2], 75));
                                stroke_rounded(ui.pixmap, vr, 10.0, 1.0, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 185));
                                draw_text(ui.pixmap, ui.font, &ver_lbl, 11.0, vr.x + 8.0, vr.y + 13.5, vr.x + vr.w - 4.0, [244, 248, 255]);

                                draw_text(ui.pixmap, ui.font, "by Gradient Labs.", 13.0, title_x, cy + 51.5, w - 16.0, ac_bright);
                                draw_text(ui.pixmap, ui.font, "ColorOS 17 Luminous Dynamic Island for Windows", 11.0, title_x, cy + 68.0, w - 16.0, [164, 170, 188]);

                                ui.hits.push(HitItem {
                                    rect: ui.to_win(hero),
                                    kind: HitKind::Action(ActionKind::OpenUrl(GRADIENT_URL)),
                                });
                            }
                            cy += 92.0;

                            ui.section_header(&mut cy, "CREATOR & SOCIAL LINKS");
                            let card_w = (w - 10.0) * 0.5;
                            let web_card = RectF { x: 0.0, y: cy, w: card_w, h: 68.0 };
                            let ig_card = RectF { x: card_w + 10.0, y: cy, w: card_w, h: 68.0 };
                            if ui.is_visible(web_card.y, web_card.h) {
                                let web_hov = ui.is_hovered(web_card);
                                fill_rounded(ui.pixmap, web_card, 13.0, Color::from_rgba8(255, 255, 255, if web_hov { 22 } else { 12 }));
                                stroke_rounded(
                                    ui.pixmap,
                                    web_card,
                                    13.0,
                                    1.0,
                                    if web_hov {
                                        Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 165)
                                    } else {
                                        Color::from_rgba8(255, 255, 255, 20)
                                    },
                                );
                                draw_text(ui.pixmap, ui.font, "by Gradient Labs.", 13.0, web_card.x + 14.0, web_card.y + 24.0, web_card.x + web_card.w - 12.0, [242, 245, 252]);
                                draw_text(ui.pixmap, ui.font, "gradientlabs-page.vercel.app", 10.5, web_card.x + 14.0, web_card.y + 42.0, web_card.x + web_card.w - 12.0, ac_bright);
                                draw_text(ui.pixmap, ui.font, "Open Official Page  ->", 10.5, web_card.x + 14.0, web_card.y + 58.0, web_card.x + web_card.w - 12.0, [172, 180, 198]);
                                ui.hits.push(HitItem {
                                    rect: ui.to_win(web_card),
                                    kind: HitKind::Action(ActionKind::OpenUrl(GRADIENT_URL)),
                                });

                                let ig_hov = ui.is_hovered(ig_card);
                                let ig_col = [244u8, 114u8, 182u8];
                                fill_rounded(ui.pixmap, ig_card, 13.0, Color::from_rgba8(255, 255, 255, if ig_hov { 22 } else { 12 }));
                                stroke_rounded(
                                    ui.pixmap,
                                    ig_card,
                                    13.0,
                                    1.0,
                                    if ig_hov {
                                        Color::from_rgba8(ig_col[0], ig_col[1], ig_col[2], 175)
                                    } else {
                                        Color::from_rgba8(255, 255, 255, 20)
                                    },
                                );
                                draw_text(ui.pixmap, ui.font, "Instagram  @gradient.ue", 13.0, ig_card.x + 14.0, ig_card.y + 24.0, ig_card.x + ig_card.w - 12.0, [242, 245, 252]);
                                draw_text(ui.pixmap, ui.font, "instagram.com/gradient.ue", 10.5, ig_card.x + 14.0, ig_card.y + 42.0, ig_card.x + ig_card.w - 12.0, [249, 168, 212]);
                                draw_text(ui.pixmap, ui.font, "Open Instagram Profile  ->", 10.5, ig_card.x + 14.0, ig_card.y + 58.0, ig_card.x + ig_card.w - 12.0, [172, 180, 198]);
                                ui.hits.push(HitItem {
                                    rect: ui.to_win(ig_card),
                                    kind: HitKind::Action(ActionKind::OpenUrl(INSTAGRAM_URL)),
                                });
                            }
                            cy += 80.0;

                            ui.section_header(&mut cy, "TERMS & CONDITIONS");
                            let terms_card = RectF { x: 0.0, y: cy, w, h: 164.0 };
                            if ui.is_visible(terms_card.y, terms_card.h) {
                                fill_rounded(ui.pixmap, terms_card, 13.0, Color::from_rgba8(255, 255, 255, 11));
                                stroke_rounded(ui.pixmap, terms_card, 13.0, 1.0, Color::from_rgba8(255, 255, 255, 18));

                                let terms_lines: [(&str, &str, &str); 3] = [
                                    (
                                        "1. Local Privacy & Permissions",
                                        "Reads active Windows media controls, audio endpoints, and toast alerts locally.",
                                        "No analytics, telemetry, or personal data ever leaves your device.",
                                    ),
                                    (
                                        "2. Configuration & Startup",
                                        "Preferences are stored locally in %APPDATA%\\win_island\\config.ini.",
                                        "Enabling Windows startup writes only a standard current-user Run entry.",
                                    ),
                                    (
                                        "3. License & Disclaimer",
                                        "Provided \"as is\" without warranty of any kind by Gradient Labs.",
                                        "All third-party app names and logos belong to their respective owners.",
                                    ),
                                ];
                                let mut ty = cy + 20.0;
                                for (head, l1, l2) in terms_lines {
                                    draw_text(ui.pixmap, ui.font, head, 11.5, 14.0, ty, w - 14.0, [238, 242, 250]);
                                    draw_text(ui.pixmap, ui.font, l1, 10.5, 14.0, ty + 15.0, w - 14.0, [156, 162, 178]);
                                    draw_text(ui.pixmap, ui.font, l2, 10.5, 14.0, ty + 29.0, w - 14.0, [156, 162, 178]);
                                    ty += 49.0;
                                }
                            }
                            cy += 174.0;

                            let sign_card = RectF { x: 0.0, y: cy, w, h: 32.0 };
                            if ui.is_visible(sign_card.y, sign_card.h) {
                                fill_rounded(ui.pixmap, sign_card, 10.0, Color::from_rgba8(255, 255, 255, 8));
                                let sig_txt = format!("Signed  ·  Win Island v{APP_VERSION}  ·  by Gradient Labs.");
                                let sw = measure_text_width(ui.font, &sig_txt, 11.0);
                                draw_text(
                                    ui.pixmap,
                                    ui.font,
                                    &sig_txt,
                                    11.0,
                                    (w - sw) * 0.5,
                                    cy + 20.0,
                                    w - 10.0,
                                    [178, 184, 200],
                                );
                            }
                            cy += 40.0;
                        }
                    }
                }

                let total_content_h = cy + scroll_y - enter_dy;
                content_max_scroll = (total_content_h - content_h as f32 + 10.0).max(0.0);
                scroll_target = scroll_target.clamp(0.0, content_max_scroll);
                scroll_y = scroll_y.clamp(0.0, content_max_scroll);

                pixmap.draw_pixmap(
                    (content_x * scale).round() as i32,
                    (content_y * scale).round() as i32,
                    scroll_pm.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );

                // Clamp & filter hits strictly to visible scroll viewport
                let view_top = content_y;
                let view_bot = content_y + content_h as f32;
                hits.retain_mut(|h| {
                    if h.rect.x >= content_x - 2.0 {
                        let top = h.rect.y.max(view_top);
                        let bot = (h.rect.y + h.rect.h).min(view_bot);
                        if bot - top >= 6.0 {
                            h.rect.y = top;
                            h.rect.h = bot - top;
                            true
                        } else {
                            false
                        }
                    } else {
                        true
                    }
                });

                // Scrollbar indicator
                if content_max_scroll > 0.5 {
                    let sb_x = content_x + content_w as f32 - 5.0;
                    let thumb_h = (content_h as f32 * (content_h as f32 / (content_h as f32 + content_max_scroll))).max(28.0);
                    let frac = scroll_y / content_max_scroll;
                    let thumb_y = content_y + frac * (content_h as f32 - thumb_h);
                    fill_rounded(
                        &mut pixmap,
                        RectF { x: sb_x, y: thumb_y, w: 4.0, h: thumb_h },
                        2.0,
                        Color::from_rgba8(255, 255, 255, 78),
                    );
                }
            } else {
                // WELCOME MODE
                let mode_btn = RectF { x: CARD_X + CARD_W - 214.0, y: CARD_Y + 12.0, w: 132.0, h: 26.0 };
                let mh = mode_btn.contains(lx, ly);
                fill_rounded(&mut pixmap, mode_btn, 9.0, Color::from_rgba8(ac[0], ac[1], ac[2], if mh { 72 } else { 42 }));
                draw_text(&mut pixmap, &font, "Full Control Panel", 11.5, mode_btn.x + 17.0, mode_btn.y + 17.0, mode_btn.x + mode_btn.w - 8.0, [240, 245, 255]);
                hits.push(HitItem { rect: mode_btn, kind: HitKind::Action(ActionKind::SwitchToSettings) });

                // Step pills
                let step_titles = ["1. Welcome", "2. Quick Setup", "3. Controls Tour"];
                for (i, st) in step_titles.iter().enumerate() {
                    let sr = RectF { x: CARD_X + 26.0 + i as f32 * 156.0, y: CARD_Y + 62.0, w: 146.0, h: 30.0 };
                    let active = i as u8 == welcome_step;
                    let hov = sr.contains(lx, ly);
                    fill_rounded(
                        &mut pixmap,
                        sr,
                        15.0,
                        if active {
                            Color::from_rgba8(ac[0], ac[1], ac[2], 62)
                        } else if hov {
                            Color::from_rgba8(255, 255, 255, 24)
                        } else {
                            Color::from_rgba8(255, 255, 255, 12)
                        },
                    );
                    if active {
                        stroke_rounded(&mut pixmap, sr, 15.0, 1.1, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 165));
                    }
                    let tw = measure_text_width(&font, st, 12.0);
                    draw_text(
                        &mut pixmap,
                        &font,
                        st,
                        12.0,
                        sr.x + (sr.w - tw) * 0.5,
                        sr.y + 19.5,
                        sr.x + sr.w - 6.0,
                        if active { [248, 250, 255] } else { [170, 176, 194] },
                    );
                    hits.push(HitItem { rect: sr, kind: HitKind::Action(ActionKind::WelcomeStep(i as u8)) });
                }

                let body_x = CARD_X + 26.0;
                let body_w = CARD_W - 52.0;

                if welcome_step == 0 {
                    // Hero animated preview card
                    let hero = RectF { x: body_x, y: CARD_Y + 106.0, w: body_w, h: 256.0 };
                    fill_rounded(&mut pixmap, hero, 18.0, Color::from_rgba8(255, 255, 255, 10));
                    stroke_rounded(&mut pixmap, hero, 18.0, 1.0, Color::from_rgba8(255, 255, 255, 24));

                    // Animated preview Dynamic Island pill
                    let preview_pill = RectF { x: hero.x + (hero.w - 300.0) * 0.5, y: hero.y + 24.0, w: 300.0, h: 72.0 };
                    fill_rounded(&mut pixmap, preview_pill, 24.0, Color::from_rgba8(12, 14, 22, 242));
                    stroke_rounded(&mut pixmap, preview_pill, 24.0, 1.3, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 160));
                    fill_rounded(&mut pixmap, RectF { x: preview_pill.x + 14.0, y: preview_pill.y + 14.0, w: 34.0, h: 34.0 }, 9.0, Color::from_rgba8(ac[0], ac[1], ac[2], 165));
                    draw_text(&mut pixmap, &font, "Win Island — Luminous", 13.0, preview_pill.x + 58.0, preview_pill.y + 28.0, preview_pill.x + 250.0, [244, 246, 252]);
                    draw_text(&mut pixmap, &font, "Live Media • Audio • Alerts", 10.5, preview_pill.x + 58.0, preview_pill.y + 44.0, preview_pill.x + 250.0, [166, 172, 190]);
                    for b in 0..4 {
                        let bh = 6.0 + ((elapsed * 5.0 + b as f32 * 0.9).sin() * 0.5 + 0.5) * 14.0;
                        fill_rounded(
                            &mut pixmap,
                            RectF { x: preview_pill.x + 266.0 + b as f32 * 5.0, y: preview_pill.y + 30.0 - bh * 0.5, w: 3.0, h: bh },
                            1.5,
                            Color::from_rgba8(ac_pale[0], ac_pale[1], ac_pale[2], 245),
                        );
                    }
                    // Animated mini comet timeline inside preview
                    let pt_x = preview_pill.x + 16.0;
                    let pt_w = preview_pill.w - 32.0;
                    let pt_y = preview_pill.y + 58.0;
                    fill_rounded(&mut pixmap, RectF { x: pt_x, y: pt_y, w: pt_w, h: 4.0 }, 2.0, Color::from_rgba8(255, 255, 255, 34));
                    let pf = 0.25 + ((elapsed * 0.35).sin() * 0.5 + 0.5) * 0.65;
                    fill_rounded(&mut pixmap, RectF { x: pt_x, y: pt_y, w: pt_w * pf, h: 4.0 }, 2.0, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 245));
                    fill_rounded(&mut pixmap, RectF { x: pt_x + pt_w * pf - 5.0, y: pt_y - 1.0, w: 8.0, h: 6.0 }, 3.0, Color::from_rgba8(255, 255, 255, 255));

                    let heading = "Meet Your Windows Dynamic Island";
                    let hw = measure_text_width(&font, heading, 21.0);
                    draw_text(&mut pixmap, &font, heading, 21.0, hero.x + (hero.w - hw) * 0.5, hero.y + 144.0, hero.x + hero.w - 20.0, [246, 248, 255]);
                    let sub1 = "Floating glass pill at the top of your screen for media playback, live Windows";
                    let sw1 = measure_text_width(&font, sub1, 13.0);
                    draw_text(&mut pixmap, &font, sub1, 13.0, hero.x + (hero.w - sw1) * 0.5, hero.y + 174.0, hero.x + hero.w - 20.0, [172, 178, 196]);
                    let sub2 = "notifications, sound output switching, and interactive volume scrubbing.";
                    let sw2 = measure_text_width(&font, sub2, 13.0);
                    draw_text(&mut pixmap, &font, sub2, 13.0, hero.x + (hero.w - sw2) * 0.5, hero.y + 194.0, hero.x + hero.w - 20.0, [172, 178, 196]);

                    // Feature capability badges
                    let badges = [
                        ("Media Engine", "Multi-tab playback & seek", [74, 222, 128]),
                        ("Audio Control", "Device switch & wheel vol", [96, 165, 250]),
                        ("Smart Alerts", "Live banners & side bubble", [251, 191, 36]),
                    ];
                    let bw = (body_w - 24.0) / 3.0;
                    for (i, (bt, bs, bcol)) in badges.iter().enumerate() {
                        let br = RectF { x: body_x + i as f32 * (bw + 12.0), y: CARD_Y + 376.0, w: bw, h: 98.0 };
                        fill_rounded(&mut pixmap, br, 15.0, Color::from_rgba8(255, 255, 255, 12));
                        stroke_rounded(&mut pixmap, br, 15.0, 1.0, Color::from_rgba8(255, 255, 255, 20));
                        fill_rounded(&mut pixmap, RectF { x: br.x + 14.0, y: br.y + 16.0, w: 10.0, h: 10.0 }, 5.0, Color::from_rgba8(bcol[0], bcol[1], bcol[2], 245));
                        draw_text(&mut pixmap, &font, bt, 14.0, br.x + 30.0, br.y + 26.0, br.x + br.w - 10.0, [242, 245, 252]);
                        draw_text(&mut pixmap, &font, bs, 11.5, br.x + 14.0, br.y + 52.0, br.x + br.w - 12.0, [160, 166, 184]);
                        draw_text(&mut pixmap, &font, "Ready", 11.0, br.x + 14.0, br.y + 78.0, br.x + br.w - 12.0, *bcol);
                    }
                } else if welcome_step == 1 {
                    scroll_pm.fill(Color::TRANSPARENT);
                    let mut qy = 2.0;
                    {
                        let mut qui = UiBuilder {
                            pixmap: &mut scroll_pm,
                            logical_w: content_w as f32,
                            view_h: content_h as f32,
                            font: &font,
                            hits: &mut hits,
                            toggle_anims: &mut toggle_anims,
                            toggle_animating: &mut toggle_animating_now,
                            dt,
                            cursor_x: lx,
                            cursor_y: ly,
                            offset_y: 0.0,
                            view_x: CARD_X + (CARD_W - 556.0) * 0.5,
                            view_y: CARD_Y + 104.0,
                            ac,
                            ac_bright,
                        };
                        qui.toggle_row(
                            &mut qy,
                            "Start Win Island with Windows",
                            "Run automatically in the system tray at login",
                            cfg_snap.start_with_windows,
                            ActionKind::ToggleStartWithWindows,
                        );
                        qui.segmented_monitor(&mut qy, cfg_snap.monitor_target);
                        qui.slider_row(
                            &mut qy,
                            "Top Screen Margin",
                            &format!("{} px", cfg_snap.top_margin),
                            cfg_snap.top_margin as f32,
                            0.0,
                            64.0,
                            1.0,
                            SliderKey::TopMargin,
                            ac,
                        );
                        qui.toggle_row(
                            &mut qy,
                            "Adaptive Album Art Glow",
                            "Match Luminous glow and comet beam to playing track artwork",
                            cfg_snap.adaptive_album_accent,
                            ActionKind::ToggleAdaptiveAccent,
                        );
                        qui.swatches_row(&mut qy, cfg_snap.accent_color, cfg_snap.adaptive_album_accent);
                    }
                    pixmap.draw_pixmap(
                        ((CARD_X + (CARD_W - 556.0) * 0.5) * scale).round() as i32,
                        ((CARD_Y + 104.0) * scale).round() as i32,
                        scroll_pm.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                } else {
                    // Step 2: Interactive Controls Tour
                    let cards = [
                        ("Hover & Click Island", "Move mouse over the top pill to peek; click anywhere on it to expand full media controls."),
                        ("Comet Timeline Scrub", "Click or drag along the glowing progress bar while expanded to jump to any timestamp."),
                        ("Scroll Wheel Volume", "Scroll mouse wheel over the island to adjust Windows volume with a Luminous HUD."),
                        ("Alerts & Output Drawer", "Use bottom-left buttons to switch speakers/headphones or inspect & clear Windows notifications."),
                    ];
                    let cw = (body_w - 14.0) * 0.5;
                    for (i, (ct, cd)) in cards.iter().enumerate() {
                        let col = (i % 2) as f32;
                        let row = (i / 2) as f32;
                        let r = RectF {
                            x: body_x + col * (cw + 14.0),
                            y: CARD_Y + 112.0 + row * 124.0,
                            w: cw,
                            h: 112.0,
                        };
                        fill_rounded(&mut pixmap, r, 15.0, Color::from_rgba8(255, 255, 255, 12));
                        stroke_rounded(&mut pixmap, r, 15.0, 1.0, Color::from_rgba8(255, 255, 255, 22));
                        fill_rounded(&mut pixmap, RectF { x: r.x + 14.0, y: r.y + 16.0, w: 22.0, h: 22.0 }, 11.0, Color::from_rgba8(ac[0], ac[1], ac[2], 65));
                        let num = format!("{}", i + 1);
                        draw_text(&mut pixmap, &font, &num, 11.5, r.x + 21.5, r.y + 31.0, r.x + 36.0, ac_pale);
                        draw_text(&mut pixmap, &font, ct, 14.0, r.x + 44.0, r.y + 32.0, r.x + r.w - 12.0, [244, 246, 252]);

                        // Simple two-line split for clean card text
                        let split_idx = cd.char_indices().filter(|(idx, c)| *c == ' ' && *idx <= 48).last().map(|(i, _)| i).unwrap_or(cd.len());
                        let (l1, l2) = cd.split_at(split_idx);
                        draw_text(&mut pixmap, &font, l1.trim(), 11.5, r.x + 14.0, r.y + 62.0, r.x + r.w - 14.0, [168, 174, 192]);
                        if !l2.trim().is_empty() {
                            draw_text(&mut pixmap, &font, l2.trim(), 11.5, r.x + 14.0, r.y + 82.0, r.x + r.w - 14.0, [168, 174, 192]);
                        }
                    }

                    // Try Live Test Banner button
                    let try_btn = RectF { x: body_x, y: CARD_Y + 372.0, w: body_w, h: 92.0 };
                    let th = try_btn.contains(lx, ly);
                    fill_rounded(&mut pixmap, try_btn, 16.0, Color::from_rgba8(251, 191, 36, if th { 38 } else { 22 }));
                    stroke_rounded(&mut pixmap, try_btn, 16.0, 1.1, Color::from_rgba8(251, 191, 36, if th { 185 } else { 105 }));
                    draw_text(&mut pixmap, &font, "Try a Live Notification Pill Now", 15.0, try_btn.x + 20.0, try_btn.y + 38.0, try_btn.x + try_btn.w - 160.0, [254, 232, 168]);
                    draw_text(&mut pixmap, &font, "Click anywhere in this card to preview the Luminous banner at the top of your screen.", 12.0, try_btn.x + 20.0, try_btn.y + 62.0, try_btn.x + try_btn.w - 160.0, [215, 200, 165]);
                    let pill_cta = RectF { x: try_btn.x + try_btn.w - 148.0, y: try_btn.y + 28.0, w: 128.0, h: 36.0 };
                    fill_rounded(&mut pixmap, pill_cta, 11.0, Color::from_rgba8(251, 191, 36, 75));
                    draw_text(&mut pixmap, &font, "Trigger Banner", 12.5, pill_cta.x + 18.0, pill_cta.y + 22.5, pill_cta.x + pill_cta.w - 6.0, [255, 248, 225]);
                    hits.push(HitItem { rect: try_btn, kind: HitKind::Action(ActionKind::TriggerTestNotif) });
                }

                // Welcome Footer buttons
                let fy = CARD_Y + CARD_H - 58.0;
                if welcome_step > 0 {
                    let back_r = RectF { x: body_x, y: fy, w: 110.0, h: 38.0 };
                    let bh = back_r.contains(lx, ly);
                    fill_rounded(&mut pixmap, back_r, 11.0, Color::from_rgba8(255, 255, 255, if bh { 32 } else { 18 }));
                    stroke_rounded(&mut pixmap, back_r, 11.0, 1.0, Color::from_rgba8(255, 255, 255, 34));
                    draw_text(&mut pixmap, &font, "Back", 12.5, back_r.x + 39.0, back_r.y + 23.0, back_r.x + back_r.w - 8.0, [225, 230, 242]);
                    hits.push(HitItem { rect: back_r, kind: HitKind::Action(ActionKind::WelcomeStep(welcome_step - 1)) });
                }

                let open_cp_r = RectF { x: CARD_X + CARD_W - 310.0, y: fy, w: 146.0, h: 38.0 };
                let ch = open_cp_r.contains(lx, ly);
                fill_rounded(&mut pixmap, open_cp_r, 11.0, Color::from_rgba8(255, 255, 255, if ch { 32 } else { 18 }));
                stroke_rounded(&mut pixmap, open_cp_r, 11.0, 1.0, Color::from_rgba8(255, 255, 255, 38));
                draw_text(&mut pixmap, &font, "Open Control Panel", 12.0, open_cp_r.x + 17.0, open_cp_r.y + 23.0, open_cp_r.x + open_cp_r.w - 6.0, [228, 232, 244]);
                hits.push(HitItem { rect: open_cp_r, kind: HitKind::Action(ActionKind::SwitchToSettings) });

                let next_r = RectF { x: CARD_X + CARD_W - 154.0, y: fy, w: 128.0, h: 38.0 };
                let nh = next_r.contains(lx, ly);
                fill_rounded(&mut pixmap, next_r, 11.0, Color::from_rgba8(ac[0], ac[1], ac[2], if nh { 110 } else { 78 }));
                stroke_rounded(&mut pixmap, next_r, 11.0, 1.2, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 210));
                let next_lbl = if welcome_step < 2 { "Next" } else { "Finish Setup" };
                let nw = measure_text_width(&font, next_lbl, 13.0);
                draw_text(&mut pixmap, &font, next_lbl, 13.0, next_r.x + (next_r.w - nw) * 0.5, next_r.y + 23.5, next_r.x + next_r.w - 8.0, [248, 252, 255]);
                let next_act = if welcome_step < 2 {
                    ActionKind::WelcomeStep(welcome_step + 1)
                } else {
                    ActionKind::FinishWelcome
                };
                hits.push(HitItem { rect: next_r, kind: HitKind::Action(next_act) });
            }
            prev_toggle_animating = toggle_animating_now;
            if toggle_animating_now {
                active_animating = true;
            }
            } else {
                prev_toggle_animating = false;
            }

            if let Some((cx, cy)) = clicked_pos {
                force_redraw = true;
                if close_btn.contains(cx, cy) {
                    if mode == PanelMode::Welcome {
                        if let Ok(mut cfg) = config.lock() {
                            cfg.welcome_completed = true;
                            cfg.save();
                            config_dirty = false;
                        }
                    }
                    break 'panel_loop;
                } else if min_btn.contains(cx, cy) {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                } else {
                    let mut handled = false;
                    if mode == PanelMode::Settings {
                        for (tr, target_tab) in &tab_rects {
                            if tr.contains(cx, cy) {
                                if tab != *target_tab {
                                    tab = *target_tab;
                                    scroll_y = 0.0;
                                    scroll_target = 0.0;
                                    content_max_scroll = 0.0;
                                    content_enter = 0.0;
                                }
                                ripples.push(PanelRipple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 140.0, rgb: ac });
                                handled = true;
                                break;
                            }
                        }
                    }

                    if !handled {
                        for item in hits.iter().rev() {
                            if item.rect.contains(cx, cy) {
                                match item.kind {
                                    HitKind::Slider { key, min, max, step, track_x, track_w } => {
                                        let frac = ((cx - track_x) / track_w).clamp(0.0, 1.0);
                                        let mut v = min + frac * (max - min);
                                        if step > 0.0 {
                                            v = (v / step).round() * step;
                                        }
                                        v = v.clamp(min, max);
                                        if let Ok(mut cfg) = config.lock() {
                                            apply_slider(&mut cfg, key, v);
                                        }
                                        config_dirty = true;
                                        last_config_edit = now;
                                        dragging_slider = Some((key, min, max, step, track_x, track_w));
                                        let _ = SetCapture(hwnd);
                                    }
                                    HitKind::Action(kind) => {
                                        let prev_mode = mode;
                                        let prev_step = welcome_step;
                                        if matches!(kind, ActionKind::TriggerTestNotif) {
                                            test_notif_flash = 1.4;
                                        }
                                        ripples.push(PanelRipple { x: cx, y: cy, age: 0.0, duration: 0.48, max_r: 165.0, rgb: ac });
                                        let mut should_close = false;
                                        if let Ok(mut cfg) = config.lock() {
                                            apply_action(
                                                &mut cfg,
                                                kind,
                                                &mut mode,
                                                &mut welcome_step,
                                                &mut scroll_y,
                                                &test_notif_flag,
                                                &quit_app_flag,
                                                &mut should_close,
                                            );
                                        }
                                        config_dirty = false;
                                        if mode != prev_mode || welcome_step != prev_step {
                                            content_enter = 0.0;
                                            scroll_target = 0.0;
                                            content_max_scroll = 0.0;
                                        }
                                        if should_close {
                                            break 'panel_loop;
                                        }
                                    }
                                }
                                handled = true;
                                break;
                            }
                        }
                    }

                    if !handled && titlebar_rect.contains(cx, cy) {
                        dragging_win = Some((cur.x, cur.y, win_x, win_y));
                        let _ = SetCapture(hwnd);
                    }
                }
            }

            if should_render {
                copy_rgba_to_bgra(pixmap.data(), dib_slice);

                let open_ease = 1.0 - (1.0 - open_anim) * (1.0 - open_anim) * (1.0 - open_anim);
                let win_alpha = (255.0 * open_ease).round().clamp(16.0, 255.0) as u8;
                let pt_dst = POINT { x: win_x, y: win_y };
                let size_wnd = SIZE { cx: phys_w, cy: phys_h };
                let pt_src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: win_alpha,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };

                UpdateLayeredWindow(
                    hwnd,
                    Some(screen_dc),
                    Some(&pt_dst),
                    Some(&size_wnd),
                    Some(mem_dc),
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )?;
                if first_present {
                    first_present = false;
                    bring_panel_to_front(hwnd);
                }
            }

            if should_render || force_redraw || active_animating || dragging_win.is_some() {
                let _ = DwmFlush();
            } else {
                let wait_ms = if mode == PanelMode::Settings { 45 } else { 16 };
                let _ = MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }

        if config_dirty {
            if let Ok(mut cfg) = config.lock() {
                cfg.save();
            }
        }

        let _ = ReleaseCapture();
        let _ = DestroyWindow(hwnd);
        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }

    Ok(())
}
