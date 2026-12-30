//! Zed-style workbench actions and keyboard shortcut registration.

use gpui_kit::{App, KeyBinding, actions};

/// Key-context identifier attached to the root workbench container.
pub const WORKBENCH_CONTEXT: &str = "GhpkgWorkbench";

actions!(
    ghpkg,
    [
        FocusOmniBar,
        SelectPrevPackage,
        SelectNextPackage,
        TabOverview,
        TabPkgbuild,
        TabReleaseNotes,
        CheckUpdates,
        BuildSelected,
        UpdateAll,
        EditPkgbuild,
        ToggleConsole,
        OpenSettings,
        DismissOverlay,
        QuitWindow,
    ]
);

/// Registers all workbench keyboard shortcuts.
///
/// Single-key navigation bindings (`j`, `k`, `/`, `1`, `2`, `3`) are scoped to
/// [`WORKBENCH_CONTEXT`] so focused text inputs capture characters normally.
pub fn register_keybindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-k", FocusOmniBar, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("/", FocusOmniBar, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("up", SelectPrevPackage, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("k", SelectPrevPackage, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("down", SelectNextPackage, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("j", SelectNextPackage, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("1", TabOverview, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("2", TabPkgbuild, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("3", TabReleaseNotes, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-r", CheckUpdates, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("f5", CheckUpdates, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-u", BuildSelected, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-shift-u", UpdateAll, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-e", EditPkgbuild, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-j", ToggleConsole, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("escape", DismissOverlay, Some(WORKBENCH_CONTEXT)),
        KeyBinding::new("ctrl-q", QuitWindow, Some(WORKBENCH_CONTEXT)),
    ]);
}
