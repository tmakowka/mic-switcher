use std::collections::{HashMap, HashSet};
use std::ffi::c_void;

use crate::i18n::{self, Lang};

use windows::core::{implement, interface, GUID, HRESULT, HSTRING, PCWSTR, PWSTR, Result};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_AUDIO_CHANGED: u32 = WM_APP + 1;
pub const WM_APP_MIC_VOLUME_CHANGED: u32 = WM_APP + 3;

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[allow(non_snake_case)]
mod policy_config {
    use super::*;

    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: windows::core::IUnknown {
        fn GetMixFormat(&self, wsz_device_id: PCWSTR, pp_format: *mut *mut c_void) -> HRESULT;
        fn GetDeviceFormat(
            &self,
            wsz_device_id: PCWSTR,
            b_default: i32,
            pp_format: *mut *mut c_void,
        ) -> HRESULT;
        fn ResetDeviceFormat(&self, wsz_device_id: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(
            &self,
            wsz_device_id: PCWSTR,
            p_endpoint_format: *mut c_void,
            p_mix_format: *mut c_void,
        ) -> HRESULT;
        fn GetProcessingPeriod(
            &self,
            wsz_device_id: PCWSTR,
            b_default: i32,
            pmft_default_period: *mut i64,
            pmft_minimum_period: *mut i64,
        ) -> HRESULT;
        fn SetProcessingPeriod(&self, wsz_device_id: PCWSTR, pmft_period: *mut i64) -> HRESULT;
        fn GetShareMode(&self, wsz_device_id: PCWSTR, p_mode: *mut c_void) -> HRESULT;
        fn SetShareMode(&self, wsz_device_id: PCWSTR, p_mode: *mut c_void) -> HRESULT;
        fn GetPropertyValue(
            &self,
            wsz_device_id: PCWSTR,
            key: *const c_void,
            pv: *mut c_void,
        ) -> HRESULT;
        fn SetPropertyValue(
            &self,
            wsz_device_id: PCWSTR,
            key: *const c_void,
            pv: *const c_void,
        ) -> HRESULT;
        fn SetDefaultEndpoint(&self, wsz_device_id: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, wsz_device_id: PCWSTR, b_visible: i32) -> HRESULT;
    }

    pub unsafe fn set_default_endpoint(
        policy: &IPolicyConfig,
        wsz_device_id: PCWSTR,
        role: ERole,
    ) -> HRESULT {
        policy.SetDefaultEndpoint(wsz_device_id, role)
    }
}

use policy_config::IPolicyConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadsetPair {
    pub label: String,
    pub mic_id: String,
    pub speaker_id: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSnapshot {
    pub headsets: Vec<HeadsetPair>,
    pub microphones: Vec<AudioDevice>,
    pub speakers: Vec<AudioDevice>,
    pub active_mic_id: Option<String>,
    pub active_mic_name: Option<String>,
    pub active_speaker_name: Option<String>,
    pub mic_muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CycleTarget {
    Headset {
        label: String,
        mic_id: String,
        speaker_id: String,
    },
    MicOnly {
        label: String,
        mic_id: String,
    },
}

pub fn build_cycle_targets(snapshot: &AudioSnapshot) -> Vec<CycleTarget> {
    let mut targets = Vec::new();
    let mut covered_mic_ids = HashSet::new();

    for hs in &snapshot.headsets {
        covered_mic_ids.insert(hs.mic_id.as_str());
        targets.push(CycleTarget::Headset {
            label: hs.label.clone(),
            mic_id: hs.mic_id.clone(),
            speaker_id: hs.speaker_id.clone(),
        });
    }

    for mic in &snapshot.microphones {
        if !covered_mic_ids.contains(mic.id.as_str()) {
            targets.push(CycleTarget::MicOnly {
                label: mic.name.clone(),
                mic_id: mic.id.clone(),
            });
        }
    }

    targets
}

pub fn next_cycle_target(snapshot: &AudioSnapshot) -> Option<CycleTarget> {
    let targets = build_cycle_targets(snapshot);
    if targets.is_empty() {
        return None;
    }

    let active_mic_id = snapshot
        .microphones
        .iter()
        .find(|m| m.is_default)
        .map(|m| m.id.as_str())
        .or(snapshot.active_mic_id.as_deref());

    let active_speaker_id = snapshot
        .speakers
        .iter()
        .find(|s| s.is_default)
        .map(|s| s.id.as_str());

    let current_idx = targets
        .iter()
        .position(|t| match t {
            CycleTarget::Headset {
                mic_id, speaker_id, ..
            } => active_mic_id == Some(mic_id.as_str()) && active_speaker_id == Some(speaker_id.as_str()),
            CycleTarget::MicOnly { mic_id, .. } => active_mic_id == Some(mic_id.as_str()),
        })
        .or_else(|| {
            targets.iter().position(|t| match t {
                CycleTarget::Headset { mic_id, .. } => active_mic_id == Some(mic_id.as_str()),
                CycleTarget::MicOnly { .. } => false,
            })
        });

    let next_idx = match current_idx {
        Some(idx) => (idx + 1) % targets.len(),
        None => 0,
    };

    targets.into_iter().nth(next_idx)
}

pub fn cycle_next_combo() -> Result<Option<(CycleTarget, AudioSnapshot)>> {
    let snapshot = get_snapshot()?;
    let Some(target) = next_cycle_target(&snapshot) else {
        return Ok(None);
    };

    match &target {
        CycleTarget::Headset {
            mic_id, speaker_id, ..
        } => {
            set_default_device(mic_id)?;
            set_default_device(speaker_id)?;
        }
        CycleTarget::MicOnly { mic_id, .. } => {
            set_default_device(mic_id)?;
        }
    }

    let updated = get_snapshot()?;
    Ok(Some((target, updated)))
}

pub fn get_snapshot() -> Result<AudioSnapshot> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;

        let default_mic_id = get_default_device_id(&enumerator, eCapture);
        let default_speaker_id = get_default_device_id(&enumerator, eRender);

        let microphones = enumerate_devices(&enumerator, eCapture, default_mic_id.as_deref())?;
        let speakers = enumerate_devices(&enumerator, eRender, default_speaker_id.as_deref())?;

        let mic_muted = get_default_mic_mute(&enumerator).unwrap_or(false);

        let active_mic_name = microphones
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.clone());
        let active_speaker_name = speakers
            .iter()
            .find(|d| d.is_default)
            .map(|d| d.name.clone());

        let headsets = pair_headsets(&microphones, &speakers);

        Ok(AudioSnapshot {
            headsets,
            microphones,
            speakers,
            active_mic_id: default_mic_id,
            active_mic_name,
            active_speaker_name,
            mic_muted,
        })
    }
}

