use std::ffi::c_void;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::{w, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, ShellExecuteW, AO_NONE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow,
    ShowWindow, GWL_EXSTYLE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL, WS_EX_TOOLWINDOW,
};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapBounds, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat,
    BitmapTransform, ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::IRandomAccessStreamReference;

pub const DEFAULT_ACCENT: [u8; 3] = [147, 197, 253];
pub const THUMB_SIZE: u32 = 40;

#[derive(Clone)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub source_app: String,
    pub is_playing: bool,
    pub active: bool,
    pub progress: f32,
    pub position_secs: u64,
    pub duration_secs: u64,
    pub source_count: usize,
    pub source_index: usize,
    pub thumb_rgba: Option<Arc<Vec<u8>>>,
    pub accent_rgb: [u8; 3],
}

impl Default for MediaState {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            source_app: String::new(),
            is_playing: false,
            active: false,
            progress: 0.0,
            position_secs: 0,
            duration_secs: 0,
            source_count: 0,
            source_index: 0,
            thumb_rgba: None,
            accent_rgb: DEFAULT_ACCENT,
        }
    }
}

pub enum MediaCmd {
    TogglePlayPause,
    Next,
    Prev,
    CycleSource,
    SeekFraction(f32),
    OpenSourceApp,
}

fn candidate_exes_for_source(raw_id: &str, source_app: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lower_raw = raw_id.to_lowercase();
    let lower_app = source_app.to_lowercase();

    let push_unique = |list: &mut Vec<String>, s: &str| {
        if !s.is_empty() && !list.iter().any(|x| x == s) {
            list.push(s.to_string());
        }
    };

    if lower_raw.contains("spotify") || lower_app == "spotify" {
        push_unique(&mut out, "spotify.exe");
    } else if lower_raw.contains("applemusic") || lower_raw.contains("itunes") || lower_app == "apple music" {
        push_unique(&mut out, "applemusic.exe");
        push_unique(&mut out, "itunes.exe");
    } else if lower_raw.contains("tidal") || lower_app == "tidal" {
        push_unique(&mut out, "tidal.exe");
    } else if lower_raw.contains("brave") || lower_app == "brave" {
        push_unique(&mut out, "brave.exe");
    } else if lower_raw.contains("msedge") || lower_app == "edge" {
        push_unique(&mut out, "msedge.exe");
    } else if lower_raw.contains("chrome") || lower_app == "chrome" {
        push_unique(&mut out, "chrome.exe");
    } else if lower_raw.contains("firefox") || lower_app == "firefox" || lower_raw.starts_with("308046b0af4a39cb") {
        push_unique(&mut out, "firefox.exe");
    } else if lower_raw.contains("opera") || lower_app == "opera" {
        push_unique(&mut out, "opera.exe");
    } else if lower_raw.contains("discord") || lower_app == "discord" {
        push_unique(&mut out, "discord.exe");
    } else if lower_raw.contains("vlc") || lower_app == "vlc" {
        push_unique(&mut out, "vlc.exe");
    } else if lower_raw.contains("foobar") || lower_app == "foobar2000" {
        push_unique(&mut out, "foobar2000.exe");
    } else if lower_raw.contains("mpv") || lower_app == "mpv" {
        push_unique(&mut out, "mpv.exe");
    }

    if let Some(fname) = lower_raw.rsplit('\\').next() {
        let base = fname.split('!').next().unwrap_or(fname).trim();
        if base.ends_with(".exe") {
            push_unique(&mut out, base);
        } else if !base.is_empty() && !base.contains('_') && !base.contains('.') {
            push_unique(&mut out, &format!("{base}.exe"));
        }
    }
    if !lower_app.is_empty() && lower_app != "media" {
        let compact = lower_app.replace(' ', "");
        push_unique(&mut out, &format!("{compact}.exe"));
    }
    out
}

struct WindowSearchCtx {
    self_pid: u32,
    candidates: Vec<String>,
    source_lower: String,
    title_lower: String,
    best_hwnd: HWND,
    best_score: i32,
}

