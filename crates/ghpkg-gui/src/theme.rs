//! Arch Prism Forge color tokens synced with `System`, `Dark`, and `Light` theme modes.

use ghpkg_core::ThemeMode;
use ghpkg_desktop::SystemColorScheme;
use gpui_kit::component::{Theme as ComponentTheme, ThemeMode as UiThemeMode};
use gpui_kit::{App, Hsla, Window, hsla, rgb, rgba};

/// Resolved surface and semantic color palette for the `ghpkg` workbench.
#[derive(Debug, Clone, Copy)]
pub struct WorkbenchPalette {
    /// True when the resolved palette is dark.
    pub is_dark: bool,
    /// Root window background.
    pub bg_app: Hsla,
    /// Titlebar and left sidebar background.
    pub bg_sidebar: Hsla,
    /// Inspector panel background.
    pub bg_panel: Hsla,
    /// Elevated popover, card, and modal background.
    pub bg_elevated: Hsla,
    /// Input field background.
    pub bg_input: Hsla,
    /// Hover highlight background.
    pub bg_hover: Hsla,
    /// Active selection background.
    pub bg_selected: Hsla,
    /// Console drawer background.
    pub bg_console: Hsla,
    /// Hairline border color.
    pub border: Hsla,
    /// Primary text ink.
    pub text_primary: Hsla,
    /// Secondary descriptive text ink.
    pub text_secondary: Hsla,
    /// Muted metadata text ink.
    pub text_muted: Hsla,
    /// Brand Arch Cyan accent (`#1793D1`).
    pub accent: Hsla,
    /// Hover/highlight Sky Pulse accent (`#38BDF8`).
    pub accent_bright: Hsla,
    /// Translucent accent pill fill.
    pub accent_soft: Hsla,
    /// Up-to-date / verified Emerald (`#10B981`).
    pub success: Hsla,
    /// Update ready / caution Amber (`#F59E0B`).
    pub warning: Hsla,
    /// Translucent warning fill.
    pub warning_soft: Hsla,
    /// Error / destructive Crimson (`#EF4444`).
    pub danger: Hsla,
    /// Translucent danger fill.
    pub danger_soft: Hsla,
    /// Custom `PKGBUILD` badge tint.
    pub custom: Hsla,
    /// Translucent custom badge fill.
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

    /// Deep Slate + Arch Cyan dark workbench palette.
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg_app: rgb(0x000B_1220).into(),
            bg_sidebar: rgb(0x000F_172A).into(),
            bg_panel: rgb(0x000D_1526).into(),
            bg_elevated: rgb(0x0013_1D31).into(),
            bg_input: rgb(0x0018_233A).into(),
            bg_hover: rgb(0x001C_2942).into(),
            bg_selected: rgba(0x1793_D12E).into(),
            bg_console: rgb(0x0009_0F1A).into(),
            border: rgb(0x001E_2D45).into(),
            text_primary: rgb(0x00E2_E8F0).into(),
            text_secondary: rgb(0x0094_A3B8).into(),
            text_muted: rgb(0x0064_748B).into(),
            accent: rgb(0x0017_93D1).into(),
            accent_bright: rgb(0x0038_BDF8).into(),
            accent_soft: rgba(0x1793_D126).into(),
            success: rgb(0x0010_B981).into(),
            warning: rgb(0x00F5_9E0B).into(),
            warning_soft: rgba(0xF59E_0B22).into(),
            danger: rgb(0x00EF_4444).into(),
            danger_soft: rgba(0xEF44_4422).into(),
            custom: rgb(0x00A7_8BFA).into(),
            custom_soft: rgba(0xA78B_FA22).into(),
            diff_add_bg: rgba(0x10B9_811C).into(),
            diff_del_bg: rgba(0xEF44_441C).into(),
            scrim: hsla(0.61, 0.45, 0.03, 0.72),
        }
    }

    /// Clean Slate + Arch Cyan light workbench palette.
    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg_app: rgb(0x00F1_F5F9).into(),
            bg_sidebar: rgb(0x00F8_FAFC).into(),
            bg_panel: rgb(0x00FF_FFFF).into(),
            bg_elevated: rgb(0x00FF_FFFF).into(),
            bg_input: rgb(0x00F1_F5F9).into(),
            bg_hover: rgb(0x00E2_E8F0).into(),
            bg_selected: rgba(0x1793_D11F).into(),
            bg_console: rgb(0x000F_172A).into(),
            border: rgb(0x00CB_D5E1).into(),
            text_primary: rgb(0x000F_172A).into(),
            text_secondary: rgb(0x0047_5569).into(),
            text_muted: rgb(0x0064_748B).into(),
            accent: rgb(0x0017_93D1).into(),
            accent_bright: rgb(0x0002_84C7).into(),
            accent_soft: rgba(0x1793_D11A).into(),
            success: rgb(0x0005_9669).into(),
            warning: rgb(0x00D9_7706).into(),
            warning_soft: rgba(0xD977_061C).into(),
            danger: rgb(0x00DC_2626).into(),
            danger_soft: rgba(0xDC26_261A).into(),
            custom: rgb(0x007C_3AED).into(),
            custom_soft: rgba(0x7C3A_ED18).into(),
            diff_add_bg: rgba(0x0596_691A).into(),
            diff_del_bg: rgba(0xDC26_2618).into(),
            scrim: hsla(0.60, 0.30, 0.12, 0.45),
        }
    }

    /// Synchronizes `gpui-component`'s theme mode with this palette.
    pub fn apply_component_theme(&self, window: Option<&mut Window>, cx: &mut App) {
        let mode = if self.is_dark {
            UiThemeMode::Dark
        } else {
            UiThemeMode::Light
        };
        ComponentTheme::change(mode, window, cx);
    }
}
