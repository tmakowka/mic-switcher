use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
}

pub fn from_lang_id(lang_id: u16) -> Lang {
    // Primary language ID occupies bits 0..=9; 0x07 is LANG_GERMAN.
    if (lang_id & 0x03FF) == 0x07 {
        Lang::De
    } else {
        Lang::En
    }
}

pub fn detect() -> Lang {
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    from_lang_id(lang_id)
}

pub struct Strings {
    pub header_headset: &'static str,
    pub header_mic: &'static str,
    pub header_output: &'static str,
    pub no_active_mic: &'static str,
    pub no_active_output: &'static str,
    pub menu_cycle: &'static str,
    pub menu_mute: &'static str,
    pub menu_autostart: &'static str,
    pub menu_sound_settings: &'static str,
    pub menu_exit: &'static str,
    pub tip_no_mic: &'static str,
    pub tip_no_output: &'static str,
    pub tip_muted_tag: &'static str,
    pub tip_audio_label: &'static str,
    pub osd_ext_mute_title: &'static str,
    pub osd_ext_mute_sub: &'static str,
    pub osd_muted_title: &'static str,
    pub osd_unmuted_title: &'static str,
    pub osd_default_mic_fallback: &'static str,
    pub osd_headset_prefix: &'static str,
    pub osd_mic_prefix: &'static str,
    pub osd_output_prefix: &'static str,
    pub osd_audio_prefix: &'static str,
    pub osd_audio_kept_prefix: &'static str,
    pub osd_unchanged: &'static str,
    pub osd_headset_active: &'static str,
    pub osd_mic_active: &'static str,
    pub osd_output_active: &'static str,
}

pub const EN: Strings = Strings {
    header_headset: "── Headset (Mic + Audio) ──",
    header_mic: "── Microphone ──",
    header_output: "── Output ──",
    no_active_mic: "(No active microphone)",
    no_active_output: "(No active output device)",
    menu_cycle: "Next Headset / Mic\tCtrl+Alt+Shift+M",
    menu_mute: "Mute Microphone\tAlt+Shift+M",
    menu_autostart: "Start with Windows",
    menu_sound_settings: "Windows Sound Settings...",
    menu_exit: "Exit",
    tip_no_mic: "No Microphone",
    tip_no_output: "No Output",
    tip_muted_tag: " [Muted]",
    tip_audio_label: "Audio",
    osd_ext_mute_title: "🔇 Microphone Muted",
    osd_ext_mute_sub: "⚠️ Muted externally — Alt+Shift+M to unmute",
    osd_muted_title: "🔇 Microphone Muted",
    osd_unmuted_title: "🎤 Microphone Active",
    osd_default_mic_fallback: "Default Microphone",
    osd_headset_prefix: "🎧 Headset",
    osd_mic_prefix: "🎤 Microphone",
    osd_output_prefix: "🔊 Output",
    osd_audio_prefix: "🔊 Audio",
    osd_audio_kept_prefix: "🔊 Audio kept",
    osd_unchanged: "Unchanged",
    osd_headset_active: "🔊 Mic + Audio active",
    osd_mic_active: "Input device active",
    osd_output_active: "Output device active",
};

pub const DE: Strings = Strings {
    header_headset: "── Headset (Mic + Ton) ──",
    header_mic: "── Mikrofon ──",
    header_output: "── Ausgabe ──",
    no_active_mic: "(Kein aktives Mikrofon)",
    no_active_output: "(Kein aktives Ausgabegerät)",
    menu_cycle: "Nächstes Headset / Mic\tStrg+Alt+Shift+M",
    menu_mute: "Mikrofon stummschalten\tAlt+Shift+M",
    menu_autostart: "Autostart mit Windows",
    menu_sound_settings: "Windows Sound-Einstellungen...",
    menu_exit: "Beenden",
    tip_no_mic: "Kein Mikrofon",
    tip_no_output: "Keine Ausgabe",
    tip_muted_tag: " [Stumm]",
    tip_audio_label: "Ton",
    osd_ext_mute_title: "🔇 Mikrofon stummgeschaltet",
    osd_ext_mute_sub: "⚠️ Extern stumm — Alt+Shift+M zum Aktivieren",
    osd_muted_title: "🔇 Mikrofon stumm",
    osd_unmuted_title: "🎤 Mikrofon aktiv",
    osd_default_mic_fallback: "Standardmikrofon",
    osd_headset_prefix: "🎧 Headset",
    osd_mic_prefix: "🎤 Mikrofon",
    osd_output_prefix: "🔊 Ausgabe",
    osd_audio_prefix: "🔊 Ton",
    osd_audio_kept_prefix: "🔊 Ton bleibt",
    osd_unchanged: "Unverändert",
    osd_headset_active: "🔊 Mic + Ton aktiv",
    osd_mic_active: "Eingabegerät aktiv",
    osd_output_active: "Ausgabegerät aktiv",
};

pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::De => &DE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lang_id_detection() {
        // German variants: de-DE (0x0407), de-CH (0x0807), de-AT (0x0C07)
        assert_eq!(from_lang_id(0x0407), Lang::De);
        assert_eq!(from_lang_id(0x0807), Lang::De);
        assert_eq!(from_lang_id(0x0C07), Lang::De);

        // Non-German: en-US (0x0409), en-GB (0x0809), fr-FR (0x040C)
        assert_eq!(from_lang_id(0x0409), Lang::En);
        assert_eq!(from_lang_id(0x0809), Lang::En);
        assert_eq!(from_lang_id(0x040C), Lang::En);
    }
}
