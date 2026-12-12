#![windows_subsystem = "windows"]

mod audio;
mod config;
mod icons;
mod media;
mod notifications;
mod panel;
mod ui_draw;

use audio::{start_audio_worker, AudioCmd, AudioState};
use config::{IslandConfig, MonitorTarget};
use fontdue::{Font, FontSettings};
use media::{start_media_worker, MediaCmd, MediaState, THUMB_SIZE};
use notifications::{start_notification_worker, AppNotification, NotifCmd, NotifState};
use panel::{open_panel, request_close_panel, PanelMode};
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder,
    Pattern, Pixmap, PixmapPaint, PixmapRef, Point as SkiaPoint, RadialGradient, Shader,
    SpreadMode, Stroke, Transform,
};
use ui_draw::{
    copy_rgba_to_bgra, draw_text, draw_text_marquee, measure_text_width, mix_white, rounded_rect,
    set_ui_scale, stroke_rounded, ui_transform, RectF,
};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, SIZE,
    WPARAM,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, SetCurrentProcessExplicitAppUserModelID, Shell_NotifyIconW,
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DispatchMessageW, FindWindowW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindowLongW, GetWindowRect, LoadCursorW, LoadIconW, PeekMessageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowLongW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, TrackPopupMenu, TranslateMessage,
    UpdateLayeredWindow, GWL_EXSTYLE, HICON, HWND_TOPMOST, ICONINFO, IDC_ARROW, IDI_APPLICATION,
    MF_SEPARATOR, MF_STRING, MSG, PM_REMOVE, SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, ULW_ALPHA, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEWHEEL, WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE,
    WM_USER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const WM_TRAY: u32 = WM_USER + 1;
const WM_OPEN_SETTINGS: u32 = WM_USER + 2;
const WM_OPEN_WELCOME: u32 = WM_USER + 3;
static TRAY_ACTION: AtomicU8 = AtomicU8::new(0);
static IPC_ACTION: AtomicU8 = AtomicU8::new(0);
static LAYOUT_DIRTY: AtomicBool = AtomicBool::new(false);
const MENU_TOGGLE_EXPAND: i32 = 1001;
const MENU_AUDIO_OUTPUT: i32 = 1002;
const MENU_NOTIFICATIONS: i32 = 1003;
const MENU_SETTINGS: i32 = 1005;
const MENU_WELCOME: i32 = 1006;
const MENU_EXIT: i32 = 1004;

const CANVAS_W: i32 = 520;
const CANVAS_H: i32 = 404;
const NOTIF_CARD_H: f32 = 56.0;
const NOTIF_CARD_GAP: f32 = 8.0;
const NOTIF_VIEW_MAX_H: f32 = 184.0;
const NOTIF_CARD_PM_H: f32 = 76.0;

struct Spring {
    val: f32,
    vel: f32,
    target: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    fn new(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self { val: initial, vel: 0.0, target: initial, stiffness, damping }
    }

    fn step(&mut self, dt: f32, speed: f32) {
        let dt = (dt * speed.clamp(0.5, 2.0)).min(0.06);
        let force = (self.target - self.val) * self.stiffness;
        self.vel = (self.vel + force * dt) * (-self.damping * dt).exp();
        self.val += self.vel * dt;
    }
}

struct Ripple {
    x: f32,
    y: f32,
    age: f32,
    duration: f32,
    max_r: f32,
    rgb: [u8; 3],
}

struct NotifDragState {
    start_y: f32,
    last_y: f32,
    vel_y: f32,
    moved: bool,
    id: u32,
    aumid: String,
    app_name: String,
}

#[derive(Clone, Copy)]
struct NotifCardSlot {
    idx: usize,
    card_x: f32,
    card_y: f32,
    card_w: f32,
    w_scale: f32,
    alpha: f32,
    depth: f32,
    is_tucked_bottom: bool,
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn compute_notif_deck_layout(
    count: usize,
    px: f32,
    card_w_full: f32,
    cards_top: f32,
    scroll_y: f32,
    n_prog: f32,
) -> Vec<NotifCardSlot> {
    let stride = NOTIF_CARD_H + NOTIF_CARD_GAP;
    let slot2_top = cards_top + 2.0 * stride;
    let center_x = px + card_w_full * 0.5;
    let mut slots = Vec::with_capacity(count.min(8));

    for i in 0..count {
        let raw_y = cards_top + i as f32 * stride - scroll_y;
        let (mut render_y, w_scale, mut alpha, depth, is_tucked_bottom) = if raw_y < cards_top {
            let above = cards_top - raw_y;
            if above >= 56.0 {
                continue;
            }
            let s = smoothstep01(above / 56.0);
            (
                cards_top - 6.0 * s,
                1.0 - 0.10 * s,
                1.0 - s,
                50.0 - above,
                false,
            )
        } else if raw_y <= slot2_top {
            (raw_y, 1.0, 1.0, 100.0, false)
        } else {
            let over = raw_y - slot2_top;
            let stack_t = over / stride;
            if stack_t >= 2.55 {
                continue;
            }
            let (off_y, ws, al, tucked) = if stack_t <= 1.0 {
                let s = smoothstep01(stack_t);
                (10.0 * s, 1.0 - 0.07 * s, 1.0 - 0.22 * s, stack_t > 0.28)
            } else if stack_t <= 2.0 {
                let s = smoothstep01(stack_t - 1.0);
                (10.0 + 7.0 * s, 0.93 - 0.07 * s, 0.78 - 0.34 * s, true)
            } else {
                let s = smoothstep01((stack_t - 2.0) / 0.55);
                (17.0 + 5.0 * s, 0.86 - 0.05 * s, 0.44 * (1.0 - s), true)
            };
            (slot2_top + off_y, ws, al, 60.0 - stack_t * 20.0, tucked)
        };

        let cascade = (1.0 - n_prog) * -(12.0 + (i.min(3) as f32) * 8.0);
        render_y += cascade;
        alpha *= n_prog;
        if alpha <= 0.02 {
            continue;
        }
        let cw = card_w_full * w_scale;
        slots.push(NotifCardSlot {
            idx: i,
            card_x: center_x - cw * 0.5,
            card_y: render_y,
            card_w: cw,
            w_scale,
            alpha,
            depth,
            is_tucked_bottom,
        });
    }

    slots.sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap_or(std::cmp::Ordering::Equal));
    slots
}

#[allow(clippy::too_many_arguments)]
fn draw_single_notif_card(
    target: &mut Pixmap,
    font: &Font,
    item: &AppNotification,
    card_x: f32,
    card_y: f32,
    card_w: f32,
    card_r: f32,
    glass_mul: f32,
    card_hovered: bool,
    close_hovered: bool,
) {
    if let Some(sh) = rounded_rect(card_x - 1.0, card_y + 1.5, card_w + 2.0, NOTIF_CARD_H + 1.5, card_r + 1.0) {
        let sh_p = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(3, 5, 11, 78)),
            anti_alias: true,
            ..Default::default()
        };
        target.fill_path(&sh, &sh_p, FillRule::Winding, ui_transform(), None);
    }

    if let Some(cp) = rounded_rect(card_x, card_y, card_w, NOTIF_CARD_H, card_r) {
        let _ = glass_mul;
        let top_a = 255u8;
        let bot_a = 255u8;
        let sh = LinearGradient::new(
            SkiaPoint::from_xy(card_x, card_y),
            SkiaPoint::from_xy(card_x, card_y + NOTIF_CARD_H),
            vec![
                GradientStop::new(0.0, Color::from_rgba8(if card_hovered { 30 } else { 22 }, if card_hovered { 34 } else { 26 }, if card_hovered { 48 } else { 38 }, top_a)),
                GradientStop::new(1.0, Color::from_rgba8(if card_hovered { 18 } else { 13 }, if card_hovered { 21 } else { 15 }, if card_hovered { 32 } else { 23 }, bot_a)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(16, 19, 29, top_a)));
        let card_paint = Paint { shader: sh, anti_alias: true, ..Default::default() };
        target.fill_path(&cp, &card_paint, FillRule::Winding, ui_transform(), None);

        let rim_paint = Paint {
            shader: Shader::SolidColor(if card_hovered {
                Color::from_rgba8(251, 191, 36, 132)
            } else {
                Color::from_rgba8(255, 255, 255, 46)
            }),
            anti_alias: true,
            ..Default::default()
        };
        target.stroke_path(
            &cp,
            &rim_paint,
            &Stroke { width: 1.05, ..Default::default() },
            ui_transform(),
            None,
        );
    }

    icons::draw_notif_app_icon(
        target,
        &item.app_name,
        card_x + 23.0,
        card_y + NOTIF_CARD_H * 0.5,
        28.0,
    );

    let close_r = RectF {
        x: card_x + card_w - 30.0,
        y: card_y + 18.0,
        w: 20.0,
        h: 20.0,
    };
    if let Some(clp) = rounded_rect(close_r.x, close_r.y, close_r.w, close_r.h, 10.0) {
        let clp_paint = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, if close_hovered { 48 } else { 20 })),
            anti_alias: true,
            ..Default::default()
        };
        target.fill_path(&clp, &clp_paint, FillRule::Winding, ui_transform(), None);
    }
    icons::draw_close_icon(
        target,
        close_r.x + close_r.w * 0.5,
        close_r.y + close_r.h * 0.5,
        8.0,
        [215, 220, 232, 230],
    );

    let heading = if !item.title.is_empty() { item.title.as_str() } else { item.app_name.as_str() };
    draw_text(
        target,
        font,
        heading,
        12.5,
        card_x + 44.0,
        card_y + 22.0,
        close_r.x - 10.0,
        [244, 246, 252],
    );

    let sub = if !item.body.is_empty() {
        format!("{} · {}", item.app_name, item.body)
    } else {
        item.app_name.clone()
    };
    draw_text(
        target,
        font,
        &sub,
        10.5,
        card_x + 44.0,
        card_y + 40.0,
        close_r.x - 10.0,
        [164, 168, 182],
    );
}

fn draw_album_art(
    pixmap: &mut Pixmap,
    rgba: &[u8],
    x: f32,
    y: f32,
    size: f32,
    radius: f32,
) {
    let Some(pm_ref) = PixmapRef::from_bytes(rgba, THUMB_SIZE, THUMB_SIZE) else {
        return;
    };
    let Some(art_path) = rounded_rect(x, y, size, size, radius) else {
        return;
    };
    let scale = size / THUMB_SIZE as f32;
    let art_paint = Paint {
        shader: Pattern::new(
            pm_ref,
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            1.0,
            Transform::from_scale(scale, scale).post_translate(x, y),
        ),
        anti_alias: true,
        ..Default::default()
    };
    pixmap.fill_path(&art_path, &art_paint, FillRule::Winding, ui_transform(), None);
    let rim = Paint {
        shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 48)),
        anti_alias: true,
        ..Default::default()
    };
    pixmap.stroke_path(
        &art_path,
        &rim,
        &Stroke { width: 1.0, ..Default::default() },
        ui_transform(),
        None,
    );
}

fn hanging_notch(x: f32, y: f32, w: f32, h: f32, r: f32, ear_r: f32) -> (Option<Path>, Option<Path>) {
    let r = r.min(w * 0.5).min((h - ear_r).max(4.0));
    let ear_r = ear_r.min(h * 0.4);

    let build = |close: bool| {
        let mut pb = PathBuilder::new();
        pb.move_to(x - ear_r, y);
        pb.quad_to(x, y, x, y + ear_r);
        pb.line_to(x, y + h - r);
        pb.quad_to(x, y + h, x + r, y + h);
        pb.line_to(x + w - r, y + h);
        pb.quad_to(x + w, y + h, x + w, y + h - r);
        pb.line_to(x + w, y + ear_r);
        pb.quad_to(x + w, y, x + w + ear_r, y);
        if close {
            pb.close();
        }
        pb.finish()
    };

    (build(true), build(false))
}

fn format_time(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn draw_play_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, paint: &Paint) {
    let half_h = size * 0.5;
    let half_w = size * 0.44;
    let ox = cx + size * 0.06;
    let mut pb = PathBuilder::new();
    pb.move_to(ox - half_w, cy - half_h);
    pb.line_to(ox + half_w, cy);
    pb.line_to(ox - half_w, cy + half_h);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.fill_path(&p, paint, FillRule::Winding, ui_transform(), None);
    }
}

fn draw_pause_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, paint: &Paint) {
    let bar_w = (size * 0.28).max(2.5);
    let bar_h = size;
    let gap = size * 0.24;
    let top = cy - bar_h * 0.5;
    if let Some(left) = rounded_rect(cx - gap * 0.5 - bar_w, top, bar_w, bar_h, bar_w * 0.4) {
        pixmap.fill_path(&left, paint, FillRule::Winding, ui_transform(), None);
    }
    if let Some(right) = rounded_rect(cx + gap * 0.5, top, bar_w, bar_h, bar_w * 0.4) {
        pixmap.fill_path(&right, paint, FillRule::Winding, ui_transform(), None);
    }
}

fn draw_prev_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, paint: &Paint) {
    let bar_w = (size * 0.18).max(2.0);
    let bar_h = size * 0.92;
    let tri_w = size * 0.58;
    let half_h = size * 0.46;
    let total_w = bar_w + size * 0.12 + tri_w;
    let left_x = cx - total_w * 0.5;

    if let Some(bar) = rounded_rect(left_x, cy - bar_h * 0.5, bar_w, bar_h, bar_w * 0.4) {
        pixmap.fill_path(&bar, paint, FillRule::Winding, ui_transform(), None);
    }

    let tri_tip_x = left_x + bar_w + size * 0.12;
    let tri_base_x = tri_tip_x + tri_w;
    let mut pb = PathBuilder::new();
    pb.move_to(tri_tip_x, cy);
    pb.line_to(tri_base_x, cy - half_h);
    pb.line_to(tri_base_x, cy + half_h);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.fill_path(&p, paint, FillRule::Winding, ui_transform(), None);
    }
}

fn draw_next_icon(pixmap: &mut Pixmap, cx: f32, cy: f32, size: f32, paint: &Paint) {
    let bar_w = (size * 0.18).max(2.0);
    let bar_h = size * 0.92;
    let tri_w = size * 0.58;
    let half_h = size * 0.46;
    let total_w = tri_w + size * 0.12 + bar_w;
    let left_x = cx - total_w * 0.5;

    let mut pb = PathBuilder::new();
    pb.move_to(left_x, cy - half_h);
    pb.line_to(left_x + tri_w, cy);
    pb.line_to(left_x, cy + half_h);
    pb.close();
    if let Some(p) = pb.finish() {
        pixmap.fill_path(&p, paint, FillRule::Winding, ui_transform(), None);
    }

    let bar_x = left_x + tri_w + size * 0.12;
    if let Some(bar) = rounded_rect(bar_x, cy - bar_h * 0.5, bar_w, bar_h, bar_w * 0.4) {
        pixmap.fill_path(&bar, paint, FillRule::Winding, ui_transform(), None);
    }
}

