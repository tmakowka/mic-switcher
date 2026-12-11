#![windows_subsystem = "windows"]

mod audio;
mod autostart;
mod i18n;
mod icon;
mod osd;
mod tray;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::CreateMutexW;

fn main() {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }

        let mutex = match CreateMutexW(None, false, w!("Local\\MicSwitcherSingleInstanceMutex")) {
            Ok(handle) => handle,
            Err(_) => {
                CoUninitialize();
                return;
            }
        };

        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            CoUninitialize();
            return;
        }

        let _ = tray::run_tray_loop();

        let _ = CloseHandle(mutex);
        CoUninitialize();
    }
}
