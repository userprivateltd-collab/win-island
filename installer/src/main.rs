#![windows_subsystem = "windows"]

#[path = "../../src/ui_draw.rs"]
mod ui_draw;

use fontdue::{Font, FontSettings};
use std::ffi::c_void;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Pixmap, Point as SkiaPoint,
    RadialGradient, Shader, SpreadMode, Stroke, Transform,
};
use ui_draw::{
    draw_text, fill_rounded, measure_text_width, mix_white, rounded_rect, set_ui_scale,
    stroke_rounded, ui_transform, RectF,
};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, KEY_WRITE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_ESCAPE, VK_LBUTTON,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, LoadCursorW,
    LoadIconW, PeekMessageW, PostQuitMessage, RegisterClassExW, SendMessageW, SetCursor,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW, TranslateMessage,
    UpdateLayeredWindow, ICON_BIG, ICON_SMALL, IDC_ARROW, MSG, PM_REMOVE, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_MINIMIZE, SW_SHOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA, WM_CLOSE, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_QUIT, WM_SETCURSOR, WM_SETICON, WNDCLASSEXW,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
};

static PAYLOAD_EXE: &[u8] = include_bytes!("../../target/release/win_island.exe");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WIN_W: i32 = 660;
const WIN_H: i32 = 480;
const CARD_X: f32 = 10.0;
const CARD_Y: f32 = 10.0;
const CARD_W: f32 = 640.0;
const CARD_H: f32 = 460.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupScreen {
    Configure,
    Done,
    UninstallConfirm,
    UninstallDone,
}

struct InstallOptions {
    install_dir: PathBuf,
    desktop_shortcut: bool,
    start_menu_shortcuts: bool,
    auto_start: bool,
    launch_welcome: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(r"C:\Users\Public"));
        Self {
            install_dir: base.join("Programs").join("WinIsland"),
            desktop_shortcut: true,
            start_menu_shortcuts: true,
            auto_start: true,
            launch_welcome: true,
        }
    }
}

fn default_uninstall_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("win_island.exe").exists() {
                return parent.to_path_buf();
            }
        }
    }
    InstallOptions::default().install_dir
}

fn stop_running_island() {
    let _ = Command::new("taskkill")
        .args(["/IM", "win_island.exe", "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    thread::sleep(Duration::from_millis(250));
}

fn ps_escape(s: &str) -> String {
    s.replace('\'', "''")
}

fn create_shortcut(lnk_path: &Path, target_path: &Path, args: &str, desc: &str, icon_path: &Path) {
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut('{}'); \
         $s.TargetPath = '{}'; \
         $s.Arguments = '{}'; \
         $s.WorkingDirectory = '{}'; \
         $s.Description = '{}'; \
         $s.IconLocation = '{},0'; \
         $s.Save()",
        ps_escape(&lnk_path.to_string_lossy()),
        ps_escape(&target_path.to_string_lossy()),
        ps_escape(args),
        ps_escape(&target_path.parent().unwrap_or_else(|| Path::new(".")).to_string_lossy()),
        ps_escape(desc),
        ps_escape(&icon_path.to_string_lossy()),
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

fn desktop_shortcut_path() -> PathBuf {
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join("Desktop").join("Win Island.lnk")
}

fn start_menu_dir() -> PathBuf {
    let appdata = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Win Island")
}

fn set_reg_sz(hkey: HKEY, name: PCWSTR, val: &str) {
    let wide: Vec<u16> = std::ffi::OsStr::new(val).encode_wide().chain(Some(0)).collect();
    unsafe {
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        let _ = RegSetValueExW(hkey, name, Some(0), REG_SZ, Some(bytes));
    }
}

fn set_reg_dword(hkey: HKEY, name: PCWSTR, val: u32) {
    let bytes = val.to_le_bytes();
    unsafe {
        let _ = RegSetValueExW(hkey, name, Some(0), REG_DWORD, Some(&bytes));
    }
}

fn sync_startup_registry(enabled: bool, exe_path: &Path) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            if enabled {
                set_reg_sz(hkey, w!("WinIsland"), &format!("\"{}\" --autostart", exe_path.display()));
            } else {
                let _ = RegDeleteValueW(hkey, w!("WinIsland"));
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

fn register_uninstall_entry(install_dir: &Path, main_exe: &Path, setup_exe: &Path) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WinIsland"),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            set_reg_sz(hkey, w!("DisplayName"), "Win Island");
            set_reg_sz(hkey, w!("DisplayVersion"), "0.1.0");
            set_reg_sz(hkey, w!("Publisher"), "Win Island");
            set_reg_sz(hkey, w!("InstallLocation"), &install_dir.to_string_lossy());
            set_reg_sz(hkey, w!("DisplayIcon"), &main_exe.to_string_lossy());
            set_reg_sz(
                hkey,
                w!("UninstallString"),
                &format!("\"{}\" --uninstall", setup_exe.display()),
            );
            set_reg_dword(hkey, w!("NoModify"), 1);
            set_reg_dword(hkey, w!("NoRepair"), 1);
            let kb = ((PAYLOAD_EXE.len() + 1023) / 1024) as u32;
            set_reg_dword(hkey, w!("EstimatedSize"), kb);
            let _ = RegCloseKey(hkey);
        }
    }
}

fn remove_uninstall_entry() {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
            Some(0),
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteTreeW(hkey, w!("WinIsland"));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn pick_folder_dialog(initial: &Path) -> Option<PathBuf> {
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = 'Choose Win Island installation folder'; \
         $d.SelectedPath = '{}'; \
         if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.SelectedPath }}",
        ps_escape(&initial.to_string_lossy())
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-STA", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        None
    } else {
        let p = PathBuf::from(chosen);
        if p.file_name().and_then(|n| n.to_str()).unwrap_or("").eq_ignore_ascii_case("WinIsland") {
            Some(p)
        } else {
            Some(p.join("WinIsland"))
        }
    }
}

