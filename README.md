<p align="center">
  <img src="packaging/icons/hicolor/scalable/apps/io.github.abdalrohman.ghpkg.svg" width="96" height="96" alt="ghpkg Arch Prism Forge logo" />
</p>

<h1 align="center">ghpkg</h1>

<p align="center">
  Install, track, and update GitHub apps natively on Arch Linux.
</p>

---

## Highlights

- **Native GPUI Workbench (`ghpkg-gui`)** — 3-region Zed-style master-detail inspector (`Overview`, `PKGBUILD` with diff + persistent `Overrides`, `Release Notes`) paired with a unified **Omni-Bar** (`Ctrl+K`/`/`) for filtering tracked packages or inspecting pasted GitHub URLs inline, plus a collapsible bottom **Build Console** drawer.
- **Pure-Shell `PKGBUILD` Engine (`ghpkg-core`)** — Ranks install candidates (`ArchPkg > BinArchive > RawBinary > AppImage > Deb > Rpm > Source`), embeds upstream SHA-256 verification when available, generates zero-Python Arch `PKGBUILD`s, and protects local edits with SHA-256 hash tracking, unified diffs, and `.bak` backups.
- **Phased Unprivileged Builds & Scoped Polkit Helper** — Runs `makepkg --printsrcinfo` and `makepkg -fC` unprivileged with safe process-group cancellation (`SIGTERM → SIGKILL`), while limiting privilege escalation to `/usr/lib/ghpkg/ghpkg-pacman-helper` (never interrupting active `pacman` transactions).
- **Split Lightweight Tray Daemon (`ghpkg tray`)** — Pure-Rust `StatusNotifierItem` (`ksni`) + session D-Bus IPC & notifications with zero idle GPU/Vulkan overhead; launches and closes `ghpkg-gui` on demand.
- **Arch Linux First** — `x86_64` primary, Wayland primary with X11 fallback, `System` (portal-synced) / `Dark` / `Light` themes, AppStream + `.desktop` + Hicolor icons + Polkit policy + `systemd --user` units + shell completions & man page.

## Requirements

- **Platform:** Arch Linux / Arch-based distributions (`x86_64`)
- **MSRV:** Rust `1.101.0` (Edition 2024, Cargo resolver 3)
- **Runtime:** `pacman`, `polkit`, `openssl`, `fontconfig`, `wayland`, `libxkbcommon`, `vulkan-icd-loader`
- **Optional:** `github-cli` (`gh auth token` for higher API rate limits), `xdg-utils`

## Quickstart

### Build from Source

```bash
# Run the full quality gate (fmt, clippy, nextest, doctest, file-size, deny, shear, rustdoc)
just check

# Inspect resolved XDG paths and App ID
cargo run -p ghpkg-cli -- paths

# Build and install via Arch PKGBUILD
cd packaging/arch
makepkg -si
```

### Opt-in `systemd --user` Units

Neither unit is force-enabled on install. Enable whichever you prefer:

```bash
# Start the lightweight system tray daemon with your graphical session
systemctl --user enable --now ghpkg-tray.service

# Enable periodic background update checks (notifies without silently installing)
systemctl --user enable --now ghpkg-check.timer
```

## CLI Reference

```text
ghpkg list [--json]                  List tracked GitHub packages
ghpkg inspect <url|owner/repo>       Inspect repo and rank install candidates
ghpkg add <url|owner/repo>           Track repo and generate its PKGBUILD
ghpkg install <url|owner/repo>       Track, generate, build, and install
ghpkg check [--notify] [--json]      Check tracked repos for updates
ghpkg update <owner/repo>            Rebuild and install an update
ghpkg update-all                     Update all packages with updates ready
ghpkg edit <owner/repo>              Open PKGBUILD in $VISUAL/$EDITOR
ghpkg set-mode <owner/repo> <mode>   Switch between release and git tracking
ghpkg remove <owner/repo> [--uninstall]
ghpkg tray                           Run the StatusNotifierItem tray daemon
ghpkg open [--updates]               Open or focus the ghpkg-gui workbench
ghpkg completions <shell>            Generate bash/zsh/fish completions
ghpkg manpage                        Generate roff man page (ghpkg.1)
ghpkg paths                          Print XDG dirs and canonical App ID
```

## Workbench Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` / `/` | Focus Omni-Bar (filter or inspect GitHub URL) |
| `↑` / `↓` / `j` / `k` | Navigate tracked packages |
| `1` / `2` / `3` | Switch Inspector tab (`Overview` / `PKGBUILD` / `Release Notes`) |
| `Ctrl+R` / `F5` | Check GitHub for updates |
| `Ctrl+U` | Build or update selected package |
| `Ctrl+Shift+U` | Update all packages with pending updates |
| `Ctrl+E` | Edit `PKGBUILD` in `$EDITOR` |
| `Ctrl+J` | Toggle Build Console drawer |
| `Ctrl+,` | Open Settings |
| `Esc` | Dismiss popover or modal |
| `Ctrl+Q` | Close GUI window (warns if a build is active) |

## Documentation

- Architecture & invariants: [ARCHITECTURE.md](./ARCHITECTURE.md)

## License

Licensed under the **MIT + NO CLAUDE License (MITNC-1.0)** (`LicenseRef-MITNC-1.0`). See [LICENSE](./LICENSE).
