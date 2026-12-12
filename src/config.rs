use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    REG_SZ,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MonitorTarget {
    Primary = 0,
    FollowCursor = 1,
}

impl MonitorTarget {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cursor" | "follow_cursor" | "1" => Self::FollowCursor,
            _ => Self::Primary,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::FollowCursor => "cursor",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Primary => "Primary Monitor",
            Self::FollowCursor => "Follow Mouse",
        }
    }
}

pub const ACCENT_PRESETS: [(&str, [u8; 3]); 6] = [
    ("Luminous Sky", [96, 165, 250]),
    ("Aurora Violet", [167, 139, 250]),
    ("Emerald Pulse", [52, 211, 153]),
    ("Amber Flare", [251, 191, 36]),
    ("Rose Neon", [251, 113, 133]),
    ("Arctic Cyan", [34, 211, 238]),
];

#[derive(Clone, PartialEq)]
pub struct IslandConfig {
    // General & Startup
    pub start_with_windows: bool,
    pub show_welcome_on_start: bool,
    pub welcome_completed: bool,
    pub auto_hide_fullscreen: bool,
    pub hide_when_idle: bool,

    // Position & Geometry
    pub monitor_target: MonitorTarget,
    pub top_margin: i32,
    pub horizontal_offset: i32,
    pub collapsed_idle_width: f32,
    pub collapsed_media_width: f32,
    pub collapsed_height: f32,
    pub expanded_width: f32,
    pub expanded_corner_radius: f32,

    // Luminous Appearance & Colors
    pub adaptive_album_accent: bool,
    pub accent_color: [u8; 3],
    pub glass_opacity: f32,
    pub luminous_glow_intensity: f32,
    pub comet_trail_intensity: f32,
    pub show_album_art: bool,
    pub show_visualizer: bool,
    pub marquee_enabled: bool,
    pub marquee_speed: f32,

    // Behavior & Timings
    pub auto_collapse_secs: f32,
    pub notif_banner_secs: f32,
    pub volume_hud_secs: f32,
    pub wheel_volume_step: f32,
    pub spring_speed: f32,

    // Modules & Interactive Controls
    pub enable_notifications: bool,
    pub show_unseen_side_bubble: bool,
    pub enable_wheel_volume: bool,
    pub enable_timeline_scrub: bool,
    pub show_source_badge: bool,
    pub show_audio_output_btn: bool,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            start_with_windows: is_startup_enabled(),
            show_welcome_on_start: false,
            welcome_completed: false,
            auto_hide_fullscreen: true,
            hide_when_idle: false,

            monitor_target: MonitorTarget::Primary,
            top_margin: 12,
            horizontal_offset: 0,
            collapsed_idle_width: 150.0,
            collapsed_media_width: 200.0,
            collapsed_height: 34.0,
            expanded_width: 360.0,
            expanded_corner_radius: 28.0,

            adaptive_album_accent: true,
            accent_color: [96, 165, 250],
            glass_opacity: 0.92,
            luminous_glow_intensity: 1.0,
            comet_trail_intensity: 1.0,
            show_album_art: true,
            show_visualizer: true,
            marquee_enabled: true,
            marquee_speed: 26.0,

            auto_collapse_secs: 3.0,
            notif_banner_secs: 5.0,
            volume_hud_secs: 1.8,
            wheel_volume_step: 4.0,
            spring_speed: 1.0,

            enable_notifications: true,
            show_unseen_side_bubble: true,
            enable_wheel_volume: true,
            enable_timeline_scrub: true,
            show_source_badge: true,
            show_audio_output_btn: true,
        }
    }
}

impl IslandConfig {
    pub fn clamp_all(&mut self) {
        self.top_margin = self.top_margin.clamp(0, 64);
        self.horizontal_offset = self.horizontal_offset.clamp(-400, 400);
        self.collapsed_idle_width = self.collapsed_idle_width.clamp(110.0, 260.0);
        self.collapsed_media_width = self.collapsed_media_width.clamp(150.0, 300.0);
        self.collapsed_height = self.collapsed_height.clamp(26.0, 48.0);
        self.expanded_width = self.expanded_width.clamp(300.0, 440.0);
        self.expanded_corner_radius = self.expanded_corner_radius.clamp(12.0, 36.0);

        self.glass_opacity = self.glass_opacity.clamp(0.45, 1.0);
        self.luminous_glow_intensity = self.luminous_glow_intensity.clamp(0.0, 2.0);
        self.comet_trail_intensity = self.comet_trail_intensity.clamp(0.0, 2.0);
        self.marquee_speed = self.marquee_speed.clamp(12.0, 64.0);

        self.auto_collapse_secs = self.auto_collapse_secs.clamp(0.0, 15.0);
        self.notif_banner_secs = self.notif_banner_secs.clamp(1.0, 12.0);
        self.volume_hud_secs = self.volume_hud_secs.clamp(0.5, 6.0);
        self.wheel_volume_step = self.wheel_volume_step.clamp(1.0, 12.0);
        self.spring_speed = self.spring_speed.clamp(0.5, 2.0);
    }