fn perform_install(opts: &InstallOptions) -> Result<PathBuf, String> {
    stop_running_island();

    fs::create_dir_all(&opts.install_dir)
        .map_err(|e| format!("Failed creating install folder: {e}"))?;

    let main_exe = opts.install_dir.join("win_island.exe");
    fs::write(&main_exe, PAYLOAD_EXE)
        .map_err(|e| format!("Failed writing win_island.exe: {e}"))?;

    let installed_setup = opts.install_dir.join("win_island_setup.exe");
    if let Ok(cur_exe) = std::env::current_exe() {
        if cur_exe != installed_setup {
            let _ = fs::copy(&cur_exe, &installed_setup);
        }
    }

    if opts.desktop_shortcut {
        create_shortcut(
            &desktop_shortcut_path(),
            &main_exe,
            "",
            "Win Island — Luminous Dynamic Island",
            &main_exe,
        );
    }

    if opts.start_menu_shortcuts {
        let sm = start_menu_dir();
        if let Some(programs_root) = sm.parent() {
            create_shortcut(
                &programs_root.join("Win Island.lnk"),
                &main_exe,
                "",
                "Win Island — Luminous Dynamic Island",
                &main_exe,
            );
        }
        create_shortcut(&sm.join("Win Island.lnk"), &main_exe, "", "Launch Win Island", &main_exe);
        create_shortcut(
            &sm.join("Win Island Control Panel.lnk"),
            &main_exe,
            "--settings",
            "Customize every Win Island setting",
            &main_exe,
        );
        create_shortcut(
            &sm.join("Win Island Welcome Guide.lnk"),
            &main_exe,
            "--welcome",
            "Open Win Island Welcome Screen",
            &main_exe,
        );
        create_shortcut(
            &sm.join("Uninstall Win Island.lnk"),
            &installed_setup,
            "--uninstall",
            "Uninstall Win Island",
            &installed_setup,
        );
    }

    sync_startup_registry(opts.auto_start, &main_exe);
    register_uninstall_entry(&opts.install_dir, &main_exe, &installed_setup);

    // Sync initial startup preference in config.ini without clobbering existing settings
    if let Ok(appdata) = std::env::var("APPDATA") {
        let cfg_dir = PathBuf::from(appdata).join("win_island");
        let _ = fs::create_dir_all(&cfg_dir);
        let cfg_path = cfg_dir.join("config.ini");
        if cfg_path.exists() {
            if let Ok(raw) = fs::read_to_string(&cfg_path) {
                let mut lines: Vec<String> = raw
                    .lines()
                    .filter(|l| !l.trim_start().starts_with("start_with_windows="))
                    .map(|l| l.to_string())
                    .collect();
                lines.push(format!("start_with_windows={}", opts.auto_start));
                let _ = fs::write(&cfg_path, lines.join("\n"));
            }
        } else {
            let _ = fs::write(
                &cfg_path,
                format!(
                    "# win_island configuration\nstart_with_windows={}\nwelcome_completed={}\n",
                    opts.auto_start, !opts.launch_welcome
                ),
            );
        }
    }

    Ok(main_exe)
}

