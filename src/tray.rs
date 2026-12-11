use windows::core::{w, HSTRING, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_M,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, KillTimer,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetMenuItemInfoW, SetTimer, SetWindowLongPtrW, TrackPopupMenuEx,
    TranslateMessage, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, HICON, HMENU, MB_ICONINFORMATION,
    MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MENUITEMINFOW, MFS_CHECKED, MFS_UNCHECKED, MFT_RADIOCHECK,
    MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MIIM_FTYPE,
    MIIM_ID, MIIM_STATE, MIIM_STRING, MSG, SW_SHOWNORMAL, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WM_APP, WM_CREATE, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NCCREATE,
    WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
};

use crate::audio::{
    cycle_next_combo, escape_menu_text, format_tooltip, get_snapshot, register_notifications,
    set_default_device, toggle_mic_mute, watch_default_mic_volume, AudioSnapshot, CycleTarget,
    NotificationHandle, VolumeWatchHandle, WM_APP_AUDIO_CHANGED, WM_APP_MIC_VOLUME_CHANGED,
};
use crate::autostart;
use crate::i18n::{self, Lang};
use crate::icon::{create_mic_icon, is_light_taskbar};
use crate::osd::{OsdAccent, OsdOverlay};

const WM_APP_TRAY: u32 = WM_APP + 2;
const TIMER_POLL_ID: usize = 1;
const TIMER_POLL_MS: u32 = 2000;
const TRAY_ICON_ID: u32 = 1;

const HOTKEY_MUTE_ID: i32 = 1;
const HOTKEY_CYCLE_ID: i32 = 2;

const CMD_MUTE_TOGGLE: u32 = 100;
const CMD_AUTOSTART_TOGGLE: u32 = 101;
const CMD_SOUND_SETTINGS: u32 = 102;
const CMD_EXIT: u32 = 103;
const CMD_CYCLE_NEXT: u32 = 104;
const CMD_ABOUT: u32 = 105;
const CMD_HEADSET_BASE: u32 = 1000;
const CMD_MIC_BASE: u32 = 2000;
const CMD_SPEAKER_BASE: u32 = 3000;

struct TrayState {
    hwnd: HWND,
    taskbar_created_msg: u32,
    lang: Lang,
    light_taskbar: bool,
    mic_muted: bool,
    active_mic_id: Option<String>,
    active_mic_name: Option<String>,
    last_tooltip: String,
    current_icon: HICON,
    osd: Option<OsdOverlay>,
    volume_watcher: Option<VolumeWatchHandle>,
    about_open: bool,
    _notifier: Option<NotificationHandle>,
}

