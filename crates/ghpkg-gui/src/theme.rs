//! Mission Control Bento v2 dual-theme color tokens synced with `System`, `Dark`, and `Light`.

use ghpkg_core::ThemeMode;
use ghpkg_desktop::SystemColorScheme;
use gpui_kit::component::{Theme as ComponentTheme, ThemeMode as UiThemeMode};
use gpui_kit::{App, Hsla, Window, hsla, rgb, rgba};

/// Resolved surface and semantic color palette for the `ghpkg` workbench.
#[derive(Debug, Clone, Copy)]
pub struct WorkbenchPalette {
    /// True when the resolved palette is dark.
    pub is_dark: bool,
    /// Root window backdrop background.
    pub bg_app: Hsla,
    /// Frameless titlebar and left icon navigation rail background.
    pub bg_rail: Hsla,
    /// Tracked package sidebar background.
    pub bg_sidebar: Hsla,
    /// Inspector canvas background.
    pub bg_panel: Hsla,
    /// Bento card and package row resting surface.
    pub bg_card: Hsla,
    /// Elevated popover and modal surface.
    pub bg_elevated: Hsla,
    /// Input field and neutral chip background.
    pub bg_input: Hsla,
    /// Hover highlight background.
    pub bg_hover: Hsla,
    /// Active selection tinted surface.
    pub bg_selected: Hsla,
    /// Dedicated high-contrast Build Console / `PKGBUILD` terminal background.
    pub bg_console: Hsla,
    /// Dedicated foreground ink for console and `PKGBUILD` code lines.
    pub text_console: Hsla,
    /// Hairline border color.
    pub border: Hsla,
    /// Emphasized divider/focus border color.
    pub border_strong: Hsla,
    /// Primary text ink.
    pub text_primary: Hsla,
    /// Secondary descriptive text ink.
    pub text_secondary: Hsla,
    /// Muted metadata text ink.
    pub text_muted: Hsla,
    /// Brand Arch Cyan accent tuned for WCAG AA contrast.
    pub accent: Hsla,
    /// Highlighted Arch Cyan accent ink.
    pub accent_bright: Hsla,
    /// Translucent/container accent pill fill.
    pub accent_soft: Hsla,
    /// Foreground ink placed over `accent_soft`.
    pub accent_ink: Hsla,
    /// Foreground ink placed over solid `accent`.
    pub on_accent: Hsla,
    /// Up-to-date / verified Emerald.
    pub success: Hsla,
    /// Translucent/container success fill.
    pub success_soft: Hsla,
    /// Update caution / unverified Amber.
    pub warning: Hsla,
    /// Translucent/container warning fill.
    pub warning_soft: Hsla,
    /// Error / destructive Crimson.
    pub danger: Hsla,
    /// Translucent/container danger fill.
    pub danger_soft: Hsla,
    /// Custom `PKGBUILD` Violet accent.
    pub custom: Hsla,
    /// Translucent/container custom badge fill.
    pub custom_soft: Hsla,
    /// Unified diff added line background.
    pub diff_add_bg: Hsla,
    /// Unified diff removed line background.
    pub diff_del_bg: Hsla,
    /// Backdrop scrim behind active modals.
    pub scrim: Hsla,
}

