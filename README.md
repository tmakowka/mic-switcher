# Mic Switcher

A compact, native Windows 11 system-tray utility written in Rust for fast switching between microphones, headsets, and audio output devices via tray menu or global hotkeys.

## Features

- **Global Shortcuts (AltGr-safe on German QWERTZ keyboards)**:
  - `Alt + Shift + M`: Toggle microphone mute/unmute (automatically restores input level to 85% if Windows dropped it below 5%).
  - `Ctrl + Alt + Shift + M`: Cycle through available headset pairs (mic + output) and standalone microphones.
- **Native Windows 11 OSD Overlay**: Brief bottom-right toast popup (`2200 ms`) displays the active headset/microphone or mute state without stealing window focus.
- **External Windows Mute Detection**: Monitors `IAudioEndpointVolumeCallback` in real time and treats near-zero input volume (`< 0.5%`) as muted, updating the tray icon to a red slash and showing a bottom-right alert if Windows or hardware mutes your mic externally.
- **Unified Windows Role Switching**: Updates all three Windows audio roles (`eConsole`, `eMultimedia`, `eCommunications`) simultaneously via `IPolicyConfig::SetDefaultEndpoint`, keeping browsers, CLI tools, and Teams/Zoom in sync.
- **Automatic Headset Pairing**: Pairs matching microphone and output endpoints sharing the same parenthesized hardware name (e.g., Pixel Buds, Jabra Link 380) for one-click switching, preferring Stereo over Hands-Free outputs when multiple match.
- **Independent Input & Output Selection**: Lists all active capture and render endpoints separately in the right-click/left-click tray menu, with live hover tooltip and light/dark taskbar theme adaptation.
- **Automatic UI Localization**: Defaults to English and automatically switches to German when the Windows user display language (`GetUserDefaultUILanguage`) is German.
- **Optional Autostart**: Toggle startup at Windows sign-in (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MicSwitcher`) directly from the tray menu.

## Build

```powershell
cargo test -- --nocapture
cargo build --release
```

## Usage & Autostart

Run the compiled `target\release\mic-switcher.exe` (no console window; lives in the system tray).

For reliable and secure autostart, copy `mic-switcher.exe` to a local user-owned folder (for example `%LOCALAPPDATA%\MicSwitcher\mic-switcher.exe`) and launch it from there before enabling **Start with Windows** in the tray menu.

## Security Notes

This tool has a minimal local attack surface:

- **No network code**: Zero network calls, telemetry, or background updates.
- **No audio recording**: Never opens capture streams (`IAudioClient` is not used); only reads endpoint metadata, mute/volume state (`IAudioEndpointVolume`), and switches default endpoints (`IPolicyConfig`).
- **No keylogging**: `RegisterHotKey` only delivers the two registered global shortcuts (`Alt + Shift + M` and `Ctrl + Alt + Shift + M`) and never sees any other keystrokes.
- **No elevation required**: Runs strictly in standard user context (`HKCU` registry only, never `HKLM`).
- **Minimal supply chain**: Direct dependencies are limited to Microsoft's official `windows` (`0.58`) and `windows-core` crates.

Operational considerations:

1. **Avoid autostarting from a network share**: Always copy `mic-switcher.exe` to a local user-writable directory before enabling autostart so nobody with write access to a shared drive can swap the executable executed at login.
2. **Accidental unmute hotkey**: Pressing `Alt + Shift + M` immediately unmutes the microphone (and raises `< 5%` volume to `85%`); the green bottom-right OSD provides immediate visual feedback when this happens.
3. **Unsigned binary**: Local self-compiled builds are unsigned, so Windows Defender or SmartScreen may inspect the binary when copied or first launched.
4. **Undocumented COM interface (`IPolicyConfig`)**: This is a compatibility consideration rather than a privilege-escalation risk—a future Windows update could alter the COM vtable layout, which at worst would cause switching to fail or crash.
5. **Win32/COM FFI `unsafe` blocks**: The Rust `unsafe` blocks in `src/audio.rs`, `src/tray.rs`, `src/osd.rs`, and `src/icon.rs` interface exclusively with local Windows APIs and do not parse untrusted external input.

## Development Stack

This project was developed with AI assistance using **Google Antigravity CLI** and **Gemini 4 Neon**. The compiled binary itself is pure native Rust with no embedded AI or network dependencies.