fn perform_uninstall(install_dir: &Path) {
    stop_running_island();

    if let Ok(exe) = std::env::current_exe() {
        sync_startup_registry(false, &exe);
    }
    remove_uninstall_entry();

    let _ = fs::remove_file(desktop_shortcut_path());
    let sm = start_menu_dir();
    if let Some(programs_root) = sm.parent() {
        let _ = fs::remove_file(programs_root.join("Win Island.lnk"));
    }
    let _ = fs::remove_dir_all(&sm);

    let main_exe = install_dir.join("win_island.exe");
    let _ = fs::remove_file(&main_exe);

    // Schedule removal of the setup exe & empty directory after exiting
    let dir_str = install_dir.to_string_lossy().to_string();
    let _ = Command::new("cmd")
        .args([
            "/C",
            &format!("ping 127.0.0.1 -n 3 > nul & rmdir /S /Q \"{}\"", dir_str),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn launch_installed(exe: &Path, args: &[&str]) {
    let _ = Command::new(exe).args(args).spawn();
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

fn draw_checkbox(pixmap: &mut Pixmap, font: &Font, rect: RectF, label: &str, checked: bool, hovered: bool, ac: [u8; 3]) {
    fill_rounded(
        pixmap,
        rect,
        12.0,
        Color::from_rgba8(255, 255, 255, if hovered { 20 } else { 11 }),
    );
    stroke_rounded(
        pixmap,
        rect,
        12.0,
        1.0,
        Color::from_rgba8(255, 255, 255, if hovered { 38 } else { 18 }),
    );

    let box_r = RectF { x: rect.x + 12.0, y: rect.y + (rect.h - 18.0) * 0.5, w: 18.0, h: 18.0 };
    if checked {
        fill_rounded(pixmap, box_r, 5.5, Color::from_rgba8(ac[0], ac[1], ac[2], 240));
        fill_rounded(
            pixmap,
            RectF { x: box_r.x + 5.0, y: box_r.y + 5.0, w: 8.0, h: 8.0 },
            2.5,
            Color::from_rgba8(255, 255, 255, 245),
        );
    } else {
        fill_rounded(pixmap, box_r, 5.5, Color::from_rgba8(255, 255, 255, 18));
        stroke_rounded(pixmap, box_r, 5.5, 1.2, Color::from_rgba8(255, 255, 255, 72));
    }

    draw_text(
        pixmap,
        font,
        label,
        12.5,
        rect.x + 40.0,
        rect.y + rect.h * 0.5 + 4.5,
        rect.x + rect.w - 12.0,
        if checked { [242, 246, 252] } else { [186, 192, 206] },
    );
}

fn draw_close_x(pixmap: &mut Pixmap, cx: f32, cy: f32) {
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(cx - 4.0, cy - 4.0);
    pb.line_to(cx + 4.0, cy + 4.0);
    pb.move_to(cx + 4.0, cy - 4.0);
    pb.line_to(cx - 4.0, cy + 4.0);
    if let Some(p) = pb.finish() {
        let paint = Paint {
            shader: Shader::SolidColor(Color::from_rgba8(240, 242, 248, 240)),
            anti_alias: true,
            ..Default::default()
        };
        pixmap.stroke_path(
            &p,
            &paint,
            &Stroke { width: 1.5, line_cap: tiny_skia::LineCap::Round, ..Default::default() },
            ui_transform(),
            None,
        );
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = SetCurrentProcessExplicitAppUserModelID(w!("WinIsland.Setup"));
    }

    let args: Vec<String> = std::env::args().collect();
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case("--silent") || a.eq_ignore_ascii_case("/S"));
    let uninstall = args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall") || a.eq_ignore_ascii_case("/U"));

    if silent && uninstall {
        perform_uninstall(&default_uninstall_dir());
        return Ok(());
    }
    if silent {
        let opts = InstallOptions::default();
        if let Ok(exe) = perform_install(&opts) {
            if opts.launch_welcome {
                launch_installed(&exe, &["--welcome"]);
            } else {
                launch_installed(&exe, &["--no-welcome"]);
            }
        }
        return Ok(());
    }

    let font_bytes = fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .expect("Could not load C:\\Windows\\Fonts\\segoeui.ttf");
    let font = Font::from_bytes(font_bytes, FontSettings::default()).unwrap();

    let mut opts = InstallOptions::default();
    let mut screen = if uninstall {
        opts.install_dir = default_uninstall_dir();
        SetupScreen::UninstallConfirm
    } else {
        SetupScreen::Configure
    };
    let mut installed_exe: Option<PathBuf> = None;
    let mut error_msg: Option<String> = None;

    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("WinIslandSetupWindowClass");
        let app_icon = LoadIconW(Some(hinstance.into()), PCWSTR(1 as *const u16)).unwrap_or_default();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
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
            w!("Win Island Setup"),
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
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let alloc_setup_dib = |mem_dc: HDC, pw: i32, ph: i32| -> windows::core::Result<(HBITMAP, HGDIOBJ, &'static mut [u8])> {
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

        let (mut hbmp, old_obj, mut dib_slice) = alloc_setup_dib(mem_dc, phys_w, phys_h)?;
        let mut pixmap = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();
        let mut card_mask = Mask::new(phys_w as u32, phys_h as u32).unwrap();
        let mut dragging_win: Option<(i32, i32, i32, i32)> = None;
        let mut msg = MSG::default();
        let start = Instant::now();

        let ac = [96u8, 165, 250];
        let ac_bright = mix_white(ac, 0.45);

        'setup_loop: loop {
            let mut clicked_pos: Option<(f32, f32)> = None;
            let mut mouse_up = false;
            let mut close_now = false;

            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                match msg.message {
                    WM_QUIT => break 'setup_loop,
                    WM_LBUTTONDOWN => {
                        let mut c = POINT::default();
                        let _ = GetCursorPos(&mut c);
                        clicked_pos = Some(((c.x - win_x) as f32 / scale, (c.y - win_y) as f32 / scale));
                    }
                    WM_LBUTTONUP => mouse_up = true,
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
                break 'setup_loop;
            }
            if mouse_up || (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) == 0 {
                if dragging_win.take().is_some() {
                    let _ = ReleaseCapture();
                }
            }

            let cur_dpi = GetDpiForWindow(hwnd);
            let new_scale = if cur_dpi >= 96 { cur_dpi as f32 / 96.0 } else { scale };
            if (new_scale - scale).abs() > 0.01 {
                scale = new_scale;
                set_ui_scale(scale);
                phys_w = (WIN_W as f32 * scale).round() as i32;
                phys_h = (WIN_H as f32 * scale).round() as i32;
                let (new_hbmp, _, new_slice) = alloc_setup_dib(mem_dc, phys_w, phys_h)?;
                let _ = DeleteObject(hbmp.into());
                hbmp = new_hbmp;
                dib_slice = new_slice;
                pixmap = Pixmap::new(phys_w as u32, phys_h as u32).unwrap();
                card_mask = Mask::new(phys_w as u32, phys_h as u32).unwrap();
                let _ = SetWindowPos(hwnd, None, win_x, win_y, phys_w, phys_h, SWP_NOZORDER | SWP_NOACTIVATE);
            }

            let mut cur = POINT::default();
            let _ = GetCursorPos(&mut cur);
            let lx = (cur.x - win_x) as f32 / scale;
            let ly = (cur.y - win_y) as f32 / scale;

            if let Some((sx, sy, ox, oy)) = dragging_win {
                let nx = ox + (cur.x - sx);
                let ny = oy + (cur.y - sy);
                if (nx, ny) != (win_x, win_y) {
                    win_x = nx;
                    win_y = ny;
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

            let elapsed = start.elapsed().as_secs_f32();
            pixmap.fill(Color::TRANSPARENT);

            fill_rounded(
                &mut pixmap,
                RectF { x: CARD_X - 2.0, y: CARD_Y + 3.0, w: CARD_W + 4.0, h: CARD_H + 5.0 },
                24.0,
                Color::from_rgba8(3, 5, 10, 96),
            );

            if let Some(card_p) = rounded_rect(CARD_X, CARD_Y, CARD_W, CARD_H, 22.0) {
                let bg_sh = LinearGradient::new(
                    SkiaPoint::from_xy(CARD_X, CARD_Y),
                    SkiaPoint::from_xy(CARD_X, CARD_Y + CARD_H),
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(22, 26, 38, 248)),
                        GradientStop::new(0.5, Color::from_rgba8(14, 17, 26, 250)),
                        GradientStop::new(1.0, Color::from_rgba8(10, 12, 18, 252)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
                .unwrap_or_else(|| Shader::SolidColor(Color::from_rgba8(14, 17, 25, 250)));
                let paint = Paint { shader: bg_sh, anti_alias: true, ..Default::default() };
                pixmap.fill_path(&card_p, &paint, FillRule::Winding, ui_transform(), None);

                card_mask.clear();
                card_mask.fill_path(&card_p, FillRule::Winding, true, ui_transform());

                if let Some(glow) = RadialGradient::new(
                    SkiaPoint::from_xy(CARD_X + CARD_W * 0.78, CARD_Y + 38.0),
                    1.0,
                    SkiaPoint::from_xy(CARD_X + CARD_W * 0.78, CARD_Y + 38.0),
                    300.0,
                    vec![
                        GradientStop::new(0.0, Color::from_rgba8(ac[0], ac[1], ac[2], 36)),
                        GradientStop::new(1.0, Color::from_rgba8(ac[0], ac[1], ac[2], 0)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                ) {
                    let gp = Paint { shader: glow, anti_alias: true, ..Default::default() };
                    pixmap.fill_path(&card_p, &gp, FillRule::Winding, ui_transform(), Some(&card_mask));
                }

                let rim = Paint {
                    shader: Shader::SolidColor(Color::from_rgba8(255, 255, 255, 42)),
                    anti_alias: true,
                    ..Default::default()
                };
                pixmap.stroke_path(&card_p, &rim, &Stroke { width: 1.2, ..Default::default() }, ui_transform(), None);
            }

            let titlebar_rect = RectF { x: CARD_X, y: CARD_Y, w: CARD_W, h: 48.0 };
            fill_rounded(&mut pixmap, RectF { x: CARD_X + 18.0, y: CARD_Y + 19.0, w: 12.0, h: 12.0 }, 6.0, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 255));
            draw_text(&mut pixmap, &font, "Win Island Setup • v0.1.0", 13.5, CARD_X + 38.0, CARD_Y + 29.5, CARD_X + 440.0, [242, 245, 252]);

            let close_btn = RectF { x: CARD_X + CARD_W - 40.0, y: CARD_Y + 12.0, w: 26.0, h: 26.0 };
            let min_btn = RectF { x: CARD_X + CARD_W - 72.0, y: CARD_Y + 12.0, w: 26.0, h: 26.0 };
            fill_rounded(&mut pixmap, min_btn, 9.0, Color::from_rgba8(255, 255, 255, if min_btn.contains(lx, ly) { 38 } else { 18 }));
            fill_rounded(&mut pixmap, RectF { x: min_btn.x + 8.0, y: min_btn.y + 12.5, w: 10.0, h: 1.6 }, 0.8, Color::from_rgba8(225, 228, 238, 235));
            fill_rounded(&mut pixmap, close_btn, 9.0, Color::from_rgba8(239, 68, 68, if close_btn.contains(lx, ly) { 195 } else { 28 }));
            draw_close_x(&mut pixmap, close_btn.x + 13.0, close_btn.y + 13.0);

            fill_rounded(&mut pixmap, RectF { x: CARD_X + 16.0, y: CARD_Y + 48.0, w: CARD_W - 32.0, h: 1.0 }, 0.5, Color::from_rgba8(255, 255, 255, 20));

            let body_x = CARD_X + 24.0;
            let body_w = CARD_W - 48.0;

            match screen {
                SetupScreen::Configure => {
                    // Header hero
                    draw_text(&mut pixmap, &font, "Install Win Island", 20.0, body_x, CARD_Y + 84.0, body_x + body_w, [246, 248, 255]);
                    let mb = PAYLOAD_EXE.len() as f32 / (1024.0 * 1024.0);
                    let sub = format!("Luminous Dynamic Island, Media, Notifications & Full Control Panel ({mb:.1} MB)");
                    draw_text(&mut pixmap, &font, &sub, 12.0, body_x, CARD_Y + 104.0, body_x + body_w, [164, 170, 188]);

                    // Destination box
                    let dest_card = RectF { x: body_x, y: CARD_Y + 120.0, w: body_w, h: 64.0 };
                    fill_rounded(&mut pixmap, dest_card, 14.0, Color::from_rgba8(255, 255, 255, 11));
                    stroke_rounded(&mut pixmap, dest_card, 14.0, 1.0, Color::from_rgba8(255, 255, 255, 20));
                    draw_text(&mut pixmap, &font, "Installation Folder", 11.5, dest_card.x + 14.0, dest_card.y + 20.0, dest_card.x + 240.0, ac_bright);
                    let path_txt = opts.install_dir.to_string_lossy().into_owned();
                    draw_text(&mut pixmap, &font, &path_txt, 12.5, dest_card.x + 14.0, dest_card.y + 44.0, dest_card.x + dest_card.w - 116.0, [236, 240, 248]);

                    let browse_btn = RectF { x: dest_card.x + dest_card.w - 104.0, y: dest_card.y + 16.0, w: 90.0, h: 32.0 };
                    fill_rounded(&mut pixmap, browse_btn, 10.0, Color::from_rgba8(255, 255, 255, if browse_btn.contains(lx, ly) { 36 } else { 20 }));
                    stroke_rounded(&mut pixmap, browse_btn, 10.0, 1.0, Color::from_rgba8(255, 255, 255, 36));
                    draw_text(&mut pixmap, &font, "Browse...", 12.0, browse_btn.x + 20.0, browse_btn.y + 20.0, browse_btn.x + browse_btn.w - 6.0, [232, 236, 246]);

                    // Option checkboxes
                    let chk1 = RectF { x: body_x, y: CARD_Y + 196.0, w: body_w, h: 42.0 };
                    let chk2 = RectF { x: body_x, y: CARD_Y + 244.0, w: body_w, h: 42.0 };
                    let chk3 = RectF { x: body_x, y: CARD_Y + 292.0, w: body_w, h: 42.0 };
                    let chk4 = RectF { x: body_x, y: CARD_Y + 340.0, w: body_w, h: 42.0 };

                    draw_checkbox(&mut pixmap, &font, chk1, "Create Desktop shortcut", opts.desktop_shortcut, chk1.contains(lx, ly), ac);
                    draw_checkbox(&mut pixmap, &font, chk2, "Add Start Menu shortcuts (App, Control Panel & Uninstaller)", opts.start_menu_shortcuts, chk2.contains(lx, ly), ac);
                    draw_checkbox(&mut pixmap, &font, chk3, "Start Win Island automatically with Windows", opts.auto_start, chk3.contains(lx, ly), ac);
                    draw_checkbox(&mut pixmap, &font, chk4, "Launch Welcome Screen & Control Panel tour after setup", opts.launch_welcome, chk4.contains(lx, ly), ac);

                    if let Some(ref err) = error_msg {
                        draw_text(&mut pixmap, &font, err, 11.5, body_x, CARD_Y + 398.0, body_x + body_w, [252, 165, 165]);
                    }

                    // Footer buttons
                    let cancel_btn = RectF { x: body_x, y: CARD_Y + CARD_H - 54.0, w: 108.0, h: 38.0 };
                    fill_rounded(&mut pixmap, cancel_btn, 11.0, Color::from_rgba8(255, 255, 255, if cancel_btn.contains(lx, ly) { 32 } else { 18 }));
                    draw_text(&mut pixmap, &font, "Cancel", 12.5, cancel_btn.x + 34.0, cancel_btn.y + 23.0, cancel_btn.x + cancel_btn.w - 6.0, [215, 220, 232]);

                    let install_btn = RectF { x: body_x + body_w - 178.0, y: CARD_Y + CARD_H - 54.0, w: 178.0, h: 38.0 };
                    fill_rounded(&mut pixmap, install_btn, 11.0, Color::from_rgba8(ac[0], ac[1], ac[2], if install_btn.contains(lx, ly) { 112 } else { 78 }));
                    stroke_rounded(&mut pixmap, install_btn, 11.0, 1.2, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 210));
                    let ilbl = "Install Now";
                    let iw = measure_text_width(&font, ilbl, 13.0);
                    draw_text(&mut pixmap, &font, ilbl, 13.0, install_btn.x + (install_btn.w - iw) * 0.5, install_btn.y + 23.5, install_btn.x + install_btn.w - 8.0, [248, 252, 255]);

                    if let Some((cx, cy)) = clicked_pos {
                        if close_btn.contains(cx, cy) || cancel_btn.contains(cx, cy) {
                            break 'setup_loop;
                        } else if min_btn.contains(cx, cy) {
                            let _ = ShowWindow(hwnd, SW_MINIMIZE);
                        } else if browse_btn.contains(cx, cy) {
                            if let Some(p) = pick_folder_dialog(&opts.install_dir) {
                                opts.install_dir = p;
                            }
                        } else if chk1.contains(cx, cy) {
                            opts.desktop_shortcut = !opts.desktop_shortcut;
                        } else if chk2.contains(cx, cy) {
                            opts.start_menu_shortcuts = !opts.start_menu_shortcuts;
                        } else if chk3.contains(cx, cy) {
                            opts.auto_start = !opts.auto_start;
                        } else if chk4.contains(cx, cy) {
                            opts.launch_welcome = !opts.launch_welcome;
                        } else if install_btn.contains(cx, cy) {
                            match perform_install(&opts) {
                                Ok(exe) => {
                                    installed_exe = Some(exe);
                                    error_msg = None;
                                    screen = SetupScreen::Done;
                                }
                                Err(e) => error_msg = Some(e),
                            }
                        } else if titlebar_rect.contains(cx, cy) {
                            dragging_win = Some((cur.x, cur.y, win_x, win_y));
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
                SetupScreen::Done => {
                    let hero = RectF { x: body_x, y: CARD_Y + 78.0, w: body_w, h: 284.0 };
                    fill_rounded(&mut pixmap, hero, 18.0, Color::from_rgba8(255, 255, 255, 10));
                    stroke_rounded(&mut pixmap, hero, 18.0, 1.0, Color::from_rgba8(74, 222, 128, 105));

                    let pulse = (elapsed * 3.0).sin() * 0.5 + 0.5;
                    fill_rounded(&mut pixmap, RectF { x: hero.x + (hero.w - 48.0) * 0.5, y: hero.y + 34.0, w: 48.0, h: 48.0 }, 24.0, Color::from_rgba8(74, 222, 128, (55.0 + pulse * 25.0) as u8));
                    fill_rounded(&mut pixmap, RectF { x: hero.x + (hero.w - 22.0) * 0.5, y: hero.y + 47.0, w: 22.0, h: 22.0 }, 11.0, Color::from_rgba8(74, 222, 128, 245));

                    let title = "Win Island Installed Successfully";
                    let tw = measure_text_width(&font, title, 20.0);
                    draw_text(&mut pixmap, &font, title, 20.0, hero.x + (hero.w - tw) * 0.5, hero.y + 124.0, hero.x + hero.w - 16.0, [245, 248, 255]);

                    let loc = format!("Installed to {}", opts.install_dir.to_string_lossy());
                    let lw = measure_text_width(&font, &loc, 12.0);
                    draw_text(&mut pixmap, &font, &loc, 12.0, hero.x + (hero.w - lw) * 0.5, hero.y + 154.0, hero.x + hero.w - 16.0, [168, 176, 194]);

                    let tip = "Right-click the tray icon anytime or use Start Menu to open Control Panel.";
                    let tip_w = measure_text_width(&font, tip, 12.0);
                    draw_text(&mut pixmap, &font, tip, 12.0, hero.x + (hero.w - tip_w) * 0.5, hero.y + 186.0, hero.x + hero.w - 16.0, ac_bright);

                    let cp_btn = RectF { x: body_x, y: CARD_Y + CARD_H - 54.0, w: 186.0, h: 38.0 };
                    fill_rounded(&mut pixmap, cp_btn, 11.0, Color::from_rgba8(255, 255, 255, if cp_btn.contains(lx, ly) { 34 } else { 20 }));
                    stroke_rounded(&mut pixmap, cp_btn, 11.0, 1.0, Color::from_rgba8(255, 255, 255, 38));
                    draw_text(&mut pixmap, &font, "Launch Control Panel", 12.5, cp_btn.x + 28.0, cp_btn.y + 23.0, cp_btn.x + cp_btn.w - 8.0, [232, 238, 248]);

                    let finish_btn = RectF { x: body_x + body_w - 188.0, y: CARD_Y + CARD_H - 54.0, w: 188.0, h: 38.0 };
                    fill_rounded(&mut pixmap, finish_btn, 11.0, Color::from_rgba8(ac[0], ac[1], ac[2], if finish_btn.contains(lx, ly) { 112 } else { 78 }));
                    stroke_rounded(&mut pixmap, finish_btn, 11.0, 1.2, Color::from_rgba8(ac_bright[0], ac_bright[1], ac_bright[2], 210));
                    let flbl = if opts.launch_welcome { "Finish & Open Welcome" } else { "Finish & Launch" };
                    let fw = measure_text_width(&font, flbl, 12.5);
                    draw_text(&mut pixmap, &font, flbl, 12.5, finish_btn.x + (finish_btn.w - fw) * 0.5, finish_btn.y + 23.0, finish_btn.x + finish_btn.w - 6.0, [248, 252, 255]);

                    if let Some((cx, cy)) = clicked_pos {
                        if close_btn.contains(cx, cy) {
                            break 'setup_loop;
                        } else if min_btn.contains(cx, cy) {
                            let _ = ShowWindow(hwnd, SW_MINIMIZE);
                        } else if cp_btn.contains(cx, cy) {
                            if let Some(ref exe) = installed_exe {
                                launch_installed(exe, &["--settings"]);
                            }
                            break 'setup_loop;
                        } else if finish_btn.contains(cx, cy) {
                            if let Some(ref exe) = installed_exe {
                                if opts.launch_welcome {
                                    launch_installed(exe, &["--welcome"]);
                                } else {
                                    launch_installed(exe, &["--no-welcome"]);
                                }
                            }
                            break 'setup_loop;
                        } else if titlebar_rect.contains(cx, cy) {
                            dragging_win = Some((cur.x, cur.y, win_x, win_y));
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
                SetupScreen::UninstallConfirm => {
                    draw_text(&mut pixmap, &font, "Uninstall Win Island?", 20.0, body_x, CARD_Y + 96.0, body_x + body_w, [246, 248, 255]);
                    draw_text(&mut pixmap, &font, "This removes shortcuts, Windows startup entry, and program files.", 12.5, body_x, CARD_Y + 124.0, body_x + body_w, [168, 174, 192]);
                    let path_s = format!("Folder: {}", opts.install_dir.to_string_lossy());
                    draw_text(&mut pixmap, &font, &path_s, 12.0, body_x, CARD_Y + 156.0, body_x + body_w, [195, 200, 215]);

                    let keep_btn = RectF { x: body_x, y: CARD_Y + CARD_H - 54.0, w: 120.0, h: 38.0 };
                    fill_rounded(&mut pixmap, keep_btn, 11.0, Color::from_rgba8(255, 255, 255, if keep_btn.contains(lx, ly) { 32 } else { 18 }));
                    draw_text(&mut pixmap, &font, "Cancel", 12.5, keep_btn.x + 40.0, keep_btn.y + 23.0, keep_btn.x + keep_btn.w - 6.0, [225, 230, 242]);

                    let rem_btn = RectF { x: body_x + body_w - 160.0, y: CARD_Y + CARD_H - 54.0, w: 160.0, h: 38.0 };
                    fill_rounded(&mut pixmap, rem_btn, 11.0, Color::from_rgba8(239, 68, 68, if rem_btn.contains(lx, ly) { 100 } else { 65 }));
                    stroke_rounded(&mut pixmap, rem_btn, 11.0, 1.1, Color::from_rgba8(248, 113, 113, 190));
                    draw_text(&mut pixmap, &font, "Uninstall Now", 12.5, rem_btn.x + 38.0, rem_btn.y + 23.0, rem_btn.x + rem_btn.w - 8.0, [254, 218, 218]);

                    if let Some((cx, cy)) = clicked_pos {
                        if close_btn.contains(cx, cy) || keep_btn.contains(cx, cy) {
                            break 'setup_loop;
                        } else if min_btn.contains(cx, cy) {
                            let _ = ShowWindow(hwnd, SW_MINIMIZE);
                        } else if rem_btn.contains(cx, cy) {
                            perform_uninstall(&opts.install_dir);
                            screen = SetupScreen::UninstallDone;
                        } else if titlebar_rect.contains(cx, cy) {
                            dragging_win = Some((cur.x, cur.y, win_x, win_y));
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
                SetupScreen::UninstallDone => {
                    draw_text(&mut pixmap, &font, "Win Island Uninstalled", 20.0, body_x, CARD_Y + 120.0, body_x + body_w, [246, 248, 255]);
                    draw_text(&mut pixmap, &font, "All shortcuts, startup keys, and program files were removed.", 12.5, body_x, CARD_Y + 150.0, body_x + body_w, [168, 174, 192]);
                    let done_btn = RectF { x: body_x + body_w - 120.0, y: CARD_Y + CARD_H - 54.0, w: 120.0, h: 38.0 };
                    fill_rounded(&mut pixmap, done_btn, 11.0, Color::from_rgba8(ac[0], ac[1], ac[2], if done_btn.contains(lx, ly) { 105 } else { 72 }));
                    draw_text(&mut pixmap, &font, "Close", 12.5, done_btn.x + 43.0, done_btn.y + 23.0, done_btn.x + done_btn.w - 8.0, [245, 250, 255]);

                    if let Some((cx, cy)) = clicked_pos {
                        if close_btn.contains(cx, cy) || done_btn.contains(cx, cy) {
                            break 'setup_loop;
                        } else if titlebar_rect.contains(cx, cy) {
                            dragging_win = Some((cur.x, cur.y, win_x, win_y));
                            let _ = SetCapture(hwnd);
                        }
                    }
                }
            }

            let src = pixmap.data();
            for (dst_px, src_px) in dib_slice.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst_px[0] = src_px[2];
                dst_px[1] = src_px[1];
                dst_px[2] = src_px[0];
                dst_px[3] = src_px[3];
            }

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

            if dragging_win.is_some() {
                let _ = DwmFlush();
            } else {
                thread::sleep(Duration::from_millis(16));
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
