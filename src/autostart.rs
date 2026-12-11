use windows::core::{w, HSTRING, PCWSTR, Result};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const RUN_SUBKEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("MicSwitcher");

pub fn is_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_QUERY_VALUE, &mut hkey).is_err() {
            return false;
        }
        let exists = RegQueryValueExW(hkey, VALUE_NAME, None, None, None, None).is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    unsafe {
        let mut hkey = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_SET_VALUE, &mut hkey).ok()?;

        let res = if enabled {
            let exe_path = std::env::current_exe()
                .map_err(|e| windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(e.raw_os_error().unwrap_or(1) as u32)))?;
            let quoted = format!("\"{}\"", exe_path.display());
            let wide = HSTRING::from(quoted);
            let bytes = std::slice::from_raw_parts(
                wide.as_ptr().cast::<u8>(),
                (wide.len() + 1) * std::mem::size_of::<u16>(),
            );
            RegSetValueExW(hkey, VALUE_NAME, 0, REG_SZ, Some(bytes)).ok()
        } else {
            let del_res = RegDeleteValueW(hkey, VALUE_NAME);
            if del_res == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                del_res.ok()
            }
        };

        let _ = RegCloseKey(hkey);
        res
    }
}