impl TrayState {
    fn new(hwnd: HWND, taskbar_created_msg: u32) -> Result<Self> {
        let lang = i18n::detect();
        let light_taskbar = is_light_taskbar();
        let snapshot = get_snapshot().ok();
        let mic_muted = snapshot.as_ref().map(|s| s.mic_muted).unwrap_or(false);
        let active_mic_id = snapshot.as_ref().and_then(|s| s.active_mic_id.clone());
        let active_mic_name = snapshot.as_ref().and_then(|s| s.active_mic_name.clone());
        let tooltip = snapshot
            .as_ref()
            .map(|s| format_tooltip(s, lang))
            .unwrap_or_else(|| "Mic Switcher".to_string());

        let current_icon = create_mic_icon(light_taskbar, mic_muted)?;
        let notifier = register_notifications(hwnd).ok();
        let volume_watcher = watch_default_mic_volume(hwnd).ok();
        let osd = OsdOverlay::new().ok();

        unsafe {
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_MUTE_ID,
                MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                VK_M.0 as u32,
            );
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_CYCLE_ID,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                VK_M.0 as u32,
            );
        }

        let state = Self {
            hwnd,
            taskbar_created_msg,
            lang,
            light_taskbar,
            mic_muted,
            active_mic_id,
            active_mic_name,
            last_tooltip: tooltip,
            current_icon,
            osd,
            volume_watcher,
            about_open: false,
            _notifier: notifier,
        };

        state.add_tray_icon();
        Ok(state)
    }

    fn build_nid(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: self.current_icon,
            ..Default::default()
        };

        let utf16: Vec<u16> = self.last_tooltip.encode_utf16().take(127).collect();
        let copy_len = utf16.len().min(nid.szTip.len().saturating_sub(1));
        nid.szTip[..copy_len].copy_from_slice(&utf16[..copy_len]);
        nid.szTip[copy_len] = 0;
        nid
    }

    fn add_tray_icon(&self) {
        let nid = self.build_nid();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        }
    }

    fn remove_tray_icon(&self) {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    fn show_osd(&self, title: &str, subtitle: &str, accent: OsdAccent) {
        if let Some(osd) = &self.osd {
            osd.show(title, subtitle, accent, self.light_taskbar);
        }
    }

    fn refresh(&mut self, force_theme_check: bool, notify_external_mute: bool) {
        let Ok(snapshot) = get_snapshot() else {
            return;
        };
        self.apply_snapshot(snapshot, force_theme_check, notify_external_mute);
    }

    fn apply_snapshot(
        &mut self,
        snapshot: AudioSnapshot,
        force_theme_check: bool,
        notify_external_mute: bool,
    ) {
        let new_theme = if force_theme_check {
            is_light_taskbar()
        } else {
            self.light_taskbar
        };

        let mic_changed = snapshot.active_mic_id != self.active_mic_id;
        if mic_changed {
            self.active_mic_id = snapshot.active_mic_id.clone();
            self.volume_watcher = watch_default_mic_volume(self.hwnd).ok();
        }
        self.active_mic_name = snapshot.active_mic_name.clone();

        let was_muted = self.mic_muted;
        let new_muted = snapshot.mic_muted;
        let new_tooltip = format_tooltip(&snapshot, self.lang);

        let icon_needs_update = new_theme != self.light_taskbar || new_muted != self.mic_muted;
        let tip_needs_update = new_tooltip != self.last_tooltip;

        if icon_needs_update {
            if let Ok(new_icon) = create_mic_icon(new_theme, new_muted) {
                let old_icon = self.current_icon;
                self.current_icon = new_icon;
                self.light_taskbar = new_theme;
                self.mic_muted = new_muted;
                if !old_icon.is_invalid() {
                    unsafe {
                        let _ = DestroyIcon(old_icon);
                    }
                }
            }
        }

        if icon_needs_update || tip_needs_update {
            self.last_tooltip = new_tooltip;
            let nid = self.build_nid();
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }

        if notify_external_mute && !was_muted && new_muted && !mic_changed {
            let s = i18n::strings(self.lang);
            self.show_osd(s.osd_ext_mute_title, s.osd_ext_mute_sub, OsdAccent::Muted);
        }
    }

    fn do_toggle_mute(&mut self) {
        if let Ok(new_mute) = toggle_mic_mute() {
            self.refresh(false, false);
            let s = i18n::strings(self.lang);
            let mic_label = self
                .active_mic_name
                .as_deref()
                .unwrap_or(s.osd_default_mic_fallback)
                .to_string();
            if new_mute {
                self.show_osd(s.osd_muted_title, &mic_label, OsdAccent::Muted);
            } else {
                self.show_osd(s.osd_unmuted_title, &mic_label, OsdAccent::Unmuted);
            }
        }
    }

    fn do_cycle_next(&mut self) {
        if let Ok(Some((target, updated))) = cycle_next_combo() {
            let s = i18n::strings(self.lang);
            let speaker_desc = updated
                .active_speaker_name
                .clone()
                .unwrap_or_else(|| s.osd_unchanged.to_string());
            self.apply_snapshot(updated, false, false);

            match target {
                CycleTarget::Headset { label, .. } => {
                    self.show_osd(
                        &format!("{}: {}", s.osd_headset_prefix, label),
                        &format!("{}: {}", s.osd_audio_prefix, speaker_desc),
                        OsdAccent::Info,
                    );
                }
                CycleTarget::MicOnly { label, .. } => {
                    self.show_osd(
                        &format!("{}: {}", s.osd_mic_prefix, label),
                        &format!("{}: {}", s.osd_audio_kept_prefix, speaker_desc),
                        OsdAccent::Info,
                    );
                }
            }
        }
    }

    fn show_context_menu(&mut self) {
        let s = i18n::strings(self.lang);
        let snapshot = match get_snapshot() {
            Ok(snap) => snap,
            Err(_) => AudioSnapshot {
                headsets: vec![],
                microphones: vec![],
                speakers: vec![],
                active_mic_id: None,
                active_mic_name: None,
                active_speaker_name: None,
                mic_muted: false,
            },
        };

        unsafe {
            let Ok(hmenu) = CreatePopupMenu() else {
                return;
            };

            if !snapshot.headsets.is_empty() {
                append_header(hmenu, s.header_headset);
                for (i, hs) in snapshot.headsets.iter().enumerate() {
                    let cmd = CMD_HEADSET_BASE + i as u32;
                    let text = escape_menu_text(&hs.label);
                    append_radio_item(hmenu, cmd, &text, hs.is_active);
                }
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
            }

            append_header(hmenu, s.header_mic);
            if snapshot.microphones.is_empty() {
                append_disabled_item(hmenu, s.no_active_mic);
            } else {
                for (i, mic) in snapshot.microphones.iter().enumerate() {
                    let cmd = CMD_MIC_BASE + i as u32;
                    let text = escape_menu_text(&mic.name);
                    append_radio_item(hmenu, cmd, &text, mic.is_default);
                }
            }

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

            append_header(hmenu, s.header_output);
            if snapshot.speakers.is_empty() {
                append_disabled_item(hmenu, s.no_active_output);
            } else {
                for (i, spk) in snapshot.speakers.iter().enumerate() {
                    let cmd = CMD_SPEAKER_BASE + i as u32;
                    let text = escape_menu_text(&spk.name);
                    append_radio_item(hmenu, cmd, &text, spk.is_default);
                }
            }

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

            let cycle_text = HSTRING::from(s.menu_cycle);
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_CYCLE_NEXT as usize, &cycle_text);

            let mute_flag = if snapshot.mic_muted {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let mute_text = HSTRING::from(s.menu_mute);
            let _ = AppendMenuW(hmenu, mute_flag, CMD_MUTE_TOGGLE as usize, &mute_text);

            let autostart_flag = if autostart::is_enabled() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING | MF_UNCHECKED
            };
            let autostart_text = HSTRING::from(s.menu_autostart);
            let _ = AppendMenuW(
                hmenu,
                autostart_flag,
                CMD_AUTOSTART_TOGGLE as usize,
                &autostart_text,
            );

            let settings_text = HSTRING::from(s.menu_sound_settings);
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_SOUND_SETTINGS as usize, &settings_text);

            let about_text = HSTRING::from(s.menu_about);
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_ABOUT as usize, &about_text);

            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

            let exit_text = HSTRING::from(s.menu_exit);
            let _ = AppendMenuW(hmenu, MF_STRING, CMD_EXIT as usize, &exit_text);

            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);

            let selected = TrackPopupMenuEx(
                hmenu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            );

            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(hmenu);

            let cmd = selected.0 as u32;
            if cmd == 0 {
                return;
            }

            self.handle_menu_command(cmd, &snapshot);
        }
    }

    fn handle_menu_command(&mut self, cmd: u32, snapshot: &AudioSnapshot) {
        let s = i18n::strings(self.lang);
        if cmd >= CMD_HEADSET_BASE && cmd < CMD_MIC_BASE {
            let idx = (cmd - CMD_HEADSET_BASE) as usize;
            if let Some(hs) = snapshot.headsets.get(idx) {
                let _ = set_default_device(&hs.mic_id);
                let _ = set_default_device(&hs.speaker_id);
                self.refresh(false, false);
                self.show_osd(
                    &format!("{}: {}", s.osd_headset_prefix, hs.label),
                    s.osd_headset_active,
                    OsdAccent::Info,
                );
            }
        } else if cmd >= CMD_MIC_BASE && cmd < CMD_SPEAKER_BASE {
            let idx = (cmd - CMD_MIC_BASE) as usize;
            if let Some(mic) = snapshot.microphones.get(idx) {
                let _ = set_default_device(&mic.id);
                self.refresh(false, false);
                self.show_osd(
                    &format!("{}: {}", s.osd_mic_prefix, mic.name),
                    s.osd_mic_active,
                    OsdAccent::Info,
                );
            }
        } else if cmd >= CMD_SPEAKER_BASE {
            let idx = (cmd - CMD_SPEAKER_BASE) as usize;
            if let Some(spk) = snapshot.speakers.get(idx) {
                let _ = set_default_device(&spk.id);
                self.refresh(false, false);
                self.show_osd(
                    &format!("{}: {}", s.osd_output_prefix, spk.name),
                    s.osd_output_active,
                    OsdAccent::Info,
                );
            }
        } else {
            match cmd {
                CMD_CYCLE_NEXT => self.do_cycle_next(),
                CMD_MUTE_TOGGLE => self.do_toggle_mute(),
                CMD_AUTOSTART_TOGGLE => {
                    let currently = autostart::is_enabled();
                    let _ = autostart::set_enabled(!currently);
                }
                CMD_SOUND_SETTINGS => unsafe {
                    let _ = ShellExecuteW(
                        self.hwnd,
                        w!("open"),
                        w!("ms-settings:sound"),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    );
                },
                CMD_ABOUT => self.show_about_dialog(),
                CMD_EXIT => unsafe {
                    let _ = DestroyWindow(self.hwnd);
                },
                _ => {}
            }
        }
    }

    fn show_about_dialog(&mut self) {
        if self.about_open {
            return;
        }
        self.about_open = true;

        let s = i18n::strings(self.lang);
        let title = HSTRING::from(s.about_title);
        let body = HSTRING::from(i18n::format_about_body(
            self.lang,
            env!("CARGO_PKG_VERSION"),
        ));

        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let _ = MessageBoxW(
                self.hwnd,
                &body,
                &title,
                MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST,
            );
        }

        self.about_open = false;
    }
}

