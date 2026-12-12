use std::collections::HashSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, ShellExecuteW, AO_NONE,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

#[derive(Clone, Default)]
pub struct AppNotification {
    pub id: u32,
    pub aumid: String,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub timestamp: i64,
}

#[derive(Clone, Default)]
pub struct NotifState {
    pub items: Vec<AppNotification>,
    pub latest_alert: Option<AppNotification>,
    pub alert_seq: u64,
}

pub enum NotifCmd {
    Dismiss(u32),
    ClearAll,
    OpenApp {
        id: u32,
        aumid: String,
        app_name: String,
    },
}

fn extract_app_info(n: &UserNotification) -> (String, String) {
    if let Ok(info) = n.AppInfo() {
        let aumid = info
            .AppUserModelId()
            .map(|s| s.display().to_string().trim().to_string())
            .unwrap_or_default();

        if let Ok(display) = info.DisplayInfo() {
            if let Ok(name) = display.DisplayName() {
                let s = name.display().to_string().trim().to_string();
                if !s.is_empty() {
                    return (aumid, s);
                }
            }
        }

        if !aumid.is_empty() {
            let base = aumid.split('!').next().unwrap_or(&aumid);
            let base = base.split('_').next().unwrap_or(base);
            let base = base.rsplit('.').next().unwrap_or(base).trim();
            if !base.is_empty() {
                return (aumid.clone(), base.to_string());
            }
        }

        return (aumid, "Notification".to_string());
    }
    (String::new(), "Notification".to_string())
}

fn extract_texts(n: &UserNotification) -> (String, String) {
    let Ok(toast_key) = KnownNotificationBindings::ToastGeneric() else {
        return (String::new(), String::new());
    };
    let Ok(notif) = n.Notification() else {
        return (String::new(), String::new());
    };
    let Ok(visual) = notif.Visual() else {
        return (String::new(), String::new());
    };
    let Ok(binding) = visual.GetBinding(&toast_key) else {
        return (String::new(), String::new());
    };
    let Ok(elems) = binding.GetTextElements() else {
        return (String::new(), String::new());
    };

    let count = elems.Size().unwrap_or(0);
    let mut lines = Vec::new();
    for i in 0..count {
        if let Ok(el) = elems.GetAt(i) {
            if let Ok(txt) = el.Text() {
                let s = txt.display().to_string().trim().replace('\n', " ");
                if !s.is_empty() {
                    lines.push(s);
                }
            }
        }
    }

    let title = lines.first().cloned().unwrap_or_default();
    let body = if lines.len() > 1 {
        lines[1..].join(" · ")
    } else {
        String::new()
    };
    (title, body)
}

fn poll_notifications(listener: &UserNotificationListener) -> Vec<AppNotification> {
    let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
        return Vec::new();
    };
    let Ok(list) = op.join() else {
        return Vec::new();
    };
    let count = list.Size().unwrap_or(0);
    let mut items = Vec::with_capacity(count as usize);

    for i in 0..count {
        let Ok(n) = list.GetAt(i) else {
            continue;
        };
        let Ok(id) = n.Id() else {
            continue;
        };
        let timestamp = n.CreationTime().map(|dt| dt.universal_time).unwrap_or(0);
        let (aumid, app_name) = extract_app_info(&n);
        let (title, body) = extract_texts(&n);

        if title.is_empty() && body.is_empty() {
            continue;
        }

        items.push(AppNotification {
            id,
            aumid,
            app_name,
            title,
            body,
            timestamp,
        });
    }

    items.sort_by(|a, b| {
        b.timestamp
            .cmp(&a.timestamp)
            .then_with(|| b.id.cmp(&a.id))
    });
    items
}

