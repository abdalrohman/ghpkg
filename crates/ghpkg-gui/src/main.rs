//! Native GPUI workbench entry point for `ghpkg-gui`.

#![forbid(unsafe_code)]

mod actions;
mod cli;
mod runtime;
mod state;
mod tasks;
mod theme;
mod views;
mod workbench;

use anyhow::{Context, Result};
use clap::Parser;
use ghpkg_core::{AppConfig, AppPaths, GitHubClient};
use ghpkg_desktop::{APP_ID, read_system_color_scheme};
use gpui_kit::assets::Assets;
use gpui_kit::{
    AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

use crate::cli::GuiArgs;
use crate::runtime::{GuiRuntime, claim_gui_bus, try_focus_existing};
use crate::workbench::{GhpkgWorkbench, StartupContext};

fn main() -> Result<()> {
    let args = GuiArgs::parse();
    let paths = AppPaths::from_env().context("failed to resolve XDG paths")?;
    let config =
        AppConfig::load_or_default(&paths.config_file()).context("failed to load configuration")?;
    let rt = GuiRuntime::new()?;

    if try_focus_existing(&rt) {
        return Ok(());
    }
    let mut bus_guard = claim_gui_bus(&rt);
    let portal_scheme = rt.block_on(read_system_color_scheme());
    let github = rt
        .block_on(GitHubClient::from_env())
        .context("failed to initialize GitHub client")?;

    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        actions::register_keybindings(cx);

        let bounds = Bounds::centered(None, size(px(1220.0), px(780.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            app_id: Some(APP_ID.to_owned()),
            titlebar: Some(TitlebarOptions {
                title: Some("ghpkg".into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        let startup = StartupContext {
            paths: paths.clone(),
            config: config.clone(),
            portal_scheme,
            rt: rt.clone(),
            github: github.clone(),
            updates_only: args.updates,
            initial_package: args.package.clone(),
            bus: bus_guard.take(),
        };

        gpui_kit::open_window(options, cx, move |window, cx| {
            let entity = cx.new(|cx| GhpkgWorkbench::new(startup, window, cx));
            let close_entity = entity.clone();
            window.on_window_should_close(cx, move |_, cx| {
                close_entity.update(cx, GhpkgWorkbench::should_close_window)
            });
            entity
        })
        .detach_and_log_err(cx);
    });

    Ok(())
}
