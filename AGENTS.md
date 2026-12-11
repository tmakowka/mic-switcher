# AGENTS.md

Project guidance for continuing development on this project (native Windows 11 system-tray audio switcher in Rust).

## Architecture

- `src/main.rs`: `#![windows_subsystem = "windows"]` entry point, STA COM initialization (`COINIT_APARTMENTTHREADED`), single-instance mutex (`Local\MicSwitcherSingleInstanceMutex`), launches `tray::run_tray_loop()`.
- `src/audio.rs`: Windows Core Audio / WASAPI enumeration (`IMMDeviceEnumerator`), headset pairing by parenthesized hardware name (preferring Stereo over Hands-Free), undocumented `IPolicyConfig::SetDefaultEndpoint` across all 3 roles (`eConsole`, `eMultimedia`, `eCommunications`), mute/volume control (`IAudioEndpointVolume`, treating scalar `< 0.005` as muted and restoring `< 0.05` to `0.85` on unmute), `IMMNotificationClient` + `IAudioEndpointVolumeCallback` event posting.
- `src/tray.rs`: Hidden Win32 message window, `Shell_NotifyIconW` lifecycle, `TaskbarCreated` recovery, `WM_SETTINGCHANGE` theme reload, 2s fallback poll `WM_TIMER`, dynamic `CreatePopupMenu` on left/right click, global hotkeys (`Alt+Shift+M`, `Ctrl+Alt+Shift+M`), and modal About dialog (`MessageBoxW` using `CARGO_PKG_VERSION`).
- `src/osd.rs`: Non-focus-stealing bottom-right toast (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED`, `DWMWCP_ROUND`, 2200 ms auto-hide). Uses Direct2D + DirectWrite (`D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT`) for full-color Windows 11 emojis, with `paint_osd_gdi` fallback.
- `src/icon.rs`: Procedural 32x32 premultiplied BGRA DIB `HICON` adapting to `SystemUsesLightTheme`, with red diagonal slash when muted.
- `src/i18n.rs`: Automatic UI localization via `GetUserDefaultUILanguage()` (`0x07` primary language ID -> German `DE`, everything else -> English `EN`).
- `src/autostart.rs`: Toggles `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MicSwitcher`.

## Toolchain & Dependency Invariants

- **Rust toolchain**: `stable-x86_64-pc-windows-gnu` (builds cleanly without MSVC / Visual Studio Build Tools).
- **Keep `windows = "0.58"` and `windows-core = "0.58"` pinned**: `0.58` links via `windows-targets` prebuilt `.a` import libraries; `0.60+` relies on `windows-link` / `raw-dylib`, which fails with missing `dlltool.exe` on standalone `x86_64-pc-windows-gnu`.
- **Direct dependency constraint**: `windows-core = "0.58"` must remain in `[dependencies]` because `#[interface]` and `#[implement]` expand `::windows_core::...` paths.
- **Required subtle Win32 features**:
  - `Win32_Security` for `CreateMutexW`.
  - `Foundation_Numerics` for `ID2D1RenderTarget::CreateSolidColorBrush`.
- **COM vtable lints**: Keep `#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]` inside `#[allow(non_snake_case)] mod policy_config` because `#[interface]` rejects `#[allow(...)]` directly on itself.

## Build, Test & Run Workflow

1. Stop any running instance before rebuilding (a running `target\release\mic-switcher.exe` locks the binary):
   ```powershell
   Stop-Process -Name mic-switcher -ErrorAction SilentlyContinue
   ```
2. Run tests (compile and run with zero warnings):
   ```powershell
   cargo test -- --nocapture
   ```
   `test_live_audio_enumeration_and_policy_config_com` enumerates live endpoints and instantiates `IPolicyConfig` on Windows 11; keep tests strictly non-mutating so active devices are never changed during test runs.
3. Build release binary (`~310 KB`, stripped LTO):
   ```powershell
   cargo build --release
   ```
4. **Interactive verification**: Processes spawned by agent shell commands terminate when the command ends, so ask the user to launch `target\release\mic-switcher.exe` manually when testing tray/OSD/hotkey behavior.

## Win32, UX & Security Rules

- **German keyboard safety**: Never bind `Ctrl+Alt+M` without `Shift`; on German `DEU` layouts `Ctrl+Alt` acts as `AltGr` (`AltGr+M` types `µ`). Keep `Alt+Shift+M` (mute) and `Ctrl+Alt+Shift+M` (cycle).
- **Popup menu reliability**: Always call `SetForegroundWindow(hwnd)` before `TrackPopupMenuEx` and `PostMessageW(hwnd, WM_NULL, ...)` after, and escape `&` as `&&` in device names.
- **Memory & bounds**: Always free `PWSTR` returned by `IMMDevice::GetId()` / `PropVariantToStringAlloc` via `CoTaskMemFree`, truncate `NOTIFYICONDATAW.szTip` safely to `<= 127` UTF-16 units, and destroy temporary GDI objects after painting.
- **Localization parity**: Add any new UI text to both `EN` and `DE` in `src/i18n.rs`.
- **Security boundary**: Maintain zero network calls, zero audio capture (`IAudioClient` must never be used), and `HKCU`-only user privileges.
- **Versioning**: Bump `version` in `Cargo.toml` for releases; `src/tray.rs` reads `env!("CARGO_PKG_VERSION")` for the About dialog.