impl WorkbenchPalette {
    /// Resolves the concrete palette for a configured [`ThemeMode`] and portal preference.
    pub fn resolve(mode: ThemeMode, portal: SystemColorScheme) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::System => match portal {
                SystemColorScheme::PreferLight => Self::light(),
                SystemColorScheme::PreferDark | SystemColorScheme::NoPreference | _ => Self::dark(),
            },
            ThemeMode::Dark | _ => Self::dark(),
        }
    }

    /// Deep Slate + luminous Arch Cyan dark bento palette.
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg_app: rgb(0x0007_0B14).into(),
            bg_rail: rgb(0x000B_1120).into(),
            bg_sidebar: rgb(0x000B_1120).into(),
            bg_panel: rgb(0x000B_1120).into(),
            bg_card: rgb(0x000F_172A).into(),
            bg_elevated: rgb(0x0013_1C31).into(),
            bg_input: rgb(0x0019_233C).into(),
            bg_hover: rgb(0x0022_2E4C).into(),
            bg_selected: rgb(0x0012_2B49).into(),
            bg_console: rgb(0x0006_0A14).into(),
            text_console: rgb(0x00E2_E8F0).into(),
            border: rgb(0x0027_3449).into(),
            border_strong: rgb(0x0033_4155).into(),
            text_primary: rgb(0x00E2_E8F8).into(),
            text_secondary: rgb(0x0094_A3B8).into(),
            text_muted: rgb(0x0064_748B).into(),
            accent: rgb(0x007B_D0FF).into(),
            accent_bright: rgb(0x007B_D0FF).into(),
            accent_soft: rgb(0x000C_4A6E).into(),
            accent_ink: rgb(0x00E0_F2FE).into(),
            on_accent: rgb(0x0000_354A).into(),
            success: rgb(0x004E_DEA3).into(),
            success_soft: rgb(0x0006_4E3B).into(),
            warning: rgb(0x00FF_B960).into(),
            warning_soft: rgb(0x0045_1A03).into(),
            danger: rgb(0x00FF_B4AB).into(),
            danger_soft: rgb(0x007F_1D1D).into(),
            custom: rgb(0x00C4_B5FD).into(),
            custom_soft: rgb(0x003B_0764).into(),
            diff_add_bg: rgba(0x4EDE_A322).into(),
            diff_del_bg: rgba(0xFFB4_AB22).into(),
            scrim: hsla(0.61, 0.45, 0.03, 0.72),
        }
    }

    /// Crisp architectural Slate + deep Arch Cyan light bento palette.
    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg_app: rgb(0x00EE_F2F7).into(),
            bg_rail: rgb(0x00F8_FAFC).into(),
            bg_sidebar: rgb(0x00F8_FAFC).into(),
            bg_panel: rgb(0x00F8_FAFC).into(),
            bg_card: rgb(0x00FF_FFFF).into(),
            bg_elevated: rgb(0x00FF_FFFF).into(),
            bg_input: rgb(0x00F1_F5F9).into(),
            bg_hover: rgb(0x00E8_EEF5).into(),
            bg_selected: rgb(0x00E6_F4FE).into(),
            bg_console: rgb(0x000F_172A).into(),
            text_console: rgb(0x00E2_E8F0).into(),
            border: rgb(0x00CB_D5E1).into(),
            border_strong: rgb(0x0094_A3B8).into(),
            text_primary: rgb(0x000F_172A).into(),
            text_secondary: rgb(0x0047_5569).into(),
            text_muted: rgb(0x0064_748B).into(),
            accent: rgb(0x0000_668A).into(),
            accent_bright: rgb(0x0000_668A).into(),
            accent_soft: rgb(0x00D6_F0FF).into(),
            accent_ink: rgb(0x0000_354A).into(),
            on_accent: rgb(0x00FF_FFFF).into(),
            success: rgb(0x0000_6C49).into(),
            success_soft: rgb(0x00D2_F8E6).into(),
            warning: rgb(0x0085_5300).into(),
            warning_soft: rgb(0x00FF_E8C8).into(),
            danger: rgb(0x00BA_1A1A).into(),
            danger_soft: rgb(0x00FF_DAD6).into(),
            custom: rgb(0x005B_21B6).into(),
            custom_soft: rgb(0x00ED_E9FE).into(),
            diff_add_bg: rgba(0x006C_491A).into(),
            diff_del_bg: rgba(0xBA1A_1A18).into(),
            scrim: hsla(0.60, 0.30, 0.12, 0.45),
        }
    }

    /// Synchronizes `gpui-component`'s theme mode and key colors with this palette.
    pub fn apply_component_theme(&self, window: Option<&mut Window>, cx: &mut App) {
        let mode = if self.is_dark {
            UiThemeMode::Dark
        } else {
            UiThemeMode::Light
        };
        ComponentTheme::change(mode, window, cx);
        let theme = ComponentTheme::global_mut(cx);
        theme.background = self.bg_panel;
        theme.tokens.background = self.bg_panel.into();
        theme.foreground = self.text_primary;
        theme.muted_foreground = self.text_muted;
        theme.border = self.border;
        theme.title_bar = self.bg_rail;
        theme.title_bar_border = self.border;
        theme.window_border = self.border_strong;
        theme.primary = self.accent;
        theme.primary_foreground = self.on_accent;
        theme.secondary = self.bg_input;
        theme.secondary_hover = self.bg_hover;
        theme.secondary_foreground = self.text_primary;
        theme.danger = self.danger;
        theme.danger_foreground = if self.is_dark {
            rgb(0x0069_0005).into()
        } else {
            rgb(0x00FF_FFFF).into()
        };
        theme.accent = self.bg_selected;
        theme.accent_foreground = self.accent_ink;
        theme.input = self.border;
    }
}
