//! Embedded brand logo and Lucide icon asset source for `ghpkg-gui`.

use std::borrow::Cow;

use gpui_kit::assets::{Assets, IconName, icon_assets};
use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, Hsla, Result, SharedString, Styled as _, px};

/// Virtual asset path for the full-color Arch Prism Forge logo mark.
pub const LOGO_ASSET_PATH: &str = "images/ghpkg-logo.png";

const LOGO_PNG_BYTES: &[u8] =
    include_bytes!("../../../packaging/icons/hicolor/64x64/apps/io.github.abdalrohman.ghpkg.png");

icon_assets!(
    ExtraIcons,
    [
        Activity,
        Archive,
        ArrowUpRight,
        Box,
        Clock,
        Code,
        Compass,
        Download,
        FileArchive,
        FileCode,
        GitBranch,
        Layers,
        Lock,
        Package,
        Pencil,
        Scale,
        ShieldAlert,
        ShieldCheck,
        Sparkles,
        SquarePen,
        Tag,
        Terminal,
        Wrench,
        Zap
    ]
);

/// Combined asset source serving the `ghpkg` logo, extra Lucide icons, and default kit icons.
#[derive(Debug, Clone, Copy, Default)]
pub struct GhpkgAssets;

impl AssetSource for GhpkgAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO_ASSET_PATH {
            return Ok(Some(Cow::Borrowed(LOGO_PNG_BYTES)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = Vec::new();
        if LOGO_ASSET_PATH.starts_with(path) {
            items.push(SharedString::from(LOGO_ASSET_PATH));
        }
        items.extend(ExtraIcons.list(path)?);
        items.extend(Assets.list(path)?);
        Ok(items)
    }
}

/// Builds a sized, tinted Lucide [`Icon`] for inline workbench UI chrome.
pub fn ui_icon(name: IconName, size_px: f32, color: Hsla) -> Icon {
    Icon::new(name)
        .w(px(size_px))
        .h(px(size_px))
        .text_color(color)
}
