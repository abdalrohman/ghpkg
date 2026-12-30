//! Command-line arguments for the `ghpkg-gui` desktop workbench binary.

use clap::Parser;

/// Native GPUI workbench for `ghpkg`.
#[derive(Debug, Parser)]
#[command(
    name = "ghpkg-gui",
    version,
    about = "Native Arch Linux workbench for ghpkg"
)]
pub struct GuiArgs {
    /// Open directly filtered to packages with available updates.
    #[arg(long)]
    pub updates: bool,

    /// Preselect the specified tracked repository (`owner/repo`).
    #[arg(long, value_name = "REPO_ID")]
    pub package: Option<String>,
}