fn open_notification_app(aumid: &str, app_name: &str) {
    unsafe {
        if !aumid.is_empty() {
            if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
                &ApplicationActivationManager,
                None,
                CLSCTX_ALL,
            ) {
                let wide_id = HSTRING::from(aumid);
                if mgr.ActivateApplication(&wide_id, PCWSTR::null(), AO_NONE).is_ok() {
                    return;
                }
            }

            let apps_folder = HSTRING::from(format!("shell:AppsFolder\\{aumid}"));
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

            if aumid.contains('\\') || aumid.to_lowercase().ends_with(".exe") {
                let exe_h = HSTRING::from(aumid);
                let res2 = ShellExecuteW(
                    None,
                    w!("open"),
                    &exe_h,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                if (res2.0 as isize) > 32 {
                    return;
                }
            }
        }

        if app_name.eq_ignore_ascii_case("Settings") {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

pub fn start_notification_worker(state: Arc<Mutex<NotifState>>) -> mpsc::Sender<NotifCmd> {
    let (tx, rx) = mpsc::channel::<NotifCmd>();

    thread::spawn(move || {
        let _ = windows::core::init_mta();

        let listener = loop {
            if let Ok(l) = UserNotificationListener::Current() {
                if let Ok(op) = l.RequestAccessAsync() {
                    if let Ok(status) = op.join() {
                        if status == UserNotificationListenerAccessStatus::Allowed {
                            break l;
                        }
                    }
                }
            }
            if let Err(mpsc::RecvTimeoutError::Disconnected) = rx.recv_timeout(Duration::from_secs(3)) {
                return;
            }
        };

        let mut seen_ids: HashSet<u32> = HashSet::new();
        let mut dismissed_ids: HashSet<u32> = HashSet::new();
        let mut initialized = false;
        let mut alert_seq: u64 = 0;

        loop {
            let raw_items = poll_notifications(&listener);
            let raw_ids: HashSet<u32> = raw_items.iter().map(|i| i.id).collect();
            dismissed_ids.retain(|id| raw_ids.contains(id));

            let items: Vec<AppNotification> = raw_items
                .into_iter()
                .filter(|item| !dismissed_ids.contains(&item.id))
                .collect();

            let mut newest_alert: Option<AppNotification> = None;
            if !initialized {
                for item in &items {
                    seen_ids.insert(item.id);
                }
                initialized = true;
            } else {
                for item in &items {
                    if seen_ids.insert(item.id) && newest_alert.is_none() {
                        newest_alert = Some(item.clone());
                    }
                }
                let active_set: HashSet<u32> = items.iter().map(|i| i.id).collect();
                seen_ids.retain(|id| active_set.contains(id));
            }

            if let Some(alert) = newest_alert {
                alert_seq += 1;
                if let Ok(mut guard) = state.lock() {
                    guard.items = items;
                    guard.latest_alert = Some(alert);
                    guard.alert_seq = alert_seq;
                }
            } else if let Ok(mut guard) = state.lock() {
                guard.items = items;
            }

            match rx.recv_timeout(Duration::from_millis(450)) {
                Ok(cmd) => {
                    let mut pending = Some(cmd);
                    while let Some(c) = pending {
                        match c {
                            NotifCmd::Dismiss(id) => {
                                dismissed_ids.insert(id);
                                let _ = listener.RemoveNotification(id);
                                if let Ok(mut guard) = state.lock() {
                                    guard.items.retain(|n| n.id != id);
                                }
                            }
                            NotifCmd::ClearAll => {
                                let ids_to_clear: Vec<u32> = raw_ids.iter().copied().collect();
                                for id in &ids_to_clear {
                                    dismissed_ids.insert(*id);
                                }
                                let _ = listener.ClearNotifications();
                                for id in ids_to_clear {
                                    let _ = listener.RemoveNotification(id);
                                }
                                if let Ok(mut guard) = state.lock() {
                                    guard.items.clear();
                                }
                            }
                            NotifCmd::OpenApp { id, aumid, app_name } => {
                                open_notification_app(&aumid, &app_name);
                                dismissed_ids.insert(id);
                                let _ = listener.RemoveNotification(id);
                                if let Ok(mut guard) = state.lock() {
                                    guard.items.retain(|n| n.id != id);
                                }
                            }
                        }
                        pending = rx.try_recv().ok();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    tx
}