pub fn set_default_device(device_id: &str) -> Result<()> {
    let wide_id = HSTRING::from(device_id);
    unsafe {
        let policy_config: IPolicyConfig =
            CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
        let roles = [eConsole, eMultimedia, eCommunications];
        for role in roles {
            policy_config::set_default_endpoint(&policy_config, PCWSTR(wide_id.as_ptr()), role)
                .ok()?;
        }
    }
    Ok(())
}

pub fn toggle_mic_mute() -> Result<bool> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let hw_muted = volume.GetMute()?.as_bool();
        let scalar = volume.GetMasterVolumeLevelScalar().unwrap_or(1.0);
        let currently_muted = hw_muted || scalar < 0.005;
        let new_mute = !currently_muted;
        volume.SetMute(BOOL::from(new_mute), std::ptr::null())?;
        if !new_mute && scalar < 0.05 {
            let _ = volume.SetMasterVolumeLevelScalar(0.85, std::ptr::null());
        }
        Ok(new_mute)
    }
}

pub struct VolumeWatchHandle {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl Drop for VolumeWatchHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback);
        }
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct MicVolumeWatcher {
    hwnd: isize,
}

impl IAudioEndpointVolumeCallback_Impl for MicVolumeWatcher_Impl {
    fn OnNotify(&self, _pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        unsafe {
            let hwnd = HWND(self.hwnd as *mut c_void);
            let _ = PostMessageW(hwnd, WM_APP_MIC_VOLUME_CHANGED, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }
}

pub fn watch_default_mic_volume(hwnd: HWND) -> Result<VolumeWatchHandle> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let callback: IAudioEndpointVolumeCallback = MicVolumeWatcher {
            hwnd: hwnd.0 as isize,
        }
        .into();
        endpoint.RegisterControlChangeNotify(&callback)?;
        Ok(VolumeWatchHandle { endpoint, callback })
    }
}