impl Drop for TrayState {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(self.hwnd, HOTKEY_MUTE_ID);
            let _ = UnregisterHotKey(self.hwnd, HOTKEY_CYCLE_ID);
        }
        self.remove_tray_icon();
        if !self.current_icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.current_icon);
            }
        }
    }
}

unsafe fn append_header(hmenu: HMENU, label: &str) {
    let text = HSTRING::from(label);
    let _ = AppendMenuW(hmenu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, &text);
}

unsafe fn append_disabled_item(hmenu: HMENU, label: &str) {
    let text = HSTRING::from(label);
    let _ = AppendMenuW(hmenu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, &text);
}

unsafe fn append_radio_item(hmenu: HMENU, cmd_id: u32, label: &str, checked: bool) {
    let wide = HSTRING::from(label);
    let flag = if checked {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    if AppendMenuW(hmenu, flag, cmd_id as usize, &wide).is_ok() {
        let mut wide_buf: Vec<u16> = wide.as_wide().to_vec();
        wide_buf.push(0);
        let mii = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_STRING,
            fType: MFT_RADIOCHECK,
            fState: if checked { MFS_CHECKED } else { MFS_UNCHECKED },
            wID: cmd_id,
            dwTypeData: windows::core::PWSTR(wide_buf.as_mut_ptr()),
            ..Default::default()
        };
        let _ = SetMenuItemInfoW(hmenu, cmd_id, false, &mii);
    }
}

