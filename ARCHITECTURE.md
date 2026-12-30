# Architecture

`ghpkg` is a 4-crate virtual Cargo workspace targeting Arch Linux `x86_64` (Wayland primary, X11 fallback) with canonical App ID `io.github.abdalrohman.ghpkg`.

## Crate Map

```text
crates/
├── ghpkg-core/     # Headless engine: domain types, XDG paths, TOML config, locked atomic registry,
│                   # GitHub REST + AUR RPC client, candidate detector, pure-shell PKGBUILD generator,
│                   # LC_ALL=C pacman/vercmp integration, phased makepkg runner, helper policy, terminal detection
├── ghpkg-desktop/  # Pure-Rust desktop integration (zero GPUI/Vulkan): ksni StatusNotifierItem tray,
│                   # ARGB32 Arch Prism Forge tray icon rasterizer, zbus session D-Bus IPC & notifications,
│                   # XDG Desktop Portal color-scheme reader
├── ghpkg-cli/      # Thin binaries: `ghpkg` (CLI, tray daemon, completions, manpage) and
│                   # `/usr/lib/ghpkg/ghpkg-pacman-helper` (narrow Polkit-scoped pacman wrapper)
└── ghpkg-gui/      # Native `gpui-kit 1.1` Zed Workbench + Omni-Bar UI with shared Tokio runtime bridge,
                    # explicit UI state machines, and collapsible Build Console drawer

packaging/
├── arch/           # Arch Linux `PKGBUILD` and `PKGBUILD-bin` (`LicenseRef-MITNC-1.0`)
├── dbus/           # `io.github.abdalrohman.ghpkg.service` D-Bus activation file
├── desktop/        # `io.github.abdalrohman.ghpkg.desktop` (`DBusActivatable=true`)
├── icons/hicolor/  # Arch Prism Forge scalable SVG, `-symbolic.svg`, and 32–256px PNGs
├── metainfo/       # AppStream `metainfo.xml`
├── polkit/         # Narrow Polkit `.policy` bound to `/usr/lib/ghpkg/ghpkg-pacman-helper`
└── systemd/        # Opt-in `systemd --user` units (`ghpkg-tray.service`, `ghpkg-check.{service,timer}`)
```

## Dependency Flow

- `ghpkg-core` has zero UI, GPU, or D-Bus dependencies so tests run fast and headlessly.
- `ghpkg-desktop` has zero GPUI/Vulkan dependencies (`ksni 0.3` + `zbus 5`), keeping `ghpkg tray` lightweight in idle RSS and free of GPU memory.
- `ghpkg-cli` and `ghpkg-gui` are leaf binary crates depending on `ghpkg-core` and `ghpkg-desktop`.
- `ghpkg-gui` dispatches async `reqwest`/`tokio::process`/`zbus` work onto a dedicated `GuiRuntime` (multi-threaded Tokio) and feeds events back to GPUI via async channels.

## Invariants

- `#![forbid(unsafe_code)]` on every workspace crate; no `unwrap`/`expect`/`panic` in non-test production code.
- Typed `#[non_exhaustive]` errors (`thiserror`) in libraries; `anyhow` only at binary edges.
- Durable state (`~/.config/ghpkg/config.toml`, `~/.local/share/ghpkg/registry.json`) is strictly separated from disposable build caches (`~/.cache/ghpkg/{build,sources,pkgs}`).
- Registry mutations hold an advisory `std::fs::File::lock` on `registry.lock` and write via same-directory temp file + `sync_all()` + atomic `fs::rename`.
- Explicit state machines for modal and build flows (`OmniBarMode`, `ActiveModal`, `BuildPhase`, `BuildJobStatus`).
- No silent background package installation; user confirmation gates every privileged `pacman` operation, and cancellation is disabled during active root `pacman` transactions.
- Standalone Arch Linux application (`LicenseRef-MITNC-1.0`).
