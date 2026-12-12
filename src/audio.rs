use std::ffi::c_void;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::{interface_decl, IUnknown, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDeviceEnumerator,
    MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[allow(non_snake_case, dead_code)]
mod policy_com {
    use super::*;
    interface_decl! {
        unsafe trait IPolicyConfig(IPolicyConfig_Vtbl, IPolicyConfig_Impl) : IUnknown
            = 0xf8679f50_850a_41cf_9c72_430f290290c8
        {
            unsafe fn GetMixFormat(&self, psz_device_name: PCWSTR, pp_format: *mut *mut c_void) -> Result<()>;
            unsafe fn GetDeviceFormat(
                &self,
                psz_device_name: PCWSTR,
                b_default: i32,
                pp_format: *mut *mut c_void,
            ) -> Result<()>;
            unsafe fn ResetDeviceFormat(&self, psz_device_name: PCWSTR) -> Result<()>;
            unsafe fn SetDeviceFormat(
                &self,
                psz_device_name: PCWSTR,
                p_endpoint_format: *const c_void,
                p_mix_format: *const c_void,
            ) -> Result<()>;
            unsafe fn GetProcessingPeriod(
                &self,
                psz_device_name: PCWSTR,
                b_default: i32,
                pmft_default_period: *mut i64,
                pmft_minimum_period: *mut i64,
            ) -> Result<()>;
            unsafe fn SetProcessingPeriod(&self, psz_device_name: PCWSTR, pmft_period: *const i64) -> Result<()>;
            unsafe fn GetShareMode(&self, psz_device_name: PCWSTR, p_mode: *mut c_void) -> Result<()>;
            unsafe fn SetShareMode(&self, psz_device_name: PCWSTR, mode: *const c_void) -> Result<()>;
            unsafe fn GetPropertyValue(
                &self,
                psz_device_name: PCWSTR,
                b_fx_store: i32,
                key: *const c_void,
                pv: *mut c_void,
            ) -> Result<()>;
            unsafe fn SetPropertyValue(
                &self,
                psz_device_name: PCWSTR,
                b_fx_store: i32,
                key: *const c_void,
                pv: *const c_void,
            ) -> Result<()>;
            unsafe fn SetDefaultEndpoint(&self, psz_device_name: PCWSTR, role: ERole) -> Result<()>;
            unsafe fn SetEndpointVisibility(&self, psz_device_name: PCWSTR, b_visible: i32) -> Result<()>;
        }
    }
}
use policy_com::IPolicyConfig;

#[derive(Clone, Default)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Default)]
pub struct AudioState {
    pub devices: Vec<AudioDevice>,
    pub volume: f32,
    pub muted: bool,
}

pub enum AudioCmd {
    Refresh,
    SetDefault(String),
    SetVolume(f32),
    ToggleMute,
}

unsafe fn take_pwstr(pwstr: PWSTR) -> String {
    if pwstr.is_null() {
        return String::new();
    }
    let s = pwstr.to_string().unwrap_or_default();
    CoTaskMemFree(Some(pwstr.as_ptr() as *const c_void));
    s
}

unsafe fn enumerate_outputs() -> Vec<AudioDevice> {
    let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
        return Vec::new();
    };

    let default_id = enumerator
        .GetDefaultAudioEndpoint(eRender, eConsole)
        .ok()
        .and_then(|dev| dev.GetId().ok())
        .map(|pw| take_pwstr(pw))
        .unwrap_or_default();

    let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
        return Vec::new();
    };

    let count = collection.GetCount().unwrap_or(0);
    let mut devices = Vec::with_capacity(count as usize);

    for i in 0..count {
        let Ok(dev) = collection.Item(i) else {
            continue;
        };
        let Ok(id_pw) = dev.GetId() else {
            continue;
        };
        let id = take_pwstr(id_pw);
        if id.is_empty() {
            continue;
        }

        let name = dev
            .OpenPropertyStore(STGM_READ)
            .ok()
            .and_then(|store| {
                let mut prop = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
                let s = PropVariantToStringAlloc(&prop)
                    .ok()
                    .map(|pw| take_pwstr(pw))
                    .unwrap_or_default();
                let _ = PropVariantClear(&mut prop);
                if s.is_empty() { None } else { Some(s) }
            })
            .unwrap_or_else(|| "Audio Output".to_string());

        let is_default = id == default_id;
        devices.push(AudioDevice {
            id,
            name,
            is_default,
        });
    }

    devices.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    devices
}

unsafe fn set_default_output(device_id: &str) {
    let Ok(policy) = CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) else {
        return;
    };
    let wide = HSTRING::from(device_id);
    let ptr = PCWSTR(wide.as_ptr());
    let _ = policy.SetDefaultEndpoint(ptr, eConsole);
    let _ = policy.SetDefaultEndpoint(ptr, eMultimedia);
    let _ = policy.SetDefaultEndpoint(ptr, eCommunications);
}

unsafe fn default_endpoint_volume() -> Option<IAudioEndpointVolume> {
    let enumerator = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
    dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
}

unsafe fn read_volume_state() -> (f32, bool) {
    let Some(ep) = default_endpoint_volume() else {
        return (0.5, false);
    };
    let vol = ep.GetMasterVolumeLevelScalar().unwrap_or(0.5).clamp(0.0, 1.0);
    let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
    (vol, muted)
}

unsafe fn set_master_volume(level: f32) {
    let Some(ep) = default_endpoint_volume() else {
        return;
    };
    let clamped = level.clamp(0.0, 1.0);
    if clamped > 0.0 {
        if let Ok(m) = ep.GetMute() {
            if m.as_bool() {
                let _ = ep.SetMute(false, std::ptr::null());
            }
        }
    }
    let _ = ep.SetMasterVolumeLevelScalar(clamped, std::ptr::null());
}

unsafe fn toggle_master_mute() {
    let Some(ep) = default_endpoint_volume() else {
        return;
    };
    let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
    let _ = ep.SetMute(!muted, std::ptr::null());
}

pub fn start_audio_worker(state: Arc<Mutex<AudioState>>) -> mpsc::Sender<AudioCmd> {
    let (tx, rx) = mpsc::channel::<AudioCmd>();

    thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }

        let mut enum_tick: u32 = 0;
        let mut force_enum = true;

        loop {
            let (vol, muted) = unsafe { read_volume_state() };
            let devices = if force_enum || enum_tick % 3 == 0 {
                force_enum = false;
                Some(unsafe { enumerate_outputs() })
            } else {
                None
            };
            enum_tick = enum_tick.wrapping_add(1);

            if let Ok(mut guard) = state.lock() {
                if let Some(devs) = devices {
                    guard.devices = devs;
                }
                guard.volume = vol;
                guard.muted = muted;
            }

            match rx.recv_timeout(Duration::from_millis(400)) {
                Ok(cmd) => {
                    let mut pending = Some(cmd);
                    while let Some(c) = pending {
                        match c {
                            AudioCmd::Refresh => {
                                force_enum = true;
                            }
                            AudioCmd::SetDefault(id) => {
                                unsafe { set_default_output(&id) };
                                force_enum = true;
                            }
                            AudioCmd::SetVolume(level) => unsafe {
                                set_master_volume(level);
                            },
                            AudioCmd::ToggleMute => unsafe {
                                toggle_master_mute();
                            },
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