unsafe fn is_fullscreen_on_island_monitor(island_hwnd: HWND) -> bool {
    if let Ok(state) = SHQueryUserNotificationState() {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE {
            return true;
        }
    }

    let fg = GetForegroundWindow();
    if fg.is_invalid() || fg == island_hwnd {
        return false;
    }

    let mut cls_buf = [0u16; 64];
    let cls_len = GetClassNameW(fg, &mut cls_buf);
    if cls_len > 0 {
        let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }

    let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let island_mon = MonitorFromWindow(island_hwnd, MONITOR_DEFAULTTONEAREST);
    if fg_mon != island_mon {
        return false;
    }

    let mut fg_rect = RECT::default();
    if GetWindowRect(fg, &mut fg_rect).is_err() {
        return false;
    }

    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(fg_mon, &mut mi).as_bool() {
        return false;
    }

    let mon = mi.rcMonitor;
    fg_rect.left <= mon.left
        && fg_rect.top <= mon.top
        && fg_rect.right >= mon.right
        && fg_rect.bottom >= mon.bottom
}

unsafe fn create_tray_icon(screen_dc: windows::Win32::Graphics::Gdi::HDC) -> Option<HICON> {
    let size = 32i32;
    let mut pm = Pixmap::new(size as u32, size as u32)?;
    if let Some(pill) = rounded_rect(2.0, 9.0, 28.0, 14.0, 7.0) {
        let fill = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(18, 22, 32, 255)),
            anti_alias: true,
            ..Default::default()
        };
        pm.fill_path(&pill, &fill, FillRule::Winding, ui_transform(), None);

        let stroke_p = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(147, 197, 253, 210)),
            anti_alias: true,
            ..Default::default()
        };
        pm.stroke_path(&pill, &stroke_p, &Stroke { width: 1.5, ..Default::default() }, ui_transform(), None);
    }
    if let Some(dot) = rounded_rect(6.5, 13.0, 6.0, 6.0, 3.0) {
        let dot_p = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(74, 222, 128, 255)),
            anti_alias: true,
            ..Default::default()
        };
        pm.fill_path(&dot, &dot_p, FillRule::Winding, ui_transform(), None);
    }
    for (i, h) in [(0, 5.0), (1, 8.0), (2, 4.0)] {
        let bx = 17.5 + i as f32 * 3.0;
        let by = 16.0 - h * 0.5;
        if let Some(bar) = rounded_rect(bx, by, 1.8, h, 0.9) {
            let bar_p = Paint {
                shader: Shader::SolidColor(Color::from_rgba8(186, 230, 253, 245)),
                anti_alias: true,
                ..Default::default()
            };
            pm.fill_path(&bar, &bar_p, FillRule::Winding, ui_transform(), None);
        }
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let hbm_color = CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0).ok()?;
    let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (size * size * 4) as usize);
    for (d, s) in dst.chunks_exact_mut(4).zip(pm.data().chunks_exact(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
    let hbm_mask = CreateBitmap(size, size, 1, 1, None);
    let info = ICONINFO {
        fIcon: BOOL(1),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = CreateIconIndirect(&info).ok();
    let _ = DeleteObject(hbm_color.into());
    let _ = DeleteObject(hbm_mask.into());
    hicon
}

unsafe fn show_context_menu(hwnd: HWND, expanded: bool) -> i32 {
    let Ok(menu) = CreatePopupMenu() else {
        return 0;
    };
    let toggle_label = if expanded { w!("Collapse Island") } else { w!("Expand Island") };
    let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_EXPAND as usize, toggle_label);
    let _ = AppendMenuW(menu, MF_STRING, MENU_AUDIO_OUTPUT as usize, w!("Audio Output"));
    let _ = AppendMenuW(menu, MF_STRING, MENU_NOTIFICATIONS as usize, w!("Notifications"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, MENU_SETTINGS as usize, w!("Control Panel..."));
    let _ = AppendMenuW(menu, MF_STRING, MENU_WELCOME as usize, w!("Welcome Guide..."));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT as usize, w!("Exit"));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        None,
        hwnd,
        None,
    );
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    cmd.0
}

unsafe fn compute_island_origin(cfg: &IslandConfig, scale: f32) -> (i32, i32, bool) {
    let phys_w = (CANVAS_W as f32 * scale).round() as i32;
    let offset_x = (cfg.horizontal_offset as f32 * scale).round() as i32;
    let margin_y = (cfg.top_margin as f32 * scale).round() as i32;

    match cfg.monitor_target {
        MonitorTarget::FollowCursor => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let has_top_taskbar = mi.rcWork.top > mi.rcMonitor.top;
                let work_w = mi.rcWork.right - mi.rcWork.left;
                let win_x = mi.rcWork.left + (work_w - phys_w) / 2 + offset_x;
                let win_y = if has_top_taskbar {
                    mi.rcWork.top
                } else {
                    mi.rcMonitor.top + margin_y
                };
                return (win_x, win_y, has_top_taskbar);
            }
        }
        MonitorTarget::Primary => {}
    }

    let mut work_area = RECT::default();
    let _ = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some(&mut work_area as *mut RECT as *mut c_void),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    );
    let has_top_taskbar = work_area.top > 0;
    let work_w = work_area.right - work_area.left;
    let win_x = work_area.left + (work_w - phys_w) / 2 + offset_x;
    let win_y = if has_top_taskbar { work_area.top } else { margin_y };
    (win_x, win_y, has_top_taskbar)
}

unsafe fn alloc_dib(
    mem_dc: HDC,
    phys_w: i32,
    phys_h: i32,
) -> windows::core::Result<(HBITMAP, HGDIOBJ, &'static mut [u8])> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: phys_w,
            biHeight: -phys_h,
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
    let dib_slice = std::slice::from_raw_parts_mut(
        bits_ptr as *mut u8,
        (phys_w * phys_h * 4) as usize,
    );
    Ok((hbmp, old_obj, dib_slice))
}