pub fn run_tray_loop() -> Result<()> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let class_name = w!("MicSwitcherTrayWindowClass");
        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let boxed_ctx = Box::into_raw(Box::new(taskbar_created_msg));

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("Mic Switcher"),
            Default::default(),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            hinstance,
            Some(boxed_ctx.cast()),
        )?;

        let _ = SetTimer(hwnd, TIMER_POLL_ID, TIMER_POLL_MS, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        Ok(())
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        let taskbar_msg_ptr = cs.lpCreateParams as *mut u32;
        if !taskbar_msg_ptr.is_null() {
            let taskbar_created_msg = *Box::from_raw(taskbar_msg_ptr);
            if let Ok(state) = TrayState::new(hwnd, taskbar_created_msg) {
                let state_ptr = Box::into_raw(Box::new(state));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
            } else {
                return LRESULT(0);
            }
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayState;
    if !state_ptr.is_null() {
        let state = &mut *state_ptr;

        if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
            state.add_tray_icon();
            return LRESULT(0);
        }

        match msg {
            WM_CREATE => return LRESULT(0),
            WM_APP_TRAY => {
                let event = lparam.0 as u32;
                if event == WM_LBUTTONUP || event == WM_RBUTTONUP {
                    state.show_context_menu();
                }
                return LRESULT(0);
            }
            WM_HOTKEY => {
                match wparam.0 as i32 {
                    HOTKEY_MUTE_ID => state.do_toggle_mute(),
                    HOTKEY_CYCLE_ID => state.do_cycle_next(),
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_APP_AUDIO_CHANGED | WM_APP_MIC_VOLUME_CHANGED => {
                state.refresh(false, true);
                return LRESULT(0);
            }
            WM_TIMER => {
                if wparam.0 == TIMER_POLL_ID {
                    state.refresh(false, true);
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                state.refresh(true, false);
                return LRESULT(0);
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, TIMER_POLL_ID);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(state_ptr));
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