unsafe extern "system" fn enum_media_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut WindowSearchCtx);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.self_pid {
        return BOOL(1);
    }

    let mut exe_name = String::new();
    if let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(proc_h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            if let Some(f) = full.rsplit('\\').next() {
                exe_name = f.to_lowercase();
            }
        }
        let _ = CloseHandle(proc_h);
    }
    if exe_name.is_empty() {
        return BOOL(1);
    }

    let tlen = GetWindowTextLengthW(hwnd);
    if tlen <= 0 {
        return BOOL(1);
    }
    let mut tbuf = vec![0u16; (tlen + 1) as usize];
    let copied = GetWindowTextW(hwnd, &mut tbuf);
    let win_title = String::from_utf16_lossy(&tbuf[..copied.max(0) as usize]).to_lowercase();
    if win_title.is_empty() {
        return BOOL(1);
    }

    let mut score = 0i32;
    if ctx.candidates.iter().any(|c| c == &exe_name) {
        score += 50;
        if !ctx.title_lower.is_empty() && win_title.contains(&ctx.title_lower) {
            score += 100;
        }
        if !ctx.source_lower.is_empty() && win_title.contains(&ctx.source_lower) {
            score += 15;
        }
    } else if exe_name == "applicationframehost.exe" {
        if !ctx.title_lower.is_empty() && win_title.contains(&ctx.title_lower) {
            score += 80;
        } else if !ctx.source_lower.is_empty() && win_title.contains(&ctx.source_lower) {
            score += 40;
        }
    }

    if score > ctx.best_score {
        ctx.best_score = score;
        ctx.best_hwnd = hwnd;
    }
    BOOL(1)
}