    pub fn config_dir() -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            PathBuf::from(appdata).join("win_island")
        } else {
            PathBuf::from(".")
        }
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.ini")
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        let path = Self::config_path();
        if let Ok(raw) = fs::read_to_string(&path) {
            for line in raw.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                    continue;
                }
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                let k = k.trim();
                let v = v.trim();
                match k {
                    "start_with_windows" => cfg.start_with_windows = parse_bool(v, cfg.start_with_windows),
                    "show_welcome_on_start" => cfg.show_welcome_on_start = parse_bool(v, cfg.show_welcome_on_start),
                    "welcome_completed" => cfg.welcome_completed = parse_bool(v, cfg.welcome_completed),
                    "auto_hide_fullscreen" => cfg.auto_hide_fullscreen = parse_bool(v, cfg.auto_hide_fullscreen),
                    "hide_when_idle" => cfg.hide_when_idle = parse_bool(v, cfg.hide_when_idle),

                    "monitor_target" => cfg.monitor_target = MonitorTarget::from_str(v),
                    "top_margin" => cfg.top_margin = v.parse().unwrap_or(cfg.top_margin),
                    "horizontal_offset" => cfg.horizontal_offset = v.parse().unwrap_or(cfg.horizontal_offset),
                    "collapsed_idle_width" => cfg.collapsed_idle_width = v.parse().unwrap_or(cfg.collapsed_idle_width),
                    "collapsed_media_width" => cfg.collapsed_media_width = v.parse().unwrap_or(cfg.collapsed_media_width),
                    "collapsed_height" => cfg.collapsed_height = v.parse().unwrap_or(cfg.collapsed_height),
                    "expanded_width" => cfg.expanded_width = v.parse().unwrap_or(cfg.expanded_width),
                    "expanded_corner_radius" => cfg.expanded_corner_radius = v.parse().unwrap_or(cfg.expanded_corner_radius),

                    "adaptive_album_accent" => cfg.adaptive_album_accent = parse_bool(v, cfg.adaptive_album_accent),
                    "accent_r" => cfg.accent_color[0] = v.parse().unwrap_or(cfg.accent_color[0]),
                    "accent_g" => cfg.accent_color[1] = v.parse().unwrap_or(cfg.accent_color[1]),
                    "accent_b" => cfg.accent_color[2] = v.parse().unwrap_or(cfg.accent_color[2]),
                    "glass_opacity" => cfg.glass_opacity = v.parse().unwrap_or(cfg.glass_opacity),
                    "luminous_glow_intensity" => cfg.luminous_glow_intensity = v.parse().unwrap_or(cfg.luminous_glow_intensity),
                    "comet_trail_intensity" => cfg.comet_trail_intensity = v.parse().unwrap_or(cfg.comet_trail_intensity),
                    "show_album_art" => cfg.show_album_art = parse_bool(v, cfg.show_album_art),
                    "show_visualizer" => cfg.show_visualizer = parse_bool(v, cfg.show_visualizer),
                    "marquee_enabled" => cfg.marquee_enabled = parse_bool(v, cfg.marquee_enabled),
                    "marquee_speed" => cfg.marquee_speed = v.parse().unwrap_or(cfg.marquee_speed),

                    "auto_collapse_secs" => cfg.auto_collapse_secs = v.parse().unwrap_or(cfg.auto_collapse_secs),
                    "notif_banner_secs" => cfg.notif_banner_secs = v.parse().unwrap_or(cfg.notif_banner_secs),
                    "volume_hud_secs" => cfg.volume_hud_secs = v.parse().unwrap_or(cfg.volume_hud_secs),
                    "wheel_volume_step" => cfg.wheel_volume_step = v.parse().unwrap_or(cfg.wheel_volume_step),
                    "spring_speed" => cfg.spring_speed = v.parse().unwrap_or(cfg.spring_speed),

                    "enable_notifications" => cfg.enable_notifications = parse_bool(v, cfg.enable_notifications),
                    "show_unseen_side_bubble" => cfg.show_unseen_side_bubble = parse_bool(v, cfg.show_unseen_side_bubble),
                    "enable_wheel_volume" => cfg.enable_wheel_volume = parse_bool(v, cfg.enable_wheel_volume),
                    "enable_timeline_scrub" => cfg.enable_timeline_scrub = parse_bool(v, cfg.enable_timeline_scrub),
                    "show_source_badge" => cfg.show_source_badge = parse_bool(v, cfg.show_source_badge),
                    "show_audio_output_btn" => cfg.show_audio_output_btn = parse_bool(v, cfg.show_audio_output_btn),
                    _ => {}
                }
            }
        }
        cfg.clamp_all();
        cfg
    }

    pub fn save(&mut self) {
        self.clamp_all();
        let dir = Self::config_dir();
        let _ = fs::create_dir_all(&dir);
        let path = Self::config_path();
        let text = format!(
            "# win_island configuration\n\
             start_with_windows={}\n\
             show_welcome_on_start={}\n\
             welcome_completed={}\n\
             auto_hide_fullscreen={}\n\
             hide_when_idle={}\n\
             monitor_target={}\n\
             top_margin={}\n\
             horizontal_offset={}\n\
             collapsed_idle_width={:.1}\n\
             collapsed_media_width={:.1}\n\
             collapsed_height={:.1}\n\
             expanded_width={:.1}\n\
             expanded_corner_radius={:.1}\n\
             adaptive_album_accent={}\n\
             accent_r={}\n\
             accent_g={}\n\
             accent_b={}\n\
             glass_opacity={:.3}\n\
             luminous_glow_intensity={:.3}\n\
             comet_trail_intensity={:.3}\n\
             show_album_art={}\n\
             show_visualizer={}\n\
             marquee_enabled={}\n\
             marquee_speed={:.1}\n\
             auto_collapse_secs={:.2}\n\
             notif_banner_secs={:.2}\n\
             volume_hud_secs={:.2}\n\
             wheel_volume_step={:.1}\n\
             spring_speed={:.2}\n\
             enable_notifications={}\n\
             show_unseen_side_bubble={}\n\
             enable_wheel_volume={}\n\
             enable_timeline_scrub={}\n\
             show_source_badge={}\n\
             show_audio_output_btn={}\n",
            self.start_with_windows,
            self.show_welcome_on_start,
            self.welcome_completed,
            self.auto_hide_fullscreen,
            self.hide_when_idle,
            self.monitor_target.as_str(),
            self.top_margin,
            self.horizontal_offset,
            self.collapsed_idle_width,
            self.collapsed_media_width,
            self.collapsed_height,
            self.expanded_width,
            self.expanded_corner_radius,
            self.adaptive_album_accent,
            self.accent_color[0],
            self.accent_color[1],
            self.accent_color[2],
            self.glass_opacity,
            self.luminous_glow_intensity,
            self.comet_trail_intensity,
            self.show_album_art,
            self.show_visualizer,
            self.marquee_enabled,
            self.marquee_speed,
            self.auto_collapse_secs,
            self.notif_banner_secs,
            self.volume_hud_secs,
            self.wheel_volume_step,
            self.spring_speed,
            self.enable_notifications,
            self.show_unseen_side_bubble,
            self.enable_wheel_volume,
            self.enable_timeline_scrub,
            self.show_source_badge,
            self.show_audio_output_btn,
        );
        let _ = fs::write(path, text);
    }
}

fn parse_bool(s: &str, default: bool) -> bool {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => default,
    }
}

const RUN_KEY_PATH: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const RUN_VALUE_NAME: PCWSTR = w!("WinIsland");

pub fn is_startup_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, Some(0), KEY_QUERY_VALUE, &mut hkey).is_err() {
            return false;
        }
        let exists = RegQueryValueExW(hkey, RUN_VALUE_NAME, None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_startup_enabled(enabled: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN_KEY_PATH,
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return;
        }

        if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\" --autostart", exe.display());
                let wide: Vec<u16> = std::ffi::OsStr::new(&cmd).encode_wide().chain(Some(0)).collect();
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                let _ = RegSetValueExW(hkey, RUN_VALUE_NAME, Some(0), REG_SZ, Some(bytes));
            }
        } else {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
        }

        let _ = RegCloseKey(hkey);
    }
}