pub struct NotificationHandle {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl Drop for NotificationHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

#[implement(IMMNotificationClient)]
struct AudioNotifier {
    hwnd: isize,
}

impl AudioNotifier {
    fn notify(&self) {
        unsafe {
            let hwnd = HWND(self.hwnd as *mut c_void);
            let _ = PostMessageW(hwnd, WM_APP_AUDIO_CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

impl IMMNotificationClient_Impl for AudioNotifier_Impl {
    fn OnDeviceStateChanged(&self, _pwstrdeviceid: &PCWSTR, _dwnewstate: DEVICE_STATE) -> Result<()> {
        self.notify();
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        self.notify();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        self.notify();
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        _flow: EDataFlow,
        _role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> Result<()> {
        self.notify();
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> Result<()> {
        self.notify();
        Ok(())
    }
}

pub fn register_notifications(hwnd: HWND) -> Result<NotificationHandle> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IMMNotificationClient = AudioNotifier {
            hwnd: hwnd.0 as isize,
        }
        .into();
        enumerator.RegisterEndpointNotificationCallback(&client)?;
        Ok(NotificationHandle { enumerator, client })
    }
}

unsafe fn get_default_device_id(enumerator: &IMMDeviceEnumerator, flow: EDataFlow) -> Option<String> {
    let device = enumerator.GetDefaultAudioEndpoint(flow, eConsole).ok()?;
    get_device_id(&device).ok()
}

unsafe fn get_default_mic_mute(enumerator: &IMMDeviceEnumerator) -> Result<bool> {
    let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
    let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
    let muted = volume.GetMute()?.as_bool();
    let scalar = volume.GetMasterVolumeLevelScalar().unwrap_or(1.0);
    Ok(muted || scalar < 0.005)
}

unsafe fn get_device_id(device: &IMMDevice) -> Result<String> {
    let pwstr: PWSTR = device.GetId()?;
    let result = pwstr.to_string().map_err(windows::core::Error::from);
    CoTaskMemFree(Some(pwstr.0.cast()));
    result
}

unsafe fn get_device_friendly_name(device: &IMMDevice) -> Result<String> {
    let store = device.OpenPropertyStore(STGM_READ)?;
    let prop = store.GetValue(&PKEY_Device_FriendlyName)?;
    let pwstr: PWSTR = PropVariantToStringAlloc(&prop)?;
    let result = pwstr.to_string().map_err(windows::core::Error::from);
    CoTaskMemFree(Some(pwstr.0.cast()));
    result
}

unsafe fn enumerate_devices(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
    default_id: Option<&str>,
) -> Result<Vec<AudioDevice>> {
    let collection = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
    let count = collection.GetCount()?;
    let mut devices = Vec::with_capacity(count as usize);

    for index in 0..count {
        let device = collection.Item(index)?;
        let id = get_device_id(&device)?;
        let name = get_device_friendly_name(&device).unwrap_or_else(|_| id.clone());
        let is_default = default_id == Some(id.as_str());
        devices.push(AudioDevice {
            id,
            name,
            is_default,
        });
    }

    devices.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(devices)
}

pub fn extract_hardware_name(friendly_name: &str) -> Option<&str> {
    let trimmed = friendly_name.trim();
    if !trimmed.ends_with(')') {
        return None;
    }
    let open = trimmed.rfind('(')?;
    let inner = trimmed[open + 1..trimmed.len() - 1].trim();
    if inner.is_empty() {
        None
    } else {
        Some(inner)
    }
}

fn is_hands_free(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("hands-free") || lower.contains("handsfree")
}

pub fn pair_headsets(mics: &[AudioDevice], speakers: &[AudioDevice]) -> Vec<HeadsetPair> {
    let mut speakers_by_hw: HashMap<String, Vec<&AudioDevice>> = HashMap::new();
    for spk in speakers {
        if let Some(hw) = extract_hardware_name(&spk.name) {
            speakers_by_hw
                .entry(hw.to_lowercase())
                .or_default()
                .push(spk);
        }
    }

    let mut pairs = Vec::new();
    for mic in mics {
        let Some(hw) = extract_hardware_name(&mic.name) else {
            continue;
        };
        let Some(candidates) = speakers_by_hw.get(&hw.to_lowercase()) else {
            continue;
        };

        let chosen_speaker = candidates
            .iter()
            .copied()
            .min_by_key(|spk| {
                let hf = is_hands_free(&spk.name);
                (hf, spk.name.to_lowercase())
            });

        if let Some(spk) = chosen_speaker {
            pairs.push(HeadsetPair {
                label: hw.to_string(),
                mic_id: mic.id.clone(),
                speaker_id: spk.id.clone(),
                is_active: mic.is_default && spk.is_default,
            });
        }
    }

    pairs.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    pairs
}

pub fn escape_menu_text(text: &str) -> String {
    text.replace('&', "&&")
}

pub fn format_tooltip(snapshot: &AudioSnapshot, lang: Lang) -> String {
    let s = i18n::strings(lang);
    let mic = snapshot
        .active_mic_name
        .as_deref()
        .unwrap_or(s.tip_no_mic);
    let spk = snapshot
        .active_speaker_name
        .as_deref()
        .unwrap_or(s.tip_no_output);
    let mute_tag = if snapshot.mic_muted {
        s.tip_muted_tag
    } else {
        ""
    };

    let full = format!("Mic{}: {}\n{}: {}", mute_tag, mic, s.tip_audio_label, spk);
    truncate_utf16_chars(&full, 127)
}

pub fn truncate_utf16_chars(input: &str, max_u16_units: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    let mut truncated = false;

    for ch in input.chars() {
        let len = ch.len_utf16();
        if used + len > max_u16_units {
            truncated = true;
            break;
        }
        out.push(ch);
        used += len;
    }

    if truncated && max_u16_units >= 3 {
        while out.encode_utf16().count() + 3 > max_u16_units {
            if out.pop().is_none() {
                break;
            }
        }
        out.push_str("...");
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

    #[test]
    fn test_headset_pairing_prefers_stereo_over_hands_free() {
        let mics = vec![
            AudioDevice {
                id: "mic-buds".into(),
                name: "Headset (Pixel Buds Pro Hands-Free AG Audio)".into(),
                is_default: false,
            },
            AudioDevice {
                id: "mic-jabra".into(),
                name: "Mikrofon (Jabra Link 380)".into(),
                is_default: true,
            },
            AudioDevice {
                id: "mic-cam".into(),
                name: "Mikrofon (Logitech BRIO)".into(),
                is_default: false,
            },
        ];

        let speakers = vec![
            AudioDevice {
                id: "spk-buds-hf".into(),
                name: "Kopfhörer (Pixel Buds Pro Hands-Free AG Audio)".into(),
                is_default: false,
            },
            AudioDevice {
                id: "spk-buds-stereo".into(),
                name: "Kopfhörer (Pixel Buds Pro)".into(),
                is_default: false,
            },
            AudioDevice {
                id: "spk-jabra".into(),
                name: "Kopfhörer (Jabra Link 380)".into(),
                is_default: true,
            },
            AudioDevice {
                id: "spk-monitor".into(),
                name: "DELL U2723QE (NVIDIA High Definition Audio)".into(),
                is_default: false,
            },
        ];

        // Exact parenthesized match pairs Jabra Link 380 and Pixel Buds Pro Hands-Free AG Audio
        let pairs = pair_headsets(&mics, &speakers);
        assert_eq!(pairs.len(), 2);

        let jabra = pairs.iter().find(|p| p.label == "Jabra Link 380").unwrap();
        assert_eq!(jabra.mic_id, "mic-jabra");
        assert_eq!(jabra.speaker_id, "spk-jabra");
        assert!(jabra.is_active);

        // Now test multiple outputs sharing identical parenthesized hardware name (e.g. Stereo vs Hands-Free)
        let same_hw_mics = vec![AudioDevice {
            id: "m1".into(),
            name: "Kopfhörermikrofon (Pixel Buds)".into(),
            is_default: false,
        }];
        let same_hw_speakers = vec![
            AudioDevice {
                id: "s-hf".into(),
                name: "Kopfhörer Hands-Free (Pixel Buds)".into(),
                is_default: false,
            },
            AudioDevice {
                id: "s-st".into(),
                name: "Kopfhörer Stereo (Pixel Buds)".into(),
                is_default: false,
            },
        ];
        let same_hw_pairs = pair_headsets(&same_hw_mics, &same_hw_speakers);
        assert_eq!(same_hw_pairs.len(), 1);
        assert_eq!(same_hw_pairs[0].speaker_id, "s-st");
    }

    #[test]
    fn test_menu_escaping_and_tooltip_truncation() {
        assert_eq!(escape_menu_text("Bang & Olufsen"), "Bang && Olufsen");

        let long_name = "A".repeat(200);
        let snap = AudioSnapshot {
            headsets: vec![],
            microphones: vec![],
            speakers: vec![],
            active_mic_id: None,
            active_mic_name: Some(long_name),
            active_speaker_name: Some("Speakers".into()),
            mic_muted: true,
        };
        let tip_en = format_tooltip(&snap, Lang::En);
        assert!(tip_en.encode_utf16().count() <= 127);
        assert!(tip_en.starts_with("Mic [Muted]: "));
        assert!(tip_en.ends_with("..."));

        let tip_de = format_tooltip(&snap, Lang::De);
        assert!(tip_de.encode_utf16().count() <= 127);
        assert!(tip_de.starts_with("Mic [Stumm]: "));
        assert!(tip_de.ends_with("..."));
    }

    #[test]
    fn test_cycle_targets_and_next_selection() {
        let mics = vec![
            AudioDevice {
                id: "mic-jabra".into(),
                name: "Mikrofon (Jabra Link 380)".into(),
                is_default: true,
            },
            AudioDevice {
                id: "mic-cam".into(),
                name: "Mikrofon (Logitech BRIO)".into(),
                is_default: false,
            },
            AudioDevice {
                id: "mic-buds".into(),
                name: "Kopfhörer (Pixel Buds Pro)".into(),
                is_default: false,
            },
        ];
        let speakers = vec![
            AudioDevice {
                id: "spk-jabra".into(),
                name: "Lautsprecher (Jabra Link 380)".into(),
                is_default: true,
            },
            AudioDevice {
                id: "spk-buds".into(),
                name: "Kopfhörer (Pixel Buds Pro)".into(),
                is_default: false,
            },
        ];
        let headsets = pair_headsets(&mics, &speakers);
        let mut snap = AudioSnapshot {
            headsets,
            microphones: mics,
            speakers,
            active_mic_id: Some("mic-jabra".into()),
            active_mic_name: Some("Mikrofon (Jabra Link 380)".into()),
            active_speaker_name: Some("Lautsprecher (Jabra Link 380)".into()),
            mic_muted: false,
        };

        let targets = build_cycle_targets(&snap);
        assert_eq!(targets.len(), 3);
        assert!(matches!(targets[0], CycleTarget::Headset { ref label, .. } if label == "Jabra Link 380"));
        assert!(matches!(targets[1], CycleTarget::Headset { ref label, .. } if label == "Pixel Buds Pro"));
        assert!(matches!(targets[2], CycleTarget::MicOnly { ref mic_id, .. } if mic_id == "mic-cam"));

        // From Jabra headset -> Pixel Buds headset
        let next1 = next_cycle_target(&snap).unwrap();
        assert!(matches!(next1, CycleTarget::Headset { ref label, .. } if label == "Pixel Buds Pro"));

        // From Pixel Buds headset -> standalone Webcam mic
        snap.microphones[0].is_default = false;
        snap.microphones[2].is_default = true;
        snap.speakers[0].is_default = false;
        snap.speakers[1].is_default = true;
        snap.active_mic_id = Some("mic-buds".into());
        let next2 = next_cycle_target(&snap).unwrap();
        assert!(matches!(next2, CycleTarget::MicOnly { ref mic_id, .. } if mic_id == "mic-cam"));

        // From standalone Webcam mic -> wraps back to Jabra headset
        snap.microphones[2].is_default = false;
        snap.microphones[1].is_default = true;
        snap.active_mic_id = Some("mic-cam".into());
        let next3 = next_cycle_target(&snap).unwrap();
        assert!(matches!(next3, CycleTarget::Headset { ref label, .. } if label == "Jabra Link 380"));

        // Split state: Jabra mic active, Pixel Buds speaker active -> advances past Jabra headset to Pixel Buds headset
        snap.microphones[1].is_default = false;
        snap.microphones[0].is_default = true;
        snap.active_mic_id = Some("mic-jabra".into());
        let next_split = next_cycle_target(&snap).unwrap();
        assert!(matches!(next_split, CycleTarget::Headset { ref label, .. } if label == "Pixel Buds Pro"));
    }

    #[test]
    fn test_live_audio_enumeration_and_policy_config_com() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }

        let snapshot = get_snapshot().expect("get_snapshot should succeed on Windows 11");
        println!("Active mic: {:?} (muted={})", snapshot.active_mic_name, snapshot.mic_muted);
        println!("Active speaker: {:?}", snapshot.active_speaker_name);
        println!("Microphones ({}):", snapshot.microphones.len());
        for mic in &snapshot.microphones {
            println!("  - [{}] {} ({})", if mic.is_default { "*" } else { " " }, mic.name, mic.id);
        }
        println!("Speakers ({}):", snapshot.speakers.len());
        for spk in &snapshot.speakers {
            println!("  - [{}] {} ({})", if spk.is_default { "*" } else { " " }, spk.name, spk.id);
        }
        println!("Headset pairs ({}):", snapshot.headsets.len());
        for pair in &snapshot.headsets {
            println!("  - [{}] {}", if pair.is_active { "*" } else { " " }, pair.label);
        }

        unsafe {
            let policy_config: Result<IPolicyConfig> =
                CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL);
            assert!(
                policy_config.is_ok(),
                "IPolicyConfig CoCreateInstance failed: {:?}",
                policy_config.err()
            );
            println!("IPolicyConfig COM instantiation succeeded!");
            CoUninitialize();
        }
    }
}