fn focus_hwnd(target: HWND) {
    unsafe {
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        } else {
            let _ = ShowWindow(target, SW_SHOW);
        }
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let target_tid = GetWindowThreadProcessId(target, None);
        let cur_tid = GetCurrentThreadId();
        let attach_fg = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let attach_tgt = target_tid != 0
            && target_tid != cur_tid
            && target_tid != fg_tid
            && AttachThreadInput(cur_tid, target_tid, true).as_bool();

        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);

        if attach_tgt {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attach_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

pub fn open_media_source_app(raw_id: &str, source_app: &str, track_title: &str) {
    unsafe {
        // Store / packaged UWP apps (Spotify Store, Apple Music, Media Player) activate cleanly via AUMID
        if raw_id.contains('!') {
            if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
                &ApplicationActivationManager,
                None,
                CLSCTX_ALL,
            ) {
                let wide_id = HSTRING::from(raw_id);
                if mgr.ActivateApplication(&wide_id, PCWSTR::null(), AO_NONE).is_ok() {
                    return;
                }
            }
            let apps_folder = HSTRING::from(format!("shell:AppsFolder\\{raw_id}"));
            let res = ShellExecuteW(
                None,
                w!("open"),
                &apps_folder,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) > 32 {
                return;
            }
        }

        let candidates = candidate_exes_for_source(raw_id, source_app);
        let mut ctx = WindowSearchCtx {
            self_pid: GetCurrentProcessId(),
            candidates: candidates.clone(),
            source_lower: source_app.to_lowercase(),
            title_lower: track_title.to_lowercase(),
            best_hwnd: HWND::default(),
            best_score: 0,
        };
        let _ = EnumWindows(
            Some(enum_media_window_proc),
            LPARAM(&mut ctx as *mut WindowSearchCtx as isize),
        );
        if !ctx.best_hwnd.0.is_null() {
            focus_hwnd(ctx.best_hwnd);
            return;
        }

        if !raw_id.is_empty() {
            if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
                &ApplicationActivationManager,
                None,
                CLSCTX_ALL,
            ) {
                let wide_id = HSTRING::from(raw_id);
                if mgr.ActivateApplication(&wide_id, PCWSTR::null(), AO_NONE).is_ok() {
                    return;
                }
            }
            let raw_h = HSTRING::from(raw_id);
            let res = ShellExecuteW(
                None,
                w!("open"),
                &raw_h,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) > 32 {
                return;
            }
        }

        for exe in &candidates {
            let exe_h = HSTRING::from(exe.as_str());
            let res = ShellExecuteW(
                None,
                w!("open"),
                &exe_h,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) > 32 {
                return;
            }
        }

        if source_app.eq_ignore_ascii_case("Spotify") {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                w!("spotify:"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

fn friendly_source_name(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("spotify") {
        "Spotify".to_string()
    } else if lower.contains("applemusic") || lower.contains("itunes") {
        "Apple Music".to_string()
    } else if lower.contains("tidal") {
        "Tidal".to_string()
    } else if lower.contains("brave") {
        "Brave".to_string()
    } else if lower.contains("chrome") {
        "Chrome".to_string()
    } else if lower.contains("msedge") || lower.contains("edge") {
        "Edge".to_string()
    } else if lower.contains("firefox") {
        "Firefox".to_string()
    } else if lower.contains("opera") {
        "Opera".to_string()
    } else if lower.contains("discord") {
        "Discord".to_string()
    } else if lower.contains("vlc") {
        "VLC".to_string()
    } else if lower.contains("foobar") {
        "foobar2000".to_string()
    } else if lower.contains("mpv") {
        "mpv".to_string()
    } else if lower.contains("music") || lower.contains("zune") {
        "Music".to_string()
    } else {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            "Media".to_string()
        } else {
            let base = trimmed.rsplit('\\').next().unwrap_or(trimmed);
            let base = base.split('!').next().unwrap_or(base);
            let base = base.strip_suffix(".exe").unwrap_or(base);
            let base = base.split('_').next().unwrap_or(base);
            let base = base.rsplit('.').next().unwrap_or(base);
            if base.is_empty() {
                "Media".to_string()
            } else {
                base.to_string()
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct SessionKey {
    raw_id: String,
    occurrence: usize,
}

struct SessionSnapshot {
    session: windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    key: SessionKey,
    thumb_ref: Option<IRandomAccessStreamReference>,
    state: MediaState,
}

fn extract_accent_color(pixels: &[u8]) -> [u8; 3] {
    let mut r_sum = 0.0f64;
    let mut g_sum = 0.0f64;
    let mut b_sum = 0.0f64;
    let mut w_sum = 0.0f64;

    for px in pixels.chunks_exact(4) {
        let a = px[3] as f64;
        if a < 160.0 {
            continue;
        }
        // Un-premultiply for accurate saturation/luminance
        let scale = 255.0 / a;
        let r = (px[0] as f64 * scale).min(255.0);
        let g = (px[1] as f64 * scale).min(255.0);
        let b = (px[2] as f64 * scale).min(255.0);

        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = max_c - min_c;
        let lum = (r + g + b) / 3.0;
        if lum < 30.0 || lum > 238.0 {
            continue;
        }

        let w = (sat * sat) + 40.0;
        r_sum += r * w;
        g_sum += g * w;
        b_sum += b * w;
        w_sum += w;
    }

    if w_sum <= 0.0 {
        return DEFAULT_ACCENT;
    }

    let mut r = (r_sum / w_sum) as f32;
    let mut g = (g_sum / w_sum) as f32;
    let mut b = (b_sum / w_sum) as f32;

    // Lift overly dark accents so luminous glass highlights stay vibrant
    let peak = r.max(g).max(b);
    if peak > 1.0 && peak < 155.0 {
        let boost = 155.0 / peak;
        r = (r * boost).min(255.0);
        g = (g * boost).min(255.0);
        b = (b * boost).min(255.0);
    }

    [r.round() as u8, g.round() as u8, b.round() as u8]
}

fn decode_thumbnail(thumb_ref: &IRandomAccessStreamReference) -> Option<(Arc<Vec<u8>>, [u8; 3])> {
    let stream = thumb_ref.OpenReadAsync().ok()?.join().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let src_w = decoder.PixelWidth().ok()?.max(1);
    let src_h = decoder.PixelHeight().ok()?.max(1);

    let (sw, sh) = if src_w >= src_h {
        let w = ((src_w as f32 * THUMB_SIZE as f32 / src_h as f32).round() as u32).max(THUMB_SIZE);
        (w, THUMB_SIZE)
    } else {
        let h = ((src_h as f32 * THUMB_SIZE as f32 / src_w as f32).round() as u32).max(THUMB_SIZE);
        (THUMB_SIZE, h)
    };

    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(sw).ok()?;
    transform.SetScaledHeight(sh).ok()?;
    transform
        .SetInterpolationMode(BitmapInterpolationMode::Fant)
        .ok()?;
    transform
        .SetBounds(BitmapBounds {
            X: (sw - THUMB_SIZE) / 2,
            Y: (sh - THUMB_SIZE) / 2,
            Width: THUMB_SIZE,
            Height: THUMB_SIZE,
        })
        .ok()?;

    let provider = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::ColorManageToSRgb,
        )
        .ok()?
        .join()
        .ok()?;
    let arr = provider.DetachPixelData().ok()?;
    let pixels = arr.as_slice().to_vec();
    if pixels.len() != (THUMB_SIZE * THUMB_SIZE * 4) as usize {
        return None;
    }
    let accent = extract_accent_color(&pixels);
    Some((Arc::new(pixels), accent))
}

fn collect_active_sessions(manager: &SessionManager) -> Vec<SessionSnapshot> {
    let mut list = Vec::new();
    let Ok(sessions) = manager.GetSessions() else {
        return list;
    };
    let count = sessions.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(session) = sessions.GetAt(i) else {
            continue;
        };
        let (title, artist, thumb_ref) = session
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.join())
            .map(|props| {
                let t = props
                    .Title()
                    .map(|s| s.display().to_string())
                    .unwrap_or_default();
                let a = props
                    .Artist()
                    .map(|s| s.display().to_string())
                    .unwrap_or_default();
                let tr = props.Thumbnail().ok();
                (t, a, tr)
            })
            .unwrap_or_default();

        if title.is_empty() {
            continue;
        }

        let is_playing = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .map(|s| s == PlaybackStatus::Playing)
            .unwrap_or(false);

        let raw_id = session
            .SourceAppUserModelId()
            .map(|s| s.display().to_string())
            .unwrap_or_default();
        let source_app = if raw_id.is_empty() {
            "Media".to_string()
        } else {
            friendly_source_name(&raw_id)
        };

        let occurrence = list
            .iter()
            .filter(|s: &&SessionSnapshot| s.key.raw_id == raw_id)
            .count();

        let (progress, position_secs, duration_secs) = session
            .GetTimelineProperties()
            .ok()
            .and_then(|tl| {
                let start = tl.StartTime().ok().map(|t| t.duration).unwrap_or(0);
                let pos = tl.Position().ok()?.duration;
                let end = tl.EndTime().ok()?.duration;
                let span = (end - start).max(0);
                let rel_pos = (pos - start).clamp(0, span);
                let pos_s = (rel_pos / 10_000_000) as u64;
                let end_s = (span / 10_000_000) as u64;
                if span > 0 {
                    let p = (rel_pos as f64 / span as f64).clamp(0.0, 1.0) as f32;
                    Some((p, pos_s.min(end_s), end_s))
                } else {
                    Some((0.0, pos_s, 0))
                }
            })
            .unwrap_or((0.0, 0, 0));

        list.push(SessionSnapshot {
            session,
            key: SessionKey { raw_id, occurrence },
            thumb_ref,
            state: MediaState {
                active: true,
                title,
                artist,
                source_app,
                is_playing,
                progress,
                position_secs,
                duration_secs,
                source_count: 1,
                source_index: 0,
                thumb_rgba: None,
                accent_rgb: DEFAULT_ACCENT,
            },
        });
    }
    list
}

fn pick_session_index(
    snapshots: &[SessionSnapshot],
    selected_key: &mut Option<SessionKey>,
    user_pinned: &mut bool,
) -> Option<usize> {
    if snapshots.is_empty() {
        *selected_key = None;
        *user_pinned = false;
        return None;
    }

    let current_idx = selected_key
        .as_ref()
        .and_then(|key| snapshots.iter().position(|s| &s.key == key));

    let chosen = match current_idx {
        Some(idx) => {
            if !*user_pinned && !snapshots[idx].state.is_playing {
                snapshots
                    .iter()
                    .position(|s| s.state.is_playing)
                    .unwrap_or(idx)
            } else {
                idx
            }
        }
        None => {
            *user_pinned = false;
            snapshots
                .iter()
                .position(|s| s.state.is_playing)
                .unwrap_or(0)
        }
    };

    *selected_key = Some(snapshots[chosen].key.clone());
    Some(chosen)
}

pub fn start_media_worker(state: Arc<Mutex<MediaState>>) -> mpsc::Sender<MediaCmd> {
    let (tx, rx) = mpsc::channel::<MediaCmd>();

    thread::spawn(move || {
        let _ = windows::core::init_mta();
        let manager = loop {
            if let Ok(op) = SessionManager::RequestAsync() {
                if let Ok(mgr) = op.join() {
                    break mgr;
                }
            }
            thread::sleep(Duration::from_secs(1));
        };

        let mut selected_key: Option<SessionKey> = None;
        let mut user_pinned = false;
        let mut pending_cmd: Option<MediaCmd> = None;
        let mut art_cache_key: Option<(String, String, String)> = None;
        let mut art_cache_val: Option<(Arc<Vec<u8>>, [u8; 3])> = None;
        let mut art_retries: u8 = 0;

        loop {
            let mut snapshots = collect_active_sessions(&manager);
            let mut chosen_idx = pick_session_index(&snapshots, &mut selected_key, &mut user_pinned);

            while let Some(cmd) = pending_cmd.take().or_else(|| rx.try_recv().ok()) {
                match cmd {
                    MediaCmd::CycleSource => {
                        if snapshots.len() > 1 {
                            let next_idx = chosen_idx.map(|i| (i + 1) % snapshots.len()).unwrap_or(0);
                            selected_key = Some(snapshots[next_idx].key.clone());
                            user_pinned = true;
                            chosen_idx = Some(next_idx);
                        }
                    }
                    MediaCmd::OpenSourceApp => {
                        if let Some(snap) = chosen_idx.and_then(|i| snapshots.get(i)) {
                            open_media_source_app(
                                &snap.key.raw_id,
                                &snap.state.source_app,
                                &snap.state.title,
                            );
                        } else if let Ok(session) = manager.GetCurrentSession() {
                            let raw_id = session
                                .SourceAppUserModelId()
                                .map(|s| s.display().to_string())
                                .unwrap_or_default();
                            let src_app = friendly_source_name(&raw_id);
                            open_media_source_app(&raw_id, &src_app, "");
                        }
                    }
                    MediaCmd::TogglePlayPause
                    | MediaCmd::Next
                    | MediaCmd::Prev
                    | MediaCmd::SeekFraction(_) => {
                        let target_session = chosen_idx
                            .and_then(|i| snapshots.get(i))
                            .map(|s| s.session.clone())
                            .or_else(|| manager.GetCurrentSession().ok());
                        if let Some(session) = target_session {
                            match cmd {
                                MediaCmd::TogglePlayPause => {
                                    let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.join());
                                }
                                MediaCmd::Next => {
                                    let _ = session.TrySkipNextAsync().and_then(|op| op.join());
                                }
                                MediaCmd::Prev => {
                                    let _ = session.TrySkipPreviousAsync().and_then(|op| op.join());
                                }
                                MediaCmd::SeekFraction(frac) => {
                                    let frac = frac.clamp(0.0, 1.0) as f64;
                                    if let Ok(tl) = session.GetTimelineProperties() {
                                        let start = tl.StartTime().map(|t| t.duration).unwrap_or(0);
                                        let end = tl.EndTime().map(|t| t.duration).unwrap_or(0);
                                        let min_seek = tl.MinSeekTime().map(|t| t.duration).unwrap_or(start);
                                        let max_seek = tl.MaxSeekTime().map(|t| t.duration).unwrap_or(end);
                                        let span = (end - start).max(0);
                                        if span > 0 {
                                            let mut target = start + ((span as f64) * frac).round() as i64;
                                            if max_seek > min_seek {
                                                target = target.clamp(min_seek, max_seek);
                                            } else {
                                                target = target.clamp(start, end);
                                            }
                                            let _ = session.TryChangePlaybackPositionAsync(target).and_then(|op| op.join());
                                        }
                                    }
                                }
                                MediaCmd::CycleSource | MediaCmd::OpenSourceApp => {}
                            }
                        }
                    }
                }
            }

            snapshots = collect_active_sessions(&manager);
            chosen_idx = pick_session_index(&snapshots, &mut selected_key, &mut user_pinned);

            let next_state = if let Some(idx) = chosen_idx {
                let snap = &snapshots[idx];
                let cache_key = (
                    snap.key.raw_id.clone(),
                    snap.state.title.clone(),
                    snap.state.artist.clone(),
                );
                if art_cache_key.as_ref() != Some(&cache_key) {
                    art_cache_key = Some(cache_key);
                    art_cache_val = snap.thumb_ref.as_ref().and_then(decode_thumbnail);
                    art_retries = 0;
                } else if art_cache_val.is_none() && art_retries < 4 {
                    art_retries += 1;
                    art_cache_val = snap.thumb_ref.as_ref().and_then(decode_thumbnail);
                }

                let mut st = snap.state.clone();
                st.source_count = snapshots.len();
                st.source_index = idx;
                if let Some((ref rgba, accent)) = art_cache_val {
                    st.thumb_rgba = Some(Arc::clone(rgba));
                    st.accent_rgb = accent;
                }
                st
            } else {
                art_cache_key = None;
                art_cache_val = None;
                art_retries = 0;
                MediaState::default()
            };

            if let Ok(mut guard) = state.lock() {
                *guard = next_state;
            }

            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(cmd) => pending_cmd = Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    tx
}