unsafe extern "system" fn wnd_proc(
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
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            LAYOUT_DIRTY.store(true, Ordering::Relaxed);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_OPEN_SETTINGS => {
            IPC_ACTION.store(1, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_OPEN_WELCOME => {
            IPC_ACTION.store(2, Ordering::Relaxed);
            LRESULT(0)
        }
        WM_TRAY => {
            let ev = (lparam.0 as u32) & 0xFFFF;
            if ev == WM_RBUTTONUP {
                TRAY_ACTION.store(1, Ordering::Relaxed);
            } else if ev == WM_LBUTTONUP {
                TRAY_ACTION.store(2, Ordering::Relaxed);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("WinIsland.App"));
    }

    let args: Vec<String> = std::env::args().collect();
    let arg_settings = args.iter().any(|a| a == "--settings");
    let arg_welcome = args.iter().any(|a| a == "--welcome");
    let arg_no_welcome = args.iter().any(|a| a == "--no-welcome");
    let arg_autostart = args.iter().any(|a| a == "--autostart");

    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\WinIslandSingleInstanceMutex"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(w!("WinDynamicIslandClass"), None) {
                let msg_id = if arg_welcome {
                    WM_OPEN_WELCOME
                } else {
                    WM_OPEN_SETTINGS
                };
                let _ = PostMessageW(Some(existing), msg_id, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
    }

    let font_bytes = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .expect("Could not load C:\\Windows\\Fonts\\segoeui.ttf");
    let font = Font::from_bytes(font_bytes, FontSettings::default()).unwrap();

    let loaded_cfg = IslandConfig::load();
    let open_welcome_on_boot = !arg_no_welcome && (arg_welcome || !loaded_cfg.welcome_completed || loaded_cfg.show_welcome_on_start);
    let config = Arc::new(Mutex::new(loaded_cfg));
    let test_notif_flag = Arc::new(AtomicBool::new(false));
    let quit_app_flag = Arc::new(AtomicBool::new(false));

    let media_state = Arc::new(Mutex::new(MediaState::default()));
    let media_tx = start_media_worker(Arc::clone(&media_state));
    let audio_state = Arc::new(Mutex::new(AudioState::default()));
    let audio_tx = start_audio_worker(Arc::clone(&audio_state));
    let notif_state = Arc::new(Mutex::new(NotifState::default()));
    let notif_tx = start_notification_worker(Arc::clone(&notif_state));

    if arg_settings {
        open_panel(
            PanelMode::Settings,
            Arc::clone(&config),
            Arc::clone(&test_notif_flag),
            Arc::clone(&quit_app_flag),
        );
    } else if open_welcome_on_boot {
        open_panel(
            PanelMode::Welcome,
            Arc::clone(&config),
            Arc::clone(&test_notif_flag),
            Arc::clone(&quit_app_flag),
        );
    } else if !arg_autostart && !arg_no_welcome {
        open_panel(
            PanelMode::Settings,
            Arc::clone(&config),
            Arc::clone(&test_notif_flag),
            Arc::clone(&quit_app_flag),
        );
    }

    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("WinDynamicIslandClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let initial_cfg = config.lock().map(|g| g.clone()).unwrap_or_default();
        let mut scale = (GetDpiForSystem().max(96) as f32) / 96.0;
        let mut phys_w = (CANVAS_W as f32 * scale).round() as i32;
        let mut phys_h = (CANVAS_H as f32 * scale).round() as i32;
        let (mut win_x, mut win_y, mut has_top_taskbar) = compute_island_origin(&initial_cfg, scale);
        let mut prev_cfg = initial_cfg;

        let base_ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(
            base_ex_style | WS_EX_TRANSPARENT,
            class_name,
            w!("Dynamic Island"),
            WS_POPUP,
            win_x,
            win_y,
            phys_w,
            phys_h,
            None,
            None,
            Some(hinstance.into()),
            None,
        )?;
        let actual_dpi = GetDpiForWindow(hwnd);
        if actual_dpi >= 96 {
            scale = actual_dpi as f32 / 96.0;
            phys_w = (CANVAS_W as f32 * scale).round() as i32;
            phys_h = (CANVAS_H as f32 * scale).round() as i32;
            let (nx, ny, nt) = compute_island_origin(&prev_cfg, scale);
            win_x = nx;
            win_y = ny;
            has_top_taskbar = nt;
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                win_x,
                win_y,
                phys_w,
                phys_h,
                SWP_NOACTIVATE,
            );
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));

        let embedded_icon = LoadIconW(Some(hinstance.into()), PCWSTR(1 as *const u16)).ok();
        let custom_icon = if embedded_icon.is_none() {
            set_ui_scale(1.0);
            create_tray_icon(screen_dc)
        } else {
            None
        };
        set_ui_scale(scale);

        let tray_hicon = embedded_icon
            .or(custom_icon)
            .or_else(|| LoadIconW(None, IDI_APPLICATION).ok())
            .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: tray_hicon,
            ..Default::default()
        };
        let tip: Vec<u16> = "win_island".encode_utf16().collect();
        let n = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..n].copy_from_slice(&tip[..n]);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        let (mut hbmp, old_obj, mut dib_slice) = alloc_dib(mem_dc, phys_w, phys_h)?;
        let mut pixmap = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();
        let mut pill_mask = Mask::new(phys_w as u32, phys_h as u32).unwrap();
        let mut notif_card_pm = Pixmap::new(
            phys_w as u32,
            (NOTIF_CARD_PM_H * scale).round() as u32,
        )
        .unwrap();
        let mut width_s = Spring::new(170.0, 260.0, 22.0);
        let mut height_s = Spring::new(34.0, 260.0, 22.0);
        let mut radius_s = Spring::new(17.0, 260.0, 22.0);
        let mut press_s = Spring::new(0.0, 460.0, 24.0);
        let mut glow_s = Spring::new(0.0, 210.0, 22.0);
        let mut bubble_s = Spring::new(0.0, 280.0, 22.0);
        let mut notifs_s = Spring::new(0.0, 300.0, 23.0);
        let mut light_x = CANVAS_W as f32 * 0.5;
        let mut light_y = 20.0f32;
        let mut ripples: Vec<Ripple> = Vec::new();

        let mut expanded = false;
        let mut output_open = false;
        let mut notifs_open = false;
        let mut output_scroll: usize = 0;
        let mut notif_scroll_y: f32 = 0.0;
        let mut notif_scroll_target: f32 = 0.0;
        let mut notif_drag: Option<NotifDragState> = None;
        let mut last_alert_seq: u64 = 0;
        let mut banner_timer: f32 = 0.0;
        let mut volume_hud_timer: f32 = 0.0;
        let mut leave_timer: f32 = 0.0;
        let mut banner_notif: Option<AppNotification> = None;
        let mut viewed_ids: HashSet<u32> = HashSet::new();
        let mut scrubbing: Option<f32> = None;
        let mut vol_scrubbing: Option<f32> = None;
        let mut marquee_t = 0.0f32;
        let mut last_marquee_title = String::new();
        let mut last_marquee_expanded = false;
        let mut interp_key = (String::new(), String::new(), String::new());
        let mut interp_pos_f = 0.0f64;
        let mut last_polled_pos: u64 = 0;
        let mut last_polled_prog: f32 = 0.0;
        let mut accent_f = [
            prev_cfg.accent_color[0] as f32,
            prev_cfg.accent_color[1] as f32,
            prev_cfg.accent_color[2] as f32,
        ];
        let mut click_through = true;
        let mut hidden_for_fs = false;
        let mut hidden_for_idle = false;
        let mut fs_check_timer = 0.0f32;
        let mut workarea_timer = 0.0f32;
        let mut last_time = Instant::now();
        let start_time = last_time;
        let mut msg = MSG::default();

        'main_loop: loop {
            let mut clicked_pos: Option<(f32, f32)> = None;
            let mut mouse_up = false;
            let mut wheel_delta = 0.0f32;
            let mut open_menu = false;
            let mut tray_toggle = false;
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_LBUTTONDOWN {
                    let lx = (msg.lParam.0 as i32 & 0xFFFF) as i16 as f32 / scale;
                    let ly = ((msg.lParam.0 as i32 >> 16) & 0xFFFF) as i16 as f32 / scale;
                    clicked_pos = Some((lx, ly));
                } else if msg.message == WM_LBUTTONUP {
                    mouse_up = true;
                } else if msg.message == WM_RBUTTONUP {
                    open_menu = true;
                } else if msg.message == WM_MOUSEWHEEL {
                    let raw_delta = ((msg.wParam.0 >> 16) as u16) as i16;
                    wheel_delta += raw_delta as f32 / 120.0;
                }
                if msg.message == WM_QUIT {
                    break 'main_loop;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if quit_app_flag.load(Ordering::Relaxed) {
                break 'main_loop;
            }

            let cfg = config.lock().map(|g| g.clone()).unwrap_or_default();
            if cfg != prev_cfg {
                if cfg.monitor_target != prev_cfg.monitor_target
                    || cfg.top_margin != prev_cfg.top_margin
                    || cfg.horizontal_offset != prev_cfg.horizontal_offset
                {
                    LAYOUT_DIRTY.store(true, Ordering::Relaxed);
                }
                if !cfg.enable_notifications {
                    notifs_open = false;
                    banner_timer = 0.0;
                    banner_notif = None;
                }
                if !cfg.show_audio_output_btn {
                    output_open = false;
                }
                prev_cfg = cfg.clone();
            }

            match IPC_ACTION.swap(0, Ordering::Relaxed) {
                1 => open_panel(
                    PanelMode::Settings,
                    Arc::clone(&config),
                    Arc::clone(&test_notif_flag),
                    Arc::clone(&quit_app_flag),
                ),
                2 => open_panel(
                    PanelMode::Welcome,
                    Arc::clone(&config),
                    Arc::clone(&test_notif_flag),
                    Arc::clone(&quit_app_flag),
                ),
                _ => {}
            }

            match TRAY_ACTION.swap(0, Ordering::Relaxed) {
                1 => open_menu = true,
                2 => tray_toggle = true,
                _ => {}
            }

            if tray_toggle {
                expanded = !expanded;
                if !expanded {
                    output_open = false;
                    notifs_open = false;
                }
            }

            if open_menu {
                match show_context_menu(hwnd, expanded) {
                    MENU_TOGGLE_EXPAND => {
                        expanded = !expanded;
                        if !expanded {
                            output_open = false;
                            notifs_open = false;
                        }
                    }
                    MENU_AUDIO_OUTPUT => {
                        expanded = true;
                        output_open = true;
                        notifs_open = false;
                        let _ = audio_tx.send(AudioCmd::Refresh);
                    }
                    MENU_NOTIFICATIONS => {
                        expanded = true;
                        notifs_open = true;
                        output_open = false;
                    }
                    MENU_SETTINGS => {
                        open_panel(
                            PanelMode::Settings,
                            Arc::clone(&config),
                            Arc::clone(&test_notif_flag),
                            Arc::clone(&quit_app_flag),
                        );
                    }
                    MENU_WELCOME => {
                        open_panel(
                            PanelMode::Welcome,
                            Arc::clone(&config),
                            Arc::clone(&test_notif_flag),
                            Arc::clone(&quit_app_flag),
                        );
                    }
                    MENU_EXIT => {
                        request_close_panel();
                        break 'main_loop;
                    }
                    _ => {}
                }
            }

            let now = Instant::now();
            let dt = now.duration_since(last_time).as_secs_f32();
            let elapsed = now.duration_since(start_time).as_secs_f32();
            last_time = now;

            workarea_timer += dt;
            if LAYOUT_DIRTY.swap(false, Ordering::Relaxed)
                || workarea_timer >= 0.45
                || cfg.monitor_target == MonitorTarget::FollowCursor
            {
                workarea_timer = 0.0;
                let cur_dpi = GetDpiForWindow(hwnd);
                let new_scale = if cur_dpi >= 96 { cur_dpi as f32 / 96.0 } else { scale };
                let scale_changed = (new_scale - scale).abs() > 0.01;
                if scale_changed {
                    scale = new_scale;
                    set_ui_scale(scale);
                    phys_w = (CANVAS_W as f32 * scale).round() as i32;
                    phys_h = (CANVAS_H as f32 * scale).round() as i32;
                    let (new_hbmp, _, new_slice) = alloc_dib(mem_dc, phys_w, phys_h)?;
                    let _ = DeleteObject(hbmp.into());
                    hbmp = new_hbmp;
                    dib_slice = new_slice;
                    pixmap = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();
                    pill_mask = Mask::new(phys_w as u32, phys_h as u32).unwrap();
                    notif_card_pm = Pixmap::new(
                        phys_w as u32,
                        (NOTIF_CARD_PM_H * scale).round() as u32,
                    )
                    .unwrap();
                }

                let (new_x, new_y, new_top_bar) = compute_island_origin(&cfg, scale);
                if scale_changed || (new_x, new_y, new_top_bar) != (win_x, win_y, has_top_taskbar) {
                    win_x = new_x;
                    win_y = new_y;
                    has_top_taskbar = new_top_bar;
                    let flags = if scale_changed {
                        SWP_NOACTIVATE
                    } else {
                        SWP_NOSIZE | SWP_NOACTIVATE
                    };
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        win_x,
                        win_y,
                        phys_w,
                        phys_h,
                        flags,
                    );
                }
            }

            if expanded && hidden_for_fs {
                hidden_for_fs = false;
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                last_time = Instant::now();
            }

            fs_check_timer += dt;
            if fs_check_timer >= 0.25 {
                fs_check_timer = 0.0;
                let should_hide = cfg.auto_hide_fullscreen && !expanded && is_fullscreen_on_island_monitor(hwnd);
                if should_hide != hidden_for_fs {
                    hidden_for_fs = should_hide;
                    if hidden_for_fs {
                        output_open = false;
                        notifs_open = false;
                        banner_timer = 0.0;
                        banner_notif = None;
                        scrubbing = None;
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    } else if !hidden_for_idle {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        last_time = Instant::now();
                    }
                }
            }

            if hidden_for_fs {
                std::thread::sleep(std::time::Duration::from_millis(120));
                continue;
            }

            let mut media = media_state.lock().map(|g| g.clone()).unwrap_or_default();
            let mut audio = audio_state.lock().map(|g| g.clone()).unwrap_or_default();
            let notifs = notif_state.lock().map(|g| g.clone()).unwrap_or_default();

            let target_accent = if cfg.adaptive_album_accent && media.active {
                media.accent_rgb
            } else {
                cfg.accent_color
            };
            let ac_lerp = (dt * 4.5).min(1.0);
            accent_f[0] += (target_accent[0] as f32 - accent_f[0]) * ac_lerp;
            accent_f[1] += (target_accent[1] as f32 - accent_f[1]) * ac_lerp;
            accent_f[2] += (target_accent[2] as f32 - accent_f[2]) * ac_lerp;
            let ac = [
                accent_f[0].round().clamp(0.0, 255.0) as u8,
                accent_f[1].round().clamp(0.0, 255.0) as u8,
                accent_f[2].round().clamp(0.0, 255.0) as u8,
            ];
            let ac_bright = mix_white(ac, 0.42);
            let ac_pale = mix_white(ac, 0.76);

            let active_notif_ids: HashSet<u32> = notifs.items.iter().map(|n| n.id).collect();
            viewed_ids.retain(|id| active_notif_ids.contains(id));

            if media.title != last_marquee_title || expanded != last_marquee_expanded {
                last_marquee_title = media.title.clone();
                last_marquee_expanded = expanded;
                marquee_t = 0.0;
            } else {
                marquee_t += dt;
            }

            let cur_track_key = (
                media.source_app.clone(),
                media.title.clone(),
                media.artist.clone(),
            );
            if cur_track_key != interp_key {
                interp_key = cur_track_key;
                last_polled_pos = media.position_secs;
                last_polled_prog = media.progress;
                interp_pos_f = (media.progress as f64) * (media.duration_secs as f64);
            } else if media.position_secs != last_polled_pos
                || (media.progress - last_polled_prog).abs() > 0.012
            {
                last_polled_pos = media.position_secs;
                last_polled_prog = media.progress;
                let polled_f = (media.progress as f64) * (media.duration_secs as f64);
                if (polled_f - interp_pos_f).abs() > 1.6 {
                    interp_pos_f = polled_f;
                } else {
                    interp_pos_f += (polled_f - interp_pos_f) * 0.28;
                }
            } else if media.active && media.is_playing && media.duration_secs > 0 && scrubbing.is_none() {
                interp_pos_f = (interp_pos_f + dt as f64).min(media.duration_secs as f64);
            }

            let smooth_prog = if media.duration_secs > 0 {
                (interp_pos_f / media.duration_secs as f64).clamp(0.0, 1.0) as f32
            } else {
                media.progress.clamp(0.0, 1.0)
            };
            let smooth_pos_secs = if media.duration_secs > 0 {
                (interp_pos_f.floor() as u64).min(media.duration_secs)
            } else {
                media.position_secs
            };

            if test_notif_flag.swap(false, Ordering::Relaxed) {
                let sample = AppNotification {
                    id: 999_999,
                    aumid: String::new(),
                    app_name: "Win Island".to_string(),
                    title: "Luminous Notification Preview".to_string(),
                    body: "Hover to pause, click to open, or press × to dismiss.".to_string(),
                    timestamp: 0,
                };
                banner_notif = Some(sample);
                banner_timer = cfg.notif_banner_secs;
                expanded = false;
                output_open = false;
                notifs_open = false;
                let px_est = (CANVAS_W as f32 - width_s.val) * 0.5;
                let py_est = if has_top_taskbar { 0.0 } else { 4.0 };
                ripples.push(Ripple {
                    x: px_est + 34.0,
                    y: py_est + 32.0,
                    age: 0.0,
                    duration: 0.65,
                    max_r: 220.0,
                    rgb: [251, 191, 36],
                });
                press_s.vel += 48.0;
            } else if cfg.enable_notifications && notifs.alert_seq != last_alert_seq {
                last_alert_seq = notifs.alert_seq;
                if let Some(ref alert) = notifs.latest_alert {
                    banner_notif = Some(alert.clone());
                    banner_timer = cfg.notif_banner_secs;
                    if !expanded {
                        let px_est = (CANVAS_W as f32 - width_s.val) * 0.5;
                        let py_est = if has_top_taskbar { 0.0 } else { 4.0 };
                        ripples.push(Ripple {
                            x: px_est + 34.0,
                            y: py_est + 32.0,
                            age: 0.0,
                            duration: 0.65,
                            max_r: 220.0,
                            rgb: [251, 191, 36],
                        });
                        press_s.vel += 48.0;
                    }
                }
            } else {
                last_alert_seq = notifs.alert_seq;
            }

            let mut cursor = POINT::default();
            let _ = GetCursorPos(&mut cursor);
            let local_x = (cursor.x - win_x) as f32 / scale;
            let local_y = (cursor.y - win_y) as f32 / scale;

            let px = (CANVAS_W as f32 - width_s.val) * 0.5;
            let py = if has_top_taskbar { 0.0 } else { 4.0 };
            let pill_rect = RectF { x: px, y: py, w: width_s.val, h: height_s.val };
            let hovered = pill_rect.contains(local_x, local_y);

            if expanded && notifs_open {
                for n in &notifs.items {
                    viewed_ids.insert(n.id);
                }
            }

            if banner_timer > 0.0 && !hovered {
                banner_timer = (banner_timer - dt).max(0.0);
                if banner_timer <= 0.0 {
                    banner_notif = None;
                }
            }
            let banner_active = cfg.enable_notifications && !expanded && banner_timer > 0.0 && banner_notif.is_some();

            let notif_card_stride = NOTIF_CARD_H + NOTIF_CARD_GAP;
            let notif_hdr_y = py + 138.0;
            let cards_top = py + 170.0;
            let raw_cards_h = if notifs.items.is_empty() {
                52.0
            } else {
                notifs.items.len() as f32 * notif_card_stride - NOTIF_CARD_GAP
            };
            let notif_view_h = raw_cards_h.min(NOTIF_VIEW_MAX_H);
            let notif_scroll_max = (raw_cards_h - notif_view_h).max(0.0);
            notif_scroll_target = notif_scroll_target.clamp(0.0, notif_scroll_max);
            notif_scroll_y = notif_scroll_y.clamp(0.0, notif_scroll_max);
            let notif_drawer_active = expanded && notifs_open && !output_open;
            let deck_peek_pad = if notif_scroll_max - notif_scroll_y > 64.0 {
                20.0
            } else if notif_scroll_max - notif_scroll_y > 1.0 {
                12.0
            } else {
                0.0
            };
            let notif_panel_zone = RectF {
                x: px - 2.0,
                y: py + 126.0,
                w: width_s.val + 4.0,
                h: (cards_top + notif_view_h + deck_peek_pad + 6.0) - (py + 126.0),
            };
            let notif_hovered = notif_drawer_active && notifs_s.val > 0.2 && notif_panel_zone.contains(local_x, local_y);
            let has_notif_bar = notif_scroll_max > 0.5;
            let notif_card_w = if has_notif_bar { width_s.val - 7.0 } else { width_s.val };
            let deck_slots = if !output_open && notifs_s.val > 0.02 && !notifs.items.is_empty() {
                compute_notif_deck_layout(
                    notifs.items.len(),
                    px,
                    notif_card_w,
                    cards_top,
                    notif_scroll_y,
                    notifs_s.val.clamp(0.0, 1.0),
                )
            } else {
                Vec::new()
            };
            let hovered_card_idx = if notif_drawer_active {
                deck_slots
                    .iter()
                    .rev()
                    .find(|s| {
                        s.alpha >= 0.45
                            && RectF { x: s.card_x, y: s.card_y, w: s.card_w, h: NOTIF_CARD_H }
                                .contains(local_x, local_y)
                    })
                    .map(|s| s.idx)
            } else {
                None
            };

            let unseen_count = notifs.items.iter().filter(|n| !viewed_ids.contains(&n.id)).count();
            let show_side_bubble = cfg.enable_notifications && cfg.show_unseen_side_bubble && !expanded && !banner_active && unseen_count > 0;
            let target_bubble_w = if unseen_count > 1 { 46.0 } else { 34.0 };
            let cur_bubble_w = target_bubble_w * bubble_s.val.clamp(0.0, 1.15);
            let cur_bubble_x = px + width_s.val + 8.0 * bubble_s.val.clamp(0.0, 1.0);
            let cur_bubble_rect = RectF {
                x: cur_bubble_x,
                y: py,
                w: cur_bubble_w,
                h: height_s.val,
            };
            let bubble_hovered = show_side_bubble && bubble_s.val > 0.2 && cur_bubble_rect.contains(local_x, local_y);
            let hovered_any = hovered || bubble_hovered || notif_hovered;

            if volume_hud_timer > 0.0 {
                volume_hud_timer = (volume_hud_timer - dt).max(0.0);
            }

            if hovered_any {
                light_x = local_x;
                light_y = local_y;
            }
            glow_s.target = if hovered_any { 1.0 } else { 0.0 };
            bubble_s.target = if show_side_bubble { 1.0 } else { 0.0 };
            notifs_s.target = if notif_drawer_active { 1.0 } else { 0.0 };

            let btn_y = py + 92.0;
            let mut left_btn_x = px + 18.0;
            let output_rect = if cfg.show_audio_output_btn {
                let r = RectF { x: left_btn_x, y: btn_y + 2.0, w: 28.0, h: 24.0 };
                left_btn_x += 34.0;
                r
            } else {
                RectF::default()
            };
            let notif_btn_w = if notifs.items.is_empty() { 28.0 } else { 42.0 };
            let notif_btn_rect = if cfg.enable_notifications {
                RectF { x: left_btn_x, y: btn_y + 2.0, w: notif_btn_w, h: 24.0 }
            } else {
                RectF::default()
            };
            let prev_rect = RectF { x: px + width_s.val * 0.5 - 70.0, y: btn_y, w: 36.0, h: 28.0 };
            let play_rect = RectF { x: px + width_s.val * 0.5 - 20.0, y: btn_y, w: 40.0, h: 28.0 };
            let next_rect = RectF { x: px + width_s.val * 0.5 + 34.0, y: btn_y, w: 36.0, h: 28.0 };
            let banner_close_rect = RectF { x: px + width_s.val - 34.0, y: py + 12.0, w: 20.0, h: 20.0 };

            let max_output_rows = 5usize;
            let max_output_scroll = audio.devices.len().saturating_sub(max_output_rows);
            output_scroll = output_scroll.min(max_output_scroll);
            let visible_devices =
                &audio.devices[output_scroll..(output_scroll + max_output_rows).min(audio.devices.len())];
            let vol_mute_rect = RectF { x: px + 14.0, y: py + 131.0, w: 24.0, h: 22.0 };
            let vol_track_x = px + 44.0;
            let vol_track_w = (width_s.val - 94.0).max(40.0);
            let vol_track_y = py + 139.5;
            let vol_hit_rect = RectF { x: vol_track_x - 4.0, y: py + 131.0, w: vol_track_w + 8.0, h: 22.0 };
            let can_vol_scrub = expanded && output_open && height_s.val > 140.0;
            let vol_hovered = can_vol_scrub && vol_hit_rect.contains(local_x, local_y);
            let list_top = py + 160.0;

            let clear_rect = RectF { x: px + width_s.val - 68.0, y: notif_hdr_y, w: 68.0, h: 24.0 };

            if cfg.auto_collapse_secs >= 0.05
                && expanded
                && !hovered
                && !notif_hovered
                && scrubbing.is_none()
                && vol_scrubbing.is_none()
                && notif_drag.is_none()
            {
                leave_timer += dt;
                if leave_timer >= cfg.auto_collapse_secs {
                    expanded = false;
                    output_open = false;
                    notifs_open = false;
                    output_scroll = 0;
                    notif_scroll_y = 0.0;
                    notif_scroll_target = 0.0;
                    notif_drag = None;
                    leave_timer = 0.0;
                }
            } else {
                leave_timer = 0.0;
            }

            if wheel_delta.abs() > 0.01 && hovered_any {
                let steps = if wheel_delta > 0.0 { -1isize } else { 1isize };
                if expanded && output_open && audio.devices.len() > max_output_rows && local_y >= list_top - 4.0 {
                    output_scroll = (output_scroll as isize + steps).clamp(0, max_output_scroll as isize) as usize;
                } else if notif_drawer_active && local_y >= py + 126.0 {
                    if notif_scroll_max > 0.0 {
                        notif_scroll_target = (notif_scroll_target - wheel_delta * 48.0).clamp(0.0, notif_scroll_max);
                    }
                } else if cfg.enable_wheel_volume {
                    let step = (cfg.wheel_volume_step / 100.0).clamp(0.01, 0.15);
                    let new_vol = (audio.volume + wheel_delta * step).clamp(0.0, 1.0);
                    audio.volume = new_vol;
                    if new_vol > 0.0 {
                        audio.muted = false;
                    }
                    let _ = audio_tx.send(AudioCmd::SetVolume(new_vol));
                    if let Ok(mut guard) = audio_state.lock() {
                        guard.volume = new_vol;
                        if new_vol > 0.0 {
                            guard.muted = false;
                        }
                    }
                    if !expanded && !banner_active {
                        volume_hud_timer = cfg.volume_hud_secs;
                    }
                    press_s.vel += wheel_delta.signum() * 12.0;
                }
            }
            let volume_hud_active = cfg.enable_wheel_volume && !expanded && !banner_active && volume_hud_timer > 0.0;

            let idle_should_hide = cfg.hide_when_idle
                && !expanded
                && !hovered_any
                && !media.active
                && !banner_active
                && !volume_hud_active
                && !show_side_bubble
                && ripples.is_empty();
            if idle_should_hide != hidden_for_idle {
                hidden_for_idle = idle_should_hide;
                let _ = ShowWindow(hwnd, if hidden_for_idle { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            if hidden_for_idle {
                std::thread::sleep(std::time::Duration::from_millis(80));
                continue;
            }

            let track_y = py + 71.0;
            let (track_x, track_w) = if media.duration_secs > 0 {
                (px + 54.0, (width_s.val - 108.0).max(20.0))
            } else {
                (px + 18.0, width_s.val - 36.0)
            };
            let track_hit_rect = RectF {
                x: track_x - 4.0,
                y: track_y - 8.0,
                w: track_w + 8.0,
                h: 20.0,
            };
            let can_seek = cfg.enable_timeline_scrub && expanded && height_s.val > 95.0 && media.active && media.duration_secs > 0;
            let track_hovered = can_seek && track_hit_rect.contains(local_x, local_y);

            if let Some(ref mut frac) = scrubbing {
                if can_seek {
                    *frac = ((local_x - track_x) / track_w).clamp(0.0, 1.0);
                }
            }

            if let Some(ref mut v) = vol_scrubbing {
                if can_vol_scrub {
                    let nv = ((local_x - vol_track_x) / vol_track_w).clamp(0.0, 1.0);
                    if (nv - *v).abs() > 0.005 {
                        *v = nv;
                        audio.volume = nv;
                        if nv > 0.0 {
                            audio.muted = false;
                        }
                        let _ = audio_tx.send(AudioCmd::SetVolume(nv));
                        if let Ok(mut guard) = audio_state.lock() {
                            guard.volume = nv;
                            if nv > 0.0 {
                                guard.muted = false;
                            }
                        }
                    }
                }
            }

            let lbutton_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
            if lbutton_down {
                if let Some(ref mut drag) = notif_drag {
                    let dy = local_y - drag.last_y;
                    if (local_y - drag.start_y).abs() > 5.0 {
                        drag.moved = true;
                    }
                    if drag.moved {
                        if dt > 0.001 {
                            drag.vel_y = drag.vel_y * 0.4 + (dy / dt) * 0.6;
                        }
                        notif_scroll_y = (notif_scroll_y - dy).clamp(0.0, notif_scroll_max);
                        notif_scroll_target = notif_scroll_y;
                    }
                    drag.last_y = local_y;
                }
            }
            if mouse_up || !lbutton_down {
                if let Some(drag) = notif_drag.take() {
                    if !drag.moved {
                        if notif_drawer_active && notifs.items.iter().any(|n| n.id == drag.id) {
                            let _ = notif_tx.send(NotifCmd::OpenApp {
                                id: drag.id,
                                aumid: drag.aumid,
                                app_name: drag.app_name,
                            });
                            if let Ok(mut guard) = notif_state.lock() {
                                guard.items.retain(|n| n.id != drag.id);
                            }
                            expanded = false;
                            notifs_open = false;
                            notif_scroll_y = 0.0;
                            notif_scroll_target = 0.0;
                            ripples.push(Ripple { x: local_x, y: local_y, age: 0.0, duration: 0.50, max_r: 150.0, rgb: [147, 197, 253] });
                            press_s.vel -= 80.0;
                        }
                    } else {
                        notif_scroll_target = (notif_scroll_target - drag.vel_y * 0.14).clamp(0.0, notif_scroll_max);
                    }
                }
                if let Some(v) = vol_scrubbing.take() {
                    if can_vol_scrub {
                        let _ = audio_tx.send(AudioCmd::SetVolume(v));
                    }
                }
                if let Some(frac) = scrubbing.take() {
                    if can_seek {
                        let _ = media_tx.send(MediaCmd::SeekFraction(frac));
                        interp_pos_f = (frac as f64) * (media.duration_secs as f64);
                        last_polled_prog = frac;
                        if let Ok(mut guard) = media_state.lock() {
                            guard.progress = frac;
                            guard.position_secs = ((guard.duration_secs as f32) * frac).round() as u64;
                        }
                        media.progress = frac;
                        media.position_secs = ((media.duration_secs as f32) * frac).round() as u64;
                    }
                }
            }

            let show_source = cfg.show_source_badge && media.active && !media.source_app.is_empty();
            let album_rect = RectF {
                x: px + 16.0,
                y: py + 16.0,
                w: 40.0,
                h: 40.0,
            };
            let can_open_album = expanded
                && !banner_active
                && height_s.val > 80.0
                && cfg.show_album_art
                && media.active
                && media.thumb_rgba.is_some();
            let count_label = if media.source_count > 1 {
                format!("{}/{}", media.source_index + 1, media.source_count)
            } else {
                String::new()
            };
            let source_rect = if show_source {
                let badge_w = if media.source_count > 1 {
                    24.0 + measure_text_width(&font, &count_label, 10.0) + 6.0
                } else {
                    26.0
                };
                RectF {
                    x: px + width_s.val - 18.0 - badge_w,
                    y: btn_y + 2.0,
                    w: badge_w,
                    h: 24.0,
                }
            } else {
                RectF::default()
            };

            if let Some((cx, cy)) = clicked_pos {
                let mut clicked_output_row = false;
                if expanded && output_open && height_s.val > 140.0 {
                    if vol_mute_rect.contains(cx, cy) {
                        let next_mute = !audio.muted;
                        audio.muted = next_mute;
                        let _ = audio_tx.send(AudioCmd::ToggleMute);
                        if let Ok(mut guard) = audio_state.lock() {
                            guard.muted = next_mute;
                        }
                        clicked_output_row = true;
                        ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.42, max_r: 80.0, rgb: ac });
                        press_s.vel -= 55.0;
                    } else if vol_hit_rect.contains(cx, cy) {
                        let nv = ((cx - vol_track_x) / vol_track_w).clamp(0.0, 1.0);
                        vol_scrubbing = Some(nv);
                        audio.volume = nv;
                        if nv > 0.0 {
                            audio.muted = false;
                        }
                        let _ = audio_tx.send(AudioCmd::SetVolume(nv));
                        if let Ok(mut guard) = audio_state.lock() {
                            guard.volume = nv;
                            if nv > 0.0 {
                                guard.muted = false;
                            }
                        }
                        clicked_output_row = true;
                        ripples.push(Ripple { x: cx, y: vol_track_y + 2.4, age: 0.0, duration: 0.42, max_r: 90.0, rgb: ac });
                        press_s.vel -= 45.0;
                    } else {
                        for (i, dev) in visible_devices.iter().enumerate() {
                            let row_rect = RectF {
                                x: px + 14.0,
                                y: list_top + i as f32 * 26.0,
                                w: width_s.val - 28.0,
                                h: 24.0,
                            };
                            if row_rect.contains(cx, cy) {
                                let _ = audio_tx.send(AudioCmd::SetDefault(dev.id.clone()));
                                if let Ok(mut guard) = audio_state.lock() {
                                    for d in &mut guard.devices {
                                        d.is_default = d.id == dev.id;
                                    }
                                }
                                clicked_output_row = true;
                                ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.48, max_r: 140.0, rgb: [147, 197, 253] });
                                press_s.vel -= 75.0;
                                break;
                            }
                        }
                    }
                }

                let mut clicked_notif_action = false;
                if notif_drawer_active && notifs_s.val > 0.35 {
                    if !notifs.items.is_empty() && clear_rect.contains(cx, cy) {
                        let _ = notif_tx.send(NotifCmd::ClearAll);
                        if let Ok(mut guard) = notif_state.lock() {
                            guard.items.clear();
                        }
                        notif_scroll_y = 0.0;
                        notif_scroll_target = 0.0;
                        clicked_notif_action = true;
                        ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 120.0, rgb: [251, 191, 36] });
                        press_s.vel -= 70.0;
                    } else {
                        for slot in deck_slots.iter().rev() {
                            if slot.alpha < 0.45 {
                                continue;
                            }
                            let card_rect = RectF {
                                x: slot.card_x,
                                y: slot.card_y,
                                w: slot.card_w,
                                h: NOTIF_CARD_H,
                            };
                            if !card_rect.contains(cx, cy) {
                                continue;
                            }
                            let Some(item) = notifs.items.get(slot.idx) else {
                                continue;
                            };
                            let close_r = RectF {
                                x: slot.card_x + slot.card_w - 30.0,
                                y: slot.card_y + 18.0,
                                w: 20.0,
                                h: 20.0,
                            };
                            if !slot.is_tucked_bottom && slot.w_scale >= 0.94 && close_r.contains(cx, cy) {
                                let _ = notif_tx.send(NotifCmd::Dismiss(item.id));
                                if let Ok(mut guard) = notif_state.lock() {
                                    guard.items.retain(|n| n.id != item.id);
                                }
                                clicked_notif_action = true;
                                ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 100.0, rgb: [251, 191, 36] });
                                press_s.vel -= 65.0;
                            } else if slot.is_tucked_bottom {
                                notif_scroll_target = (notif_scroll_target + notif_card_stride).clamp(0.0, notif_scroll_max);
                                clicked_notif_action = true;
                                ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.40, max_r: 90.0, rgb: [251, 191, 36] });
                            } else {
                                notif_drag = Some(NotifDragState {
                                    start_y: cy,
                                    last_y: cy,
                                    vel_y: 0.0,
                                    moved: false,
                                    id: item.id,
                                    aumid: item.aumid.clone(),
                                    app_name: item.app_name.clone(),
                                });
                                clicked_notif_action = true;
                            }
                            break;
                        }
                    }
                }

                if clicked_output_row || clicked_notif_action {
                    // Handled drawer click
                } else if banner_active && banner_close_rect.contains(cx, cy) {
                    if let Some(ref alert) = banner_notif {
                        viewed_ids.insert(alert.id);
                        let _ = notif_tx.send(NotifCmd::Dismiss(alert.id));
                        if let Ok(mut guard) = notif_state.lock() {
                            guard.items.retain(|n| n.id != alert.id);
                        }
                    }
                    banner_timer = 0.0;
                    banner_notif = None;
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 110.0, rgb: [251, 191, 36] });
                    press_s.vel -= 70.0;
                } else if banner_active && pill_rect.contains(cx, cy) {
                    if let Some(ref alert) = banner_notif {
                        viewed_ids.insert(alert.id);
                        let _ = notif_tx.send(NotifCmd::OpenApp {
                            id: alert.id,
                            aumid: alert.aumid.clone(),
                            app_name: alert.app_name.clone(),
                        });
                        if let Ok(mut guard) = notif_state.lock() {
                            guard.items.retain(|n| n.id != alert.id);
                        }
                    }
                    banner_timer = 0.0;
                    banner_notif = None;
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.52, max_r: 165.0, rgb: [147, 197, 253] });
                    press_s.vel -= 90.0;
                } else if show_side_bubble && bubble_s.val > 0.2 && cur_bubble_rect.contains(cx, cy) {
                    expanded = true;
                    notifs_open = true;
                    output_open = false;
                    for n in &notifs.items {
                        viewed_ids.insert(n.id);
                    }
                    ripples.push(Ripple { x: px + 180.0, y: py + 32.0, age: 0.0, duration: 0.52, max_r: 185.0, rgb: [251, 191, 36] });
                    press_s.vel -= 85.0;
                } else if expanded && cfg.enable_notifications && notif_btn_rect.padded(2.0).contains(cx, cy) {
                    notifs_open = !notifs_open;
                    if notifs_open {
                        output_open = false;
                        for n in &notifs.items {
                            viewed_ids.insert(n.id);
                        }
                    }
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 95.0, rgb: [251, 191, 36] });
                    press_s.vel -= 70.0;
                } else if expanded && cfg.show_audio_output_btn && output_rect.padded(2.0).contains(cx, cy) {
                    output_open = !output_open;
                    if output_open {
                        notifs_open = false;
                        let _ = audio_tx.send(AudioCmd::Refresh);
                    }
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 95.0, rgb: [186, 230, 253] });
                    press_s.vel -= 70.0;
                } else if can_seek && track_hit_rect.padded(2.0).contains(cx, cy) {
                    let frac = ((cx - track_x) / track_w).clamp(0.0, 1.0);
                    scrubbing = Some(frac);
                    ripples.push(Ripple { x: cx, y: track_y + 2.4, age: 0.0, duration: 0.45, max_r: 90.0, rgb: [186, 230, 253] });
                    press_s.vel -= 45.0;
                } else if can_open_album && album_rect.padded(2.0).contains(cx, cy) {
                    let _ = media_tx.send(MediaCmd::OpenSourceApp);
                    expanded = false;
                    output_open = false;
                    notifs_open = false;
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.50, max_r: 145.0, rgb: ac });
                    press_s.vel -= 75.0;
                } else if expanded && prev_rect.padded(2.0).contains(cx, cy) {
                    let _ = media_tx.send(MediaCmd::Prev);
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 90.0, rgb: [165, 220, 255] });
                    press_s.vel -= 65.0;
                } else if expanded && play_rect.padded(2.0).contains(cx, cy) {
                    let _ = media_tx.send(MediaCmd::TogglePlayPause);
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.50, max_r: 115.0, rgb: [120, 240, 175] });
                    press_s.vel -= 80.0;
                } else if expanded && next_rect.padded(2.0).contains(cx, cy) {
                    let _ = media_tx.send(MediaCmd::Next);
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 90.0, rgb: [165, 220, 255] });
                    press_s.vel -= 65.0;
                } else if expanded && cfg.show_source_badge && media.source_count > 1 && source_rect.padded(2.0).contains(cx, cy) {
                    let _ = media_tx.send(MediaCmd::CycleSource);
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.45, max_r: 95.0, rgb: [186, 230, 253] });
                    press_s.vel -= 70.0;
                } else if expanded && cy >= btn_y - 4.0 && cy <= py + 128.0 && pill_rect.contains(cx, cy) {
                    // Ignore slight misses inside the bottom control bar so buttons don't collapse the island
                } else if pill_rect.contains(cx, cy) {
                    expanded = !expanded;
                    if !expanded {
                        output_open = false;
                        notifs_open = false;
                    } else if !media.active && !notifs.items.is_empty() {
                        notifs_open = true;
                    }
                    ripples.push(Ripple { x: cx, y: cy, age: 0.0, duration: 0.52, max_r: 165.0, rgb: [200, 225, 255] });
                    press_s.vel -= 90.0;
                }
            }

            let should_pass_through = !hovered_any && scrubbing.is_none() && vol_scrubbing.is_none() && notif_drag.is_none();
            if should_pass_through != click_through {
                click_through = should_pass_through;
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                let new_style = if click_through {
                    style | WS_EX_TRANSPARENT.0 as i32
                } else {
                    style & !(WS_EX_TRANSPARENT.0 as i32)
                };
                SetWindowLongW(hwnd, GWL_EXSTYLE, new_style);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }

            if notif_drag.is_none() {
                let diff = notif_scroll_target - notif_scroll_y;
                if diff.abs() > 0.1 {
                    notif_scroll_y += diff * (1.0 - (-18.0 * dt).exp());
                } else {
                    notif_scroll_y = notif_scroll_target;
                }
            }

            if expanded {
                width_s.target = cfg.expanded_width;
                if output_open {
                    let rows = visible_devices.len().max(1);
                    height_s.target = 160.0 + (rows as f32 * 26.0) + 8.0;
                } else {
                    height_s.target = 132.0;
                }
                radius_s.target = cfg.expanded_corner_radius;
            } else if banner_active {
                width_s.target = cfg.expanded_width;
                height_s.target = 76.0;
                radius_s.target = (cfg.expanded_corner_radius - 2.0).max(12.0);
            } else if volume_hud_active {
                width_s.target = (cfg.collapsed_media_width + 38.0).clamp(190.0, 320.0);
                height_s.target = (cfg.collapsed_height + 2.0).clamp(28.0, 50.0);
                radius_s.target = height_s.target * 0.5;
            } else if hovered {
                width_s.target = (cfg.collapsed_media_width + 30.0).clamp(180.0, 330.0);
                height_s.target = (cfg.collapsed_height + 8.0).clamp(32.0, 56.0);
                radius_s.target = height_s.target * 0.5;
            } else if media.active {
                width_s.target = cfg.collapsed_media_width;
                height_s.target = cfg.collapsed_height;
                radius_s.target = height_s.target * 0.5;
            } else {
                width_s.target = cfg.collapsed_idle_width;
                height_s.target = cfg.collapsed_height;
                radius_s.target = height_s.target * 0.5;
            }

            width_s.step(dt, cfg.spring_speed);
            height_s.step(dt, cfg.spring_speed);
            radius_s.step(dt, cfg.spring_speed);
            press_s.step(dt, cfg.spring_speed);
            glow_s.step(dt, cfg.spring_speed);
            bubble_s.step(dt, cfg.spring_speed);
            notifs_s.step(dt, cfg.spring_speed);
            for r in &mut ripples {
                r.age += dt;
            }
            ripples.retain(|r| r.age < r.duration);

            let draw_w = (width_s.val + press_s.val * 1.4).max(40.0);
            let draw_h = (height_s.val + press_s.val * 0.7).max(20.0);
            let draw_x = (CANVAS_W as f32 - draw_w) * 0.5;
            let draw_y = py;

            pixmap.fill(Color::TRANSPARENT);

            let (fill_path, stroke_path) = if has_top_taskbar {
                hanging_notch(draw_x, draw_y, draw_w, draw_h, radius_s.val, 10.0)
            } else {
                let p = rounded_rect(draw_x, draw_y, draw_w, draw_h, radius_s.val);
                (p.clone(), p)
            };

            // Soft layered shadow & ambient aura behind the floating pill
            if !has_top_taskbar {
                if let Some(shadow_p) = rounded_rect(draw_x - 2.0, draw_y + 2.0, draw_w + 4.0, draw_h + 3.0, radius_s.val + 2.0) {
                    let shadow_paint = Paint {
                        shader: Shader::SolidColor(Color::from_rgba8(4, 6, 12, 72)),
                        anti_alias: true,
                        ..Default::default()
                    };
                    pixmap.fill_path(&shadow_p, &shadow_paint, FillRule::Winding, ui_transform(), None);
                }
            }

            if let Some(ref p) = fill_path {
                // Translucent liquid-glass base fill
                let glass_mul = cfg.glass_opacity.clamp(0.45, 1.0);
                let g_a0 = (242.0 * glass_mul).round().clamp(0.0, 255.0) as u8;
                let g_a1 = (250.0 * glass_mul).round().clamp(0.0, 255.0) as u8;
                let g_a2 = (255.0 * glass_mul).round().clamp(0.0, 255.0) as u8;
                let glass_shader = LinearGradient::new(
                    SkiaPoint::from_xy(draw_x, draw_y),
                    SkiaPoint::from_xy(draw_x, draw_y + draw_h),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(24, 27, 40, g_a0)),
                        GradientStop::new(0.45, Color::from_rgba8(15, 17, 25, g_a1)),
                        GradientStop::new(1.0, Color::from_rgba8(11, 13, 19, g_a2)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
                .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(14, 16, 22, g_a1)));
                let bg_paint = Paint {
                    shader: glass_shader,
                    anti_alias: true,
                    ..Default::default()
                };
                pixmap.fill_path(p, &bg_paint, FillRule::Winding, ui_transform(), None);

                pill_mask.clear();
                pill_mask.fill_path(p, FillRule::Winding, true, ui_transform());

                // Upper liquid-glass specular sheen
                let sheen_h = (draw_h * 0.42).max(12.0);
                if let Some(sheen_shader) = LinearGradient::new(
                    SkiaPoint::from_xy(draw_x, draw_y),
                    SkiaPoint::from_xy(draw_x, draw_y + sheen_h),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 28)),
                        GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let sheen_paint = Paint {
                        shader: sheen_shader,
                        anti_alias: true,
                        ..Default::default()
                    };
                    pixmap.fill_path(p, &sheen_paint, FillRule::Winding, ui_transform(), Some(&pill_mask));
                }

                // Subtle ambient glow when media is playing (tinted by album accent)
                let glow_mul = cfg.luminous_glow_intensity.clamp(0.0, 2.0);
                if media.is_playing && glow_mul > 0.02 {
                    let pulse = (elapsed * 2.2).sin() * 0.5 + 0.5;
                    let dot_glow_a = ((24.0 + pulse * 16.0) * glow_mul).min(120.0) as u8;
                    let aura_cx = draw_x + if expanded && cfg.show_album_art && media.thumb_rgba.is_some() { 36.0 } else { 21.0 };
                    let aura_cy = draw_y + if expanded { 34.0 } else { draw_h * 0.5 };
                    if let Some(aura_shader) = RadialGradient::new(
                        SkiaPoint::from_xy(aura_cx, aura_cy),
                        1.0,
                        SkiaPoint::from_xy(aura_cx, aura_cy),
                        76.0,
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], dot_glow_a)),
                            GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        let aura_paint = Paint {
                            shader: aura_shader,
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(p, &aura_paint, FillRule::Winding, ui_transform(), Some(&pill_mask));
                    }
                }

                // Interactive pointer-following luminous spotlight inside glass
                let g_alpha = glow_s.val.clamp(0.0, 1.0) * glow_mul;
                if g_alpha > 0.01 {
                    let spot_a = (48.0 * g_alpha).min(140.0) as u8;
                    if let Some(spot_shader) = RadialGradient::new(
                        SkiaPoint::from_xy(light_x, light_y),
                        1.0,
                        SkiaPoint::from_xy(light_x, light_y),
                        115.0,
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], spot_a)),
                            GradientStop::new(0.55, Color::from_rgba8(ac[0], ac[1], ac[2], (spot_a as f32 * 0.32) as u8)),
                            GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        let spot_paint = Paint {
                            shader: spot_shader,
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(p, &spot_paint, FillRule::Winding, ui_transform(), Some(&pill_mask));
                    }
                }

                // Touch-triggered expanding light ripples
                for r in &ripples {
                    let t = (r.age / r.duration).clamp(0.0, 1.0);
                    let ease = 1.0 - (1.0 - t) * (1.0 - t);
                    let cur_r = (8.0 + ease * r.max_r).max(2.0);
                    let fade = (1.0 - t) * (1.0 - t);
                    let a_peak = (105.0 * fade * glow_mul.max(0.25)).min(180.0) as u8;
                    if a_peak == 0 {
                        continue;
                    }
                    if let Some(rip_shader) = RadialGradient::new(
                        SkiaPoint::from_xy(r.x, r.y),
                        (cur_r * 0.12).max(0.5),
                        SkiaPoint::from_xy(r.x, r.y),
                        cur_r,
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(r.rgb[0], r.rgb[1], r.rgb[2], 0)),
                            GradientStop::new(0.62, Color::from_rgba8(r.rgb[0], r.rgb[1], r.rgb[2], a_peak)),
                            GradientStop::new(1.0, Color::from_rgba8(r.rgb[0], r.rgb[1], r.rgb[2], 0)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        let rip_paint = Paint {
                            shader: rip_shader,
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(p, &rip_paint, FillRule::Winding, ui_transform(), Some(&pill_mask));
                    }
                }
            }

            // Luminous specular glass rim + pointer-following edge highlight
            if let Some(ref sp) = stroke_path {
                let rim_shader = LinearGradient::new(
                    SkiaPoint::from_xy(draw_x, draw_y),
                    SkiaPoint::from_xy(draw_x, draw_y + draw_h),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 68)),
                        GradientStop::new(0.5, Color::from_rgba8(255, 255, 255, 30)),
                        GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 18)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
                .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(255, 255, 255, 34)));
                let border_paint = Paint {
                    shader: rim_shader,
                    anti_alias: true,
                    ..Default::default()
                };
                let stroke = Stroke { width: 1.15, ..Default::default() };
                pixmap.stroke_path(sp, &border_paint, &stroke, ui_transform(), None);

                let g_alpha = (glow_s.val.clamp(0.0, 1.0) * cfg.luminous_glow_intensity.clamp(0.0, 2.0)).min(1.5);
                if g_alpha > 0.01 {
                    if let Some(edge_shader) = RadialGradient::new(
                        SkiaPoint::from_xy(light_x, light_y),
                        1.0,
                        SkiaPoint::from_xy(light_x, light_y),
                        96.0,
                        vec![
                            GradientStop::new(0.0, Color::from_rgba8(ac_pale[0], ac_pale[1], ac_pale[2], (195.0 * g_alpha).min(255.0) as u8)),
                            GradientStop::new(0.55, Color::from_rgba8(ac[0], ac[1], ac[2], (70.0 * g_alpha).min(140.0) as u8)),
                            GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                        ],
                        SpreadMode::Pad,
                        Transform::identity(),
                    ) {
                        let edge_paint = Paint {
                            shader: edge_shader,
                            anti_alias: true,
                            ..Default::default()
                        };
                        let edge_stroke = Stroke { width: 1.5, ..Default::default() };
                        pixmap.stroke_path(sp, &edge_paint, &edge_stroke, ui_transform(), None);
                    }
                }
            }

            if banner_active && width_s.val > 250.0 {
                if let Some(ref alert) = banner_notif {
                    let cy = py + height_s.val * 0.5;
                    icons::draw_notif_app_icon(&mut pixmap, &alert.app_name, px + 34.0, cy, 34.0);

                    let close_hovered = banner_close_rect.contains(local_x, local_y);
                    let close_alpha = if close_hovered { 48 } else { 24 };
                    if let Some(cp) = rounded_rect(banner_close_rect.x, banner_close_rect.y, banner_close_rect.w, banner_close_rect.h, 10.0) {
                        let cp_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, close_alpha)),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&cp, &cp_paint, FillRule::Winding, ui_transform(), None);
                    }
                    icons::draw_close_icon(
                        &mut pixmap,
                        banner_close_rect.x + banner_close_rect.w * 0.5,
                        banner_close_rect.y + banner_close_rect.h * 0.5,
                        8.5,
                        [225, 228, 238, 235],
                    );

                    let app_w = measure_text_width(&font, &alert.app_name, 10.0) + 12.0;
                    let app_x = banner_close_rect.x - 6.0 - app_w;
                    if let Some(ap) = rounded_rect(app_x, py + 13.0, app_w, 18.0, 9.0) {
                        let ap_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(251, 191, 36, 30)),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&ap, &ap_paint, FillRule::Winding, ui_transform(), None);
                    }
                    draw_text(&mut pixmap, &font, &alert.app_name, 10.0, app_x + 6.0, py + 25.0, app_x + app_w - 4.0, [253, 224, 130]);

                    let heading = if !alert.title.is_empty() { alert.title.as_str() } else { alert.app_name.as_str() };
                    draw_text(&mut pixmap, &font, heading, 14.0, px + 60.0, py + 29.0, app_x - 8.0, [245, 246, 252]);

                    let sub = if !alert.body.is_empty() { alert.body.as_str() } else { "New notification" };
                    draw_text(&mut pixmap, &font, sub, 12.0, px + 60.0, py + 49.0, px + width_s.val - 20.0, [178, 182, 196]);
                }
            } else if volume_hud_active {
                let cy = py + height_s.val * 0.5;
                let active_out_name = audio
                    .devices
                    .iter()
                    .find(|d| d.is_default)
                    .map(|d| d.name.as_str())
                    .unwrap_or("");
                let is_muted = audio.muted || audio.volume <= 0.005;
                let icon_rgba = if is_muted { [248, 113, 113, 255] } else { [ac_pale[0], ac_pale[1], ac_pale[2], 255] };
                if is_muted {
                    icons::draw_muted_speaker_icon(&mut pixmap, px + 22.0, cy, 14.0, icon_rgba);
                } else {
                    icons::draw_output_device_icon(&mut pixmap, active_out_name, px + 22.0, cy, 14.0, icon_rgba);
                }

                let bar_x = px + 38.0;
                let bar_w = (width_s.val - 86.0).max(40.0);
                let bar_h = 5.0;
                let bar_y = cy - bar_h * 0.5;
                if let Some(bg) = rounded_rect(bar_x, bar_y, bar_w, bar_h, 2.5) {
                    let bg_p = Paint {
                        shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 34)),
                        anti_alias: true,
                        ..Default::default()
                    };
                    pixmap.fill_path(&bg, &bg_p, FillRule::Winding, ui_transform(), None);
                }
                let vol_frac = if audio.muted { 0.0 } else { audio.volume.clamp(0.0, 1.0) };
                if vol_frac > 0.005 {
                    let fw = (bar_w * vol_frac).max(5.0);
                    if let Some(fg) = rounded_rect(bar_x, bar_y, fw, bar_h, 2.5) {
                        let sh = LinearGradient::new(
                            SkiaPoint::from_xy(bar_x, bar_y),
                            SkiaPoint::from_xy(bar_x + fw, bar_y),
                            vec![
                                GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], 245)),
                                GradientStop::new(0.75, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 252)),
                                GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 255)),
                            ],
                            SpreadMode::Pad,
                            Transform::identity(),
                        )
                        .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(ac[0], ac[1], ac[2], 245)));
                        let fg_p = Paint {
                            shader: sh,
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&fg, &fg_p, FillRule::Winding, ui_transform(), None);
                    }
                }

                let pct_txt = if audio.muted {
                    "Mute".to_string()
                } else {
                    format!("{}%", (audio.volume * 100.0).round() as u32)
                };
                let pct_w = measure_text_width(&font, &pct_txt, 11.0);
                draw_text(
                    &mut pixmap,
                    &font,
                    &pct_txt,
                    11.0,
                    px + width_s.val - 14.0 - pct_w,
                    cy + 4.0,
                    px + width_s.val - 10.0,
                    [235, 238, 245],
                );
            } else {
                let has_notifs = !notifs.items.is_empty();
                let dot_color = if media.is_playing {
                    Color::from_rgba8(74, 222, 128, 255)
                } else if !media.active && has_notifs {
                    Color::from_rgba8(251, 191, 36, 255)
                } else {
                    Color::from_rgba8(140, 140, 155, 220)
                };

                let has_art = cfg.show_album_art && media.active && media.thumb_rgba.is_some();
                if let Some(ref rgba) = media.thumb_rgba.as_ref().filter(|_| has_art) {
                    if expanded {
                        draw_album_art(&mut pixmap, rgba, px + 16.0, py + 16.0, 40.0, 10.0);
                        if can_open_album && album_rect.padded(2.0).contains(local_x, local_y) {
                            stroke_rounded(
                                &mut pixmap,
                                album_rect,
                                10.0,
                                1.5,
                                Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 220),
                            );
                        }
                        if let Some(badge_ring) = rounded_rect(px + 47.0, py + 47.0, 11.0, 11.0, 5.5) {
                            let ring_paint = Paint {
                                shader: Shader::SolidColor(Color::from_rgba8(14, 16, 24, 240)),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&badge_ring, &ring_paint, FillRule::Winding, ui_transform(), None);
                        }
                        if let Some(dot) = rounded_rect(px + 48.5, py + 48.5, 8.0, 8.0, 4.0) {
                            let dot_paint = Paint {
                                shader: Shader::SolidColor(dot_color),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&dot, &dot_paint, FillRule::Winding, ui_transform(), None);
                        }
                    } else {
                        let mini_y = py + (height_s.val - 20.0) * 0.5;
                        draw_album_art(&mut pixmap, rgba, px + 8.0, mini_y, 20.0, 6.0);
                    }
                } else {
                    let dot_y = if expanded { py + 22.0 } else { py + (height_s.val - 10.0) * 0.5 };
                    if media.is_playing || (!media.active && has_notifs) {
                        let halo_rgb = if media.is_playing { [74, 222, 128] } else { [251, 191, 36] };
                        if let Some(dot_halo) = rounded_rect(px + 12.0, dot_y - 4.0, 18.0, 18.0, 9.0) {
                            if let Some(halo_shader) = RadialGradient::new(
                                SkiaPoint::from_xy(px + 21.0, dot_y + 5.0),
                                1.0,
                                SkiaPoint::from_xy(px + 21.0, dot_y + 5.0),
                                9.0,
                                vec![
                                    GradientStop::new(0.0, Color::from_rgba8(halo_rgb[0], halo_rgb[1], halo_rgb[2], 120)),
                                    GradientStop::new(1.0, Color::from_rgba8(halo_rgb[0], halo_rgb[1], halo_rgb[2], 0)),
                                ],
                                SpreadMode::Pad,
                                Transform::identity(),
                            ) {
                                let halo_paint = Paint {
                                    shader: halo_shader,
                                    anti_alias: true,
                                    ..Default::default()
                                };
                                pixmap.fill_path(&dot_halo, &halo_paint, FillRule::Winding, ui_transform(), None);
                            }
                        }
                    }
                    if let Some(dot) = rounded_rect(px + 16.0, dot_y, 10.0, 10.0, 5.0) {
                        let dot_paint = Paint {
                            shader: Shader::SolidColor(dot_color),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&dot, &dot_paint, FillRule::Winding, ui_transform(), None);
                    }
                }

                let title_text = if media.active {
                    media.title.as_str()
                } else {
                    "No media playing"
                };

                if expanded {
                    let text_x = if has_art { px + 66.0 } else { px + 36.0 };
                    let text_max = if cfg.show_visualizer { px + width_s.val - 56.0 } else { px + width_s.val - 20.0 };
                    if cfg.marquee_enabled {
                        draw_text_marquee(&mut pixmap, &font, title_text, 15.0, text_x, py + 31.0, text_max, marquee_t, cfg.marquee_speed, [245, 245, 247]);
                    } else {
                        draw_text(&mut pixmap, &font, title_text, 15.0, text_x, py + 31.0, text_max, [245, 245, 247]);
                    }
                    if media.active && !media.artist.is_empty() {
                        if cfg.marquee_enabled {
                            draw_text_marquee(&mut pixmap, &font, &media.artist, 12.5, text_x, py + 50.5, px + width_s.val - 20.0, marquee_t, cfg.marquee_speed, [160, 162, 172]);
                        } else {
                            draw_text(&mut pixmap, &font, &media.artist, 12.5, text_x, py + 50.5, px + width_s.val - 20.0, [160, 162, 172]);
                        }
                    } else if !media.active && !notifs.items.is_empty() {
                        let sub = format!("{} notification{}", notifs.items.len(), if notifs.items.len() == 1 { "" } else { "s" });
                        draw_text(&mut pixmap, &font, &sub, 12.5, text_x, py + 50.5, px + width_s.val - 20.0, [160, 162, 172]);
                    }
                } else if hovered && cfg.marquee_enabled {
                    let text_max = if cfg.show_visualizer { px + width_s.val - 44.0 } else { px + width_s.val - 18.0 };
                    draw_text_marquee(&mut pixmap, &font, title_text, 12.5, px + 34.0, py + height_s.val * 0.5 + 4.5, text_max, marquee_t, cfg.marquee_speed, [235, 235, 240]);
                } else {
                    let text_max = if cfg.show_visualizer { px + width_s.val - 44.0 } else { px + width_s.val - 18.0 };
                    draw_text(&mut pixmap, &font, title_text, 12.5, px + 34.0, py + height_s.val * 0.5 + 4.5, text_max, [235, 235, 240]);
                }

                if cfg.show_visualizer {
                    for i in 0..4 {
                        let amp = if media.is_playing {
                            let phase = elapsed * 5.5 + i as f32 * 0.9;
                            phase.sin() * 0.5 + 0.5
                        } else {
                            0.15
                        };
                        let max_bar = if expanded { 20.0 } else { height_s.val * 0.38 };
                        let bar_h = 4.0 + amp * max_bar;
                        let bx = px + width_s.val - 34.0 + (i as f32 * 5.0);
                        let by = if expanded {
                            py + 28.0 - bar_h * 0.5
                        } else {
                            py + (height_s.val - bar_h) * 0.5
                        };
                        if let Some(bar) = rounded_rect(bx, by, 3.0, bar_h, 1.5) {
                            let bar_shader = LinearGradient::new(
                                SkiaPoint::from_xy(bx, by),
                                SkiaPoint::from_xy(bx, by + bar_h),
                                vec![
                                    GradientStop::new(0.0, Color::from_rgba8(ac_pale[0], ac_pale[1], ac_pale[2], 250)),
                                    GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 215)),
                                ],
                                SpreadMode::Pad,
                                Transform::identity(),
                            )
                            .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(ac[0], ac[1], ac[2], 230)));
                            let bar_paint = Paint {
                                shader: bar_shader,
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&bar, &bar_paint, FillRule::Winding, ui_transform(), None);
                        }
                    }
                }

                // Detached iOS-style side pill bubble for unseen notifications
                if !expanded && bubble_s.val > 0.08 && unseen_count > 0 {
                    let bw = (target_bubble_w * bubble_s.val.clamp(0.0, 1.15)).max(16.0);
                    let bh = if has_top_taskbar { (draw_h - 4.0).max(26.0) } else { draw_h.min(42.0) };
                    let bx = draw_x + draw_w + 8.0 * bubble_s.val.clamp(0.0, 1.0);
                    let by = if has_top_taskbar { draw_y + 2.0 } else { draw_y };
                    let br = bh * 0.5;

                    if let Some(shadow_b) = rounded_rect(bx - 1.5, by + 2.0, bw + 3.0, bh + 2.5, br + 1.5) {
                        let sh_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(4, 6, 12, 72)),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&shadow_b, &sh_paint, FillRule::Winding, ui_transform(), None);
                    }

                    if let Some(bp) = rounded_rect(bx, by, bw, bh, br) {
                        let b_glass = LinearGradient::new(
                            SkiaPoint::from_xy(bx, by),
                            SkiaPoint::from_xy(bx, by + bh),
                            vec![
                                GradientStop::new(0.0, Color::from_rgba8(30, 28, 36, 228)),
                                GradientStop::new(1.0, Color::from_rgba8(12, 14, 20, 238)),
                            ],
                            SpreadMode::Pad,
                            Transform::identity(),
                        )
                        .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(18, 18, 24, 232)));
                        let b_paint = Paint {
                            shader: b_glass,
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&bp, &b_paint, FillRule::Winding, ui_transform(), None);

                        let pulse = (elapsed * 3.0).sin() * 0.5 + 0.5;
                        let glow_a = if bubble_hovered { 68 } else { (34.0 + pulse * 20.0) as u8 };
                        if let Some(b_glow) = RadialGradient::new(
                            SkiaPoint::from_xy(bx + bw * 0.5, by + bh * 0.5),
                            1.0,
                            SkiaPoint::from_xy(bx + bw * 0.5, by + bh * 0.5),
                            bw * 0.65,
                            vec![
                                GradientStop::new(0.0, Color::from_rgba8(251, 191, 36, glow_a)),
                                GradientStop::new(1.0, Color::from_rgba8(251, 191, 36, 0)),
                            ],
                            SpreadMode::Pad,
                            Transform::identity(),
                        ) {
                            let bg_paint = Paint {
                                shader: b_glow,
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&bp, &bg_paint, FillRule::Winding, ui_transform(), None);
                        }

                        let rim_rgba = if bubble_hovered {
                            Color::from_rgba8(253, 210, 95, 190)
                        } else {
                            Color::from_rgba8(251, 191, 36, 95)
                        };
                        let b_stroke = Paint {
                            shader: Shader::SolidColor(rim_rgba),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.stroke_path(&bp, &b_stroke, &Stroke { width: 1.2, ..Default::default() }, ui_transform(), None);
                    }

                    if bubble_s.val > 0.65 {
                        let b_cy = by + bh * 0.5;
                        if unseen_count == 1 {
                            icons::draw_bell_icon(&mut pixmap, bx + bw * 0.5, b_cy, 13.5, [253, 214, 105, 255]);
                            if let Some(u_dot) = rounded_rect(bx + bw * 0.5 + 3.5, b_cy - 7.5, 5.5, 5.5, 2.75) {
                                let ud_paint = Paint {
                                    shader: Shader::SolidColor(Color::from_rgba8(251, 146, 60, 255)),
                                    anti_alias: true,
                                    ..Default::default()
                                };
                                pixmap.fill_path(&u_dot, &ud_paint, FillRule::Winding, ui_transform(), None);
                            }
                        } else {
                            icons::draw_bell_icon(&mut pixmap, bx + 14.0, b_cy, 12.5, [253, 214, 105, 255]);
                            let b_txt = if unseen_count > 9 { "9+".to_string() } else { unseen_count.to_string() };
                            draw_text(&mut pixmap, &font, &b_txt, 11.5, bx + 23.0, b_cy + 4.0, bx + bw - 4.0, [254, 232, 165]);
                        }
                    }
                }
            }

            if expanded && height_s.val > 95.0 {
                if media.active {
                    let active_prog = scrubbing.unwrap_or(smooth_prog);
                    let display_pos_secs = if let Some(frac) = scrubbing {
                        ((media.duration_secs as f32) * frac).round() as u64
                    } else {
                        smooth_pos_secs
                    };

                    if media.duration_secs > 0 {
                        let pos_str = format_time(display_pos_secs);
                        let dur_str = format_time(media.duration_secs);
                        let dur_w = measure_text_width(&font, &dur_str, 10.5);
                        let time_rgb = if scrubbing.is_some() { [224, 242, 254] } else { [155, 158, 170] };
                        draw_text(&mut pixmap, &font, &pos_str, 10.5, px + 18.0, track_y + 5.5, px + 56.0, time_rgb);
                        draw_text(&mut pixmap, &font, &dur_str, 10.5, px + width_s.val - 18.0 - dur_w, track_y + 5.5, px + width_s.val - 16.0, [155, 158, 170]);
                    }

                    let bar_h = if scrubbing.is_some() || track_hovered { 6.4 } else { 4.8 };
                    let bar_r = bar_h * 0.5;
                    let bar_y = track_y + 2.4 - bar_h * 0.5;

                    if let Some(bg_track) = rounded_rect(track_x, bar_y, track_w, bar_h, bar_r) {
                        let track_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, if track_hovered || scrubbing.is_some() { 42 } else { 30 })),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&bg_track, &track_paint, FillRule::Winding, ui_transform(), None);
                    }

                    let prog = active_prog;
                    let fill_w = (track_w * prog).max(bar_h);
                    if prog > 0.0 || scrubbing.is_some() {
                        let tip_x = track_x + fill_w;
                        let track_cy = track_y + 2.4;

                        // Layered comet-tail trailing light cone behind the white-hot tip
                        let comet_mul = cfg.comet_trail_intensity.clamp(0.0, 2.0);
                        let tail_max = (fill_w * 0.85).clamp(20.0, 86.0);
                        let glow_boost = (if scrubbing.is_some() { 1.35 } else if track_hovered { 1.15 } else { 1.0 }) * comet_mul;
                        if comet_mul > 0.02 {
                            for layer in 0..6 {
                                let t = layer as f32 / 5.0;
                                let spread_y = 14.5 - t * 10.5;
                                let tail_len = tail_max * (1.0 - t * 0.35);
                                let start_x = (tip_x - tail_len).max(track_x - 4.0);
                                let tip_alpha = ((7.0 + t * 18.0) * glow_boost).min(140.0) as u8;

                                let mut pb = PathBuilder::new();
                                pb.move_to(tip_x + 1.5, track_cy - 1.8);
                                pb.quad_to(tip_x - tail_len * 0.35, track_cy - spread_y * 0.65, start_x, track_cy - spread_y);
                                pb.line_to(start_x, track_cy + spread_y);
                                pb.quad_to(tip_x - tail_len * 0.35, track_cy + spread_y * 0.65, tip_x + 1.5, track_cy + 1.8);
                                pb.close();

                                if let Some(cone_p) = pb.finish() {
                                    if let Some(cone_shader) = LinearGradient::new(
                                        SkiaPoint::from_xy(start_x, track_cy),
                                        SkiaPoint::from_xy(tip_x + 1.5, track_cy),
                                        vec![
                                            GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                                            GradientStop::new(0.45, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], (tip_alpha as f32 * 0.55) as u8)),
                                            GradientStop::new(1.0, Color::from_rgba8(ac_pale[0], ac_pale[1], ac_pale[2], tip_alpha)),
                                        ],
                                        SpreadMode::Pad,
                                        Transform::identity(),
                                    ) {
                                        let cone_paint = Paint {
                                            shader: cone_shader,
                                            anti_alias: true,
                                            ..Default::default()
                                        };
                                        pixmap.fill_path(&cone_p, &cone_paint, FillRule::Winding, ui_transform(), Some(&pill_mask));
                                    }
                                }
                            }

                            // Soft radial bloom right around the glowing white tip
                            if let Some(tip_halo) = rounded_rect(tip_x - 13.0, track_cy - 11.0, 24.0, 22.0, 11.0) {
                                let tip_a = (if scrubbing.is_some() { 135.0 } else { 95.0 } * comet_mul).min(220.0) as u8;
                                let halo_mid_a = (42.0 * comet_mul).min(120.0) as u8;
                                if let Some(halo_shader) = RadialGradient::new(
                                    SkiaPoint::from_xy(tip_x - 2.0, track_cy),
                                    1.0,
                                    SkiaPoint::from_xy(tip_x - 2.0, track_cy),
                                    11.0,
                                    vec![
                                        GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, tip_a)),
                                        GradientStop::new(0.45, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], halo_mid_a)),
                                        GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                                    ],
                                    SpreadMode::Pad,
                                    Transform::identity(),
                                ) {
                                    let halo_paint = Paint {
                                        shader: halo_shader,
                                        anti_alias: true,
                                        ..Default::default()
                                    };
                                    pixmap.fill_path(&tip_halo, &halo_paint, FillRule::Winding, ui_transform(), Some(&pill_mask));
                                }
                            }
                        }

                        if let Some(fg_track) = rounded_rect(track_x, bar_y, fill_w, bar_h, bar_r) {
                            let bar_shader = LinearGradient::new(
                                SkiaPoint::from_xy(track_x, track_y),
                                SkiaPoint::from_xy(tip_x, track_y),
                                vec![
                                    GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], 245)),
                                    GradientStop::new(0.58, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 252)),
                                    GradientStop::new(0.86, Color::from_rgba8(ac_pale[0], ac_pale[1], ac_pale[2], 255)),
                                    GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 255)),
                                ],
                                SpreadMode::Pad,
                                Transform::identity(),
                            )
                            .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(ac[0], ac[1], ac[2], 245)));
                            let fill_paint = Paint {
                                shader: bar_shader,
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&fg_track, &fill_paint, FillRule::Winding, ui_transform(), None);

                            // Chasing-light shimmer traveling along active progress bar
                            if media.is_playing && fill_w > 18.0 {
                                let band_w = (fill_w * 0.45).max(18.0);
                                let sweep = (elapsed * 0.55).fract();
                                let center_x = track_x - band_w * 0.5 + sweep * (fill_w + band_w);
                                if let Some(chase_shader) = LinearGradient::new(
                                    SkiaPoint::from_xy(center_x - band_w * 0.5, track_y),
                                    SkiaPoint::from_xy(center_x + band_w * 0.5, track_y),
                                    vec![
                                        GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 0)),
                                        GradientStop::new(0.5, Color::from_rgba8(255, 255, 255, 115)),
                                        GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
                                    ],
                                    SpreadMode::Pad,
                                    Transform::identity(),
                                ) {
                                    let chase_paint = Paint {
                                        shader: chase_shader,
                                        anti_alias: true,
                                        ..Default::default()
                                    };
                                    pixmap.fill_path(&fg_track, &chase_paint, FillRule::Winding, ui_transform(), None);
                                }
                            }
                        }
                    }
                }

                for r in [prev_rect, play_rect, next_rect] {
                    let alpha = if r.contains(local_x, local_y) { 42 } else { 22 };
                    let pill_btn = Paint {
                        shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, alpha)),
                        anti_alias: true,
                        ..Default::default()
                    };
                    if let Some(p) = rounded_rect(r.x, r.y, r.w, r.h, 14.0) {
                        pixmap.fill_path(&p, &pill_btn, FillRule::Winding, ui_transform(), None);
                    }
                }

                let icon_paint = Paint {
                    shader: Shader::SolidColor(Color::from_rgba8(240, 240, 245, 255)),
                    anti_alias: true,
                    ..Default::default()
                };
                draw_prev_icon(&mut pixmap, prev_rect.x + prev_rect.w * 0.5, prev_rect.y + prev_rect.h * 0.5, 11.0, &icon_paint);
                if media.is_playing {
                    draw_pause_icon(&mut pixmap, play_rect.x + play_rect.w * 0.5, play_rect.y + play_rect.h * 0.5, 12.0, &icon_paint);
                } else {
                    draw_play_icon(&mut pixmap, play_rect.x + play_rect.w * 0.5, play_rect.y + play_rect.h * 0.5, 12.0, &icon_paint);
                }
                draw_next_icon(&mut pixmap, next_rect.x + next_rect.w * 0.5, next_rect.y + next_rect.h * 0.5, 11.0, &icon_paint);

                let active_out_name = audio
                    .devices
                    .iter()
                    .find(|d| d.is_default)
                    .map(|d| d.name.as_str())
                    .unwrap_or("");
                if cfg.show_audio_output_btn {
                    let out_hovered = output_rect.contains(local_x, local_y);
                    let out_bg = if output_open {
                        Color::from_rgba8(147, 197, 253, 52)
                    } else if out_hovered {
                        Color::from_rgba8(255, 255, 255, 40)
                    } else {
                        Color::from_rgba8(255, 255, 255, 22)
                    };
                    if let Some(p) = rounded_rect(output_rect.x, output_rect.y, output_rect.w, output_rect.h, 12.0) {
                        let out_paint = Paint {
                            shader: Shader::SolidColor(out_bg),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&p, &out_paint, FillRule::Winding, ui_transform(), None);
                    }
                    let out_icon_rgba = if output_open {
                        [191, 219, 254, 255]
                    } else {
                        [225, 228, 238, 245]
                    };
                    icons::draw_output_device_icon(
                        &mut pixmap,
                        active_out_name,
                        output_rect.x + output_rect.w * 0.5,
                        output_rect.y + output_rect.h * 0.5,
                        14.0,
                        out_icon_rgba,
                    );
                }

                // Improved bottom-row notification button beside audio output
                let has_notifs = !notifs.items.is_empty();
                if cfg.enable_notifications {
                    let nb_hovered = notif_btn_rect.contains(local_x, local_y);
                    let nb_bg = if notifs_open {
                        Color::from_rgba8(251, 191, 36, 54)
                    } else if nb_hovered {
                        Color::from_rgba8(255, 255, 255, 42)
                    } else if has_notifs {
                        Color::from_rgba8(251, 191, 36, 26)
                    } else {
                        Color::from_rgba8(255, 255, 255, 22)
                    };
                    if let Some(nb) = rounded_rect(notif_btn_rect.x, notif_btn_rect.y, notif_btn_rect.w, notif_btn_rect.h, 12.0) {
                        let nb_paint = Paint {
                            shader: Shader::SolidColor(nb_bg),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&nb, &nb_paint, FillRule::Winding, ui_transform(), None);

                        if notifs_open || unseen_count > 0 || nb_hovered {
                            let rim_c = if notifs_open || unseen_count > 0 {
                                Color::from_rgba8(251, 191, 36, 125)
                            } else {
                                Color::from_rgba8(255, 255, 255, 55)
                            };
                            let nb_stroke = Paint {
                                shader: Shader::SolidColor(rim_c),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.stroke_path(&nb, &nb_stroke, &Stroke { width: 1.0, ..Default::default() }, ui_transform(), None);
                        }
                    }
                    let bell_rgba = if notifs_open || has_notifs {
                        [253, 214, 105, 255]
                    } else {
                        [220, 224, 236, 240]
                    };
                    if has_notifs {
                        icons::draw_bell_icon(&mut pixmap, notif_btn_rect.x + 13.0, notif_btn_rect.y + 12.0, 12.0, bell_rgba);
                        let c_txt = format!("{}", notifs.items.len().min(99));
                        draw_text(&mut pixmap, &font, &c_txt, 11.0, notif_btn_rect.x + 22.0, notif_btn_rect.y + 15.8, notif_btn_rect.x + notif_btn_rect.w - 4.0, [254, 230, 145]);
                    } else {
                        icons::draw_bell_icon(&mut pixmap, notif_btn_rect.x + notif_btn_rect.w * 0.5, notif_btn_rect.y + 12.0, 12.5, bell_rgba);
                    }
                    if unseen_count > 0 && !notifs_open {
                        if let Some(u_dot) = rounded_rect(notif_btn_rect.x + notif_btn_rect.w - 7.0, notif_btn_rect.y + 2.0, 5.5, 5.5, 2.75) {
                            let ud_paint = Paint {
                                shader: Shader::SolidColor(Color::from_rgba8(251, 146, 60, 255)),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&u_dot, &ud_paint, FillRule::Winding, ui_transform(), None);
                        }
                    }
                }

                if show_source {
                    let badge_alpha = if media.source_count > 1 && source_rect.contains(local_x, local_y) {
                        40
                    } else {
                        22
                    };
                    if let Some(badge) = rounded_rect(source_rect.x, source_rect.y, source_rect.w, source_rect.h, 12.0) {
                        let badge_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, badge_alpha)),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&badge, &badge_paint, FillRule::Winding, ui_transform(), None);
                    }
                    let icon_cx = if media.source_count > 1 {
                        source_rect.x + 13.0
                    } else {
                        source_rect.x + source_rect.w * 0.5
                    };
                    icons::draw_source_icon(&mut pixmap, &media.source_app, icon_cx, source_rect.y + source_rect.h * 0.5, 14.5);
                    if !count_label.is_empty() {
                        draw_text(&mut pixmap, &font, &count_label, 10.0, source_rect.x + 23.0, source_rect.y + 15.5, source_rect.x + source_rect.w - 4.0, [195, 200, 212]);
                    }
                }

                if output_open && height_s.val > 140.0 {
                    if let Some(sep) = rounded_rect(px + 18.0, py + 126.0, width_s.val - 36.0, 1.0, 0.5) {
                        let sep_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 24)),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&sep, &sep_paint, FillRule::Winding, ui_transform(), None);
                    }

                    // Master volume slider + mute toggle
                    let mute_hovered = vol_mute_rect.contains(local_x, local_y);
                    if let Some(mp) = rounded_rect(vol_mute_rect.x, vol_mute_rect.y, vol_mute_rect.w, vol_mute_rect.h, 8.0) {
                        let mp_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, if mute_hovered { 36 } else { 14 })),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&mp, &mp_paint, FillRule::Winding, ui_transform(), None);
                    }
                    let is_muted = audio.muted || audio.volume <= 0.005;
                    let m_rgba = if is_muted { [248, 113, 113, 255] } else { [ac_pale[0], ac_pale[1], ac_pale[2], 245] };
                    if is_muted {
                        icons::draw_muted_speaker_icon(&mut pixmap, vol_mute_rect.x + vol_mute_rect.w * 0.5, vol_mute_rect.y + vol_mute_rect.h * 0.5, 13.0, m_rgba);
                    } else {
                        icons::draw_output_device_icon(&mut pixmap, active_out_name, vol_mute_rect.x + vol_mute_rect.w * 0.5, vol_mute_rect.y + vol_mute_rect.h * 0.5, 13.0, m_rgba);
                    }

                    let v_h = if vol_scrubbing.is_some() || vol_hovered { 6.0 } else { 4.8 };
                    let v_y = vol_track_y + 2.4 - v_h * 0.5;
                    if let Some(vbg) = rounded_rect(vol_track_x, v_y, vol_track_w, v_h, v_h * 0.5) {
                        let vbg_p = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, if vol_hovered || vol_scrubbing.is_some() { 42 } else { 30 })),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&vbg, &vbg_p, FillRule::Winding, ui_transform(), None);
                    }
                    let cur_v = vol_scrubbing.unwrap_or_else(|| if audio.muted { 0.0 } else { audio.volume.clamp(0.0, 1.0) });
                    if cur_v > 0.005 {
                        let vfw = (vol_track_w * cur_v).max(v_h);
                        if let Some(vfg) = rounded_rect(vol_track_x, v_y, vfw, v_h, v_h * 0.5) {
                            let vsh = LinearGradient::new(
                                SkiaPoint::from_xy(vol_track_x, v_y),
                                SkiaPoint::from_xy(vol_track_x + vfw, v_y),
                                vec![
                                    GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], 245)),
                                    GradientStop::new(0.75, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 252)),
                                    GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 255)),
                                ],
                                SpreadMode::Pad,
                                Transform::identity(),
                            )
                            .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(ac[0], ac[1], ac[2], 245)));
                            let vfg_p = Paint {
                                shader: vsh,
                                anti_alias: true,
                                ..Default::default()
                            };
                            pixmap.fill_path(&vfg, &vfg_p, FillRule::Winding, ui_transform(), None);
                        }
                    }

                    let v_txt = if audio.muted && vol_scrubbing.is_none() {
                        "Mute".to_string()
                    } else {
                        format!("{}%", (cur_v * 100.0).round() as u32)
                    };
                    let vw = measure_text_width(&font, &v_txt, 10.5);
                    draw_text(&mut pixmap, &font, &v_txt, 10.5, px + width_s.val - 16.0 - vw, vol_track_y + 6.0, px + width_s.val - 12.0, [215, 220, 232]);

                    if visible_devices.is_empty() {
                        draw_text(&mut pixmap, &font, "No audio output devices", 11.5, px + 20.0, list_top + 16.0, px + width_s.val - 20.0, [155, 158, 170]);
                    } else {
                        for (i, dev) in visible_devices.iter().enumerate() {
                            let row_y = list_top + i as f32 * 26.0;
                            if row_y + 24.0 > py + height_s.val - 4.0 {
                                break;
                            }
                            let row_rect = RectF {
                                x: px + 14.0,
                                y: row_y,
                                w: width_s.val - 28.0,
                                h: 24.0,
                            };
                            let row_hovered = row_rect.contains(local_x, local_y);
                            let row_bg = if dev.is_default {
                                Some(Color::from_rgba8(147, 197, 253, if row_hovered { 46 } else { 32 }))
                            } else if row_hovered {
                                Some(Color::from_rgba8(255, 255, 255, 24))
                            } else {
                                None
                            };
                            if let Some(bg) = row_bg {
                                if let Some(p) = rounded_rect(row_rect.x, row_rect.y, row_rect.w, row_rect.h, 10.0) {
                                    let p_paint = Paint {
                                        shader: Shader::SolidColor(bg),
                                        anti_alias: true,
                                        ..Default::default()
                                    };
                                    pixmap.fill_path(&p, &p_paint, FillRule::Winding, ui_transform(), None);
                                }
                            }

                            let icon_rgba = if dev.is_default {
                                [147, 197, 253, 255]
                            } else {
                                [200, 204, 214, 225]
                            };
                            icons::draw_output_device_icon(
                                &mut pixmap,
                                &dev.name,
                                row_rect.x + 15.0,
                                row_rect.y + 12.0,
                                13.0,
                                icon_rgba,
                            );

                            let text_rgb = if dev.is_default { [242, 245, 252] } else { [198, 202, 212] };
                            draw_text(
                                &mut pixmap,
                                &font,
                                &dev.name,
                                11.5,
                                row_rect.x + 29.0,
                                row_rect.y + 16.0,
                                row_rect.x + row_rect.w - 24.0,
                                text_rgb,
                            );

                            if dev.is_default {
                                icons::draw_check_icon(
                                    &mut pixmap,
                                    row_rect.x + row_rect.w - 13.0,
                                    row_rect.y + 12.0,
                                    10.5,
                                    [147, 197, 253, 255],
                                );
                            }
                        }
                        if audio.devices.len() > max_output_rows {
                            let track_h = (visible_devices.len() as f32 * 26.0 - 2.0).max(20.0);
                            let thumb_h = (track_h * (max_output_rows as f32 / audio.devices.len() as f32)).max(16.0);
                            let frac = if max_output_scroll > 0 { output_scroll as f32 / max_output_scroll as f32 } else { 0.0 };
                            let thumb_y = list_top + frac * (track_h - thumb_h);
                            if let Some(sb) = rounded_rect(px + width_s.val - 9.0, thumb_y, 3.0, thumb_h, 1.5) {
                                let sb_p = Paint {
                                    shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 75)),
                                    anti_alias: true,
                                    ..Default::default()
                                };
                                pixmap.fill_path(&sb, &sb_p, FillRule::Winding, ui_transform(), None);
                            }
                        }
                    }
                }
            }

            // Separate floating iOS-style notification cards below the compact island
            if !output_open && notifs_s.val > 0.02 {
                let n_prog = notifs_s.val.clamp(0.0, 1.0);
                let slide_y = (1.0 - n_prog) * -10.0;
                let glass_mul = cfg.glass_opacity.clamp(0.45, 1.0);
                let hdr_y = notif_hdr_y + slide_y;

                // Floating header pill ("Notifications · N") on left
                let hdr_txt = if !notifs.items.is_empty() {
                    format!("Notifications · {}", notifs.items.len())
                } else {
                    "Notifications".to_string()
                };
                let hdr_w = (measure_text_width(&font, &hdr_txt, 11.0) + 28.0).min(width_s.val - 76.0);
                if let Some(hp) = rounded_rect(px, hdr_y, hdr_w, 24.0, 12.0) {
                    let hp_fill = Paint {
                        shader: Shader::SolidColor(Color::from_rgba8(15, 18, 28, (230.0 * glass_mul * n_prog) as u8)),
                        anti_alias: true,
                        ..Default::default()
                    };
                    pixmap.fill_path(&hp, &hp_fill, FillRule::Winding, ui_transform(), None);
                    let hp_rim = Paint {
                        shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, (42.0 * n_prog) as u8)),
                        anti_alias: true,
                        ..Default::default()
                    };
                    pixmap.stroke_path(&hp, &hp_rim, &Stroke { width: 1.0, ..Default::default() }, ui_transform(), None);
                }
                if let Some(dot) = rounded_rect(px + 9.0, hdr_y + 8.5, 7.0, 7.0, 3.5) {
                    let dp = Paint {
                        shader: Shader::SolidColor(Color::from_rgba8(251, 191, 36, (235.0 * n_prog) as u8)),
                        anti_alias: true,
                        ..Default::default()
                    };
                    pixmap.fill_path(&dot, &dp, FillRule::Winding, ui_transform(), None);
                }
                draw_text(
                    &mut pixmap,
                    &font,
                    &hdr_txt,
                    11.0,
                    px + 20.0,
                    hdr_y + 15.5,
                    px + hdr_w - 6.0,
                    [
                        (212.0 * n_prog) as u8,
                        (218.0 * n_prog) as u8,
                        (232.0 * n_prog) as u8,
                    ],
                );

                // Floating "Clear all" pill on right
                if !notifs.items.is_empty() {
                    let cr = RectF { x: clear_rect.x, y: hdr_y, w: clear_rect.w, h: clear_rect.h };
                    let clr_hovered = notif_drawer_active && cr.contains(local_x, local_y);
                    if let Some(cp) = rounded_rect(cr.x, cr.y, cr.w, cr.h, 12.0) {
                        let cp_paint = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(
                                18,
                                21,
                                32,
                                ((if clr_hovered { 244.0 } else { 228.0 }) * glass_mul * n_prog) as u8,
                            )),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&cp, &cp_paint, FillRule::Winding, ui_transform(), None);
                        let cp_rim = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(
                                251,
                                191,
                                36,
                                ((if clr_hovered { 155.0 } else { 65.0 }) * n_prog) as u8,
                            )),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.stroke_path(&cp, &cp_rim, &Stroke { width: 1.0, ..Default::default() }, ui_transform(), None);
                    }
                    let cw = measure_text_width(&font, "Clear all", 10.5);
                    draw_text(
                        &mut pixmap,
                        &font,
                        "Clear all",
                        10.5,
                        cr.x + (cr.w - cw) * 0.5,
                        cr.y + 15.5,
                        cr.x + cr.w - 4.0,
                        if clr_hovered {
                            [254, 232, 168]
                        } else {
                            [(220.0 * n_prog) as u8, (224.0 * n_prog) as u8, (236.0 * n_prog) as u8]
                        },
                    );
                }

                // Separate intact floating iOS notification deck (back-to-front depth order, zero flat cuts)
                let card_r = (cfg.expanded_corner_radius - 8.0).clamp(14.0, 20.0);

                if notifs.items.is_empty() {
                    let cy_win = cards_top + slide_y;
                    let draw_empty = |pm: &mut Pixmap, ex: f32, ey: f32| {
                        if let Some(sh) = rounded_rect(ex - 1.0, ey + 1.5, width_s.val + 2.0, 50.0, card_r + 1.0) {
                            let sh_p = Paint {
                                shader: Shader::SolidColor(Color::from_rgba8(4, 6, 12, 68)),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pm.fill_path(&sh, &sh_p, FillRule::Winding, ui_transform(), None);
                        }
                        if let Some(cp) = rounded_rect(ex, ey, width_s.val, 48.0, card_r) {
                            let fill_p = Paint {
                                shader: Shader::SolidColor(Color::from_rgba8(16, 19, 29, (236.0 * glass_mul) as u8)),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pm.fill_path(&cp, &fill_p, FillRule::Winding, ui_transform(), None);
                            let rim_p = Paint {
                                shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 42)),
                                anti_alias: true,
                                ..Default::default()
                            };
                            pm.stroke_path(&cp, &rim_p, &Stroke { width: 1.05, ..Default::default() }, ui_transform(), None);
                        }
                        let empty_lbl = "No notifications";
                        let ew = measure_text_width(&font, empty_lbl, 12.0);
                        draw_text(
                            pm,
                            &font,
                            empty_lbl,
                            12.0,
                            ex + (width_s.val - ew) * 0.5,
                            ey + 28.0,
                            ex + width_s.val - 16.0,
                            [158, 164, 180],
                        );
                    };
                    if n_prog >= 0.99 {
                        draw_empty(&mut pixmap, px, cy_win);
                    } else {
                        notif_card_pm.fill(Color::TRANSPARENT);
                        draw_empty(&mut notif_card_pm, px, 8.0);
                        pixmap.draw_pixmap(
                            0,
                            ((cy_win - 8.0) * scale).round() as i32,
                            notif_card_pm.as_ref(),
                            &PixmapPaint { opacity: n_prog, ..Default::default() },
                            Transform::identity(),
                            None,
                        );
                    }
                } else {
                    for slot in &deck_slots {
                        let Some(item) = notifs.items.get(slot.idx) else {
                            continue;
                        };
                        let is_hov = hovered_card_idx == Some(slot.idx) && !slot.is_tucked_bottom;
                        let close_hov = is_hov
                            && slot.w_scale >= 0.94
                            && RectF {
                                x: slot.card_x + slot.card_w - 30.0,
                                y: slot.card_y + 18.0,
                                w: 20.0,
                                h: 20.0,
                            }
                            .contains(local_x, local_y);

                        if slot.alpha >= 0.99 {
                            draw_single_notif_card(
                                &mut pixmap,
                                &font,
                                item,
                                slot.card_x,
                                slot.card_y,
                                slot.card_w,
                                card_r,
                                glass_mul,
                                is_hov,
                                close_hov,
                            );
                        } else {
                            notif_card_pm.fill(Color::TRANSPARENT);
                            draw_single_notif_card(
                                &mut notif_card_pm,
                                &font,
                                item,
                                slot.card_x,
                                8.0,
                                slot.card_w,
                                card_r,
                                glass_mul,
                                is_hov,
                                close_hov,
                            );
                            pixmap.draw_pixmap(
                                0,
                                ((slot.card_y - 8.0) * scale).round() as i32,
                                notif_card_pm.as_ref(),
                                &PixmapPaint { opacity: slot.alpha, ..Default::default() },
                                Transform::identity(),
                                None,
                            );
                        }
                    }
                }

                // iOS-style floating right scrollbar indicator when > 3 cards
                if has_notif_bar {
                    let sb_y = cards_top + slide_y;
                    let thumb_h = (notif_view_h * (notif_view_h / raw_cards_h.max(1.0))).max(22.0);
                    let frac = if notif_scroll_max > 0.0 { notif_scroll_y / notif_scroll_max } else { 0.0 };
                    let thumb_y = sb_y + frac * (notif_view_h - thumb_h);
                    if let Some(sb) = rounded_rect(px + width_s.val - 3.5, thumb_y, 3.0, thumb_h, 1.5) {
                        let sb_p = Paint {
                            shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, (105.0 * n_prog) as u8)),
                            anti_alias: true,
                            ..Default::default()
                        };
                        pixmap.fill_path(&sb, &sb_p, FillRule::Winding, ui_transform(), None);
                    }
                }
            }

            copy_rgba_to_bgra(pixmap.data(), dib_slice);

            let pt_dst = POINT { x: win_x, y: win_y };
            let size_wnd = SIZE { cx: phys_w, cy: phys_h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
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

            let _ = DwmFlush();
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        if let Some(ico) = custom_icon {
            let _ = DestroyIcon(ico);
        }
        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }

    Ok(())
}
