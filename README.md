# Crest Launcher

A fast, lightweight Minecraft launcher built with Tauri 2, Svelte 5 and Rust.
Unofficial and maintained independently.

## Features

- **Versions**: browse and install releases and snapshots from Mojang's manifest, with SHA-1 verified downloads
- **Mods**: search and install from Modrinth, filtered by game version, loader and category
- **Servers**: live server list ping with latency, player count, MOTD and icon
- **Skins**: look up players, preview skins and apply them to your account
- **Accounts**: offline accounts and Microsoft sign-in (device code flow)
- **Settings**: RAM, Java, folders and privacy options, saved to disk

## Download

Grab the latest build from [Releases](../../releases).

| Platform | File |
|---|---|
| Windows | `.exe` installer or `.msi` |
| Linux | `.AppImage`, `.deb`, or the Arch package (`.pkg.tar.zst`) |
| macOS | `.dmg` (universal: Apple Silicon and Intel) |

A Java runtime is required to launch the game (Java 21 for current versions).

### Install notes

- **Windows**: builds are unsigned, so SmartScreen may warn. Choose *More info*, then *Run anyway*.
- **Linux AppImage**: `chmod +x Crest-Launcher*.AppImage && ./Crest-Launcher*.AppImage`
- **Debian / Ubuntu**: `sudo apt install ./Crest-Launcher*.deb`
- **Arch**: `sudo pacman -U crest-launcher-*.pkg.tar.zst`
- **macOS**: builds are unsigned. Drag the app to Applications, then right-click it and choose *Open*. If macOS still refuses, run `xattr -dr com.apple.quarantine "/Applications/Crest Launcher.app"`.

## Build from source

Requirements: [Rust](https://rustup.rs) (1.80+), Node.js 22+, and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.

```bash
npm ci
npm run tauri dev       # development
npm run tauri build     # production build and bundles
```

Linux needs `webkit2gtk-4.1` and its dev packages. On Arch you can build and install a native package instead:

```bash
cd packaging/arch && makepkg -si
```

Run the Rust tests with `cargo test --manifest-path src-tauri/Cargo.toml`.

## Continuous builds

`.github/workflows/build.yml` builds every platform on pushes to `main`, pull requests and tags:

| Job | Output |
|---|---|
| `linux` | AppImage, deb (runs the Rust tests first) |
| `arch` | `.pkg.tar.zst`, built in an Arch container with `makepkg` |
| `windows` | NSIS installer, MSI |
| `macos` | universal `.dmg` |

Every run uploads the files as workflow artifacts. Pushing a tag like `v1.0.1` also publishes a GitHub release with all files and a `SHA256SUMS.txt`. Tags containing a hyphen (`v1.1.0-rc1`) are marked as pre-releases. Keep the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` in sync with the tag.

## Microsoft sign-in

Microsoft login needs an Azure application client id. Without one, offline accounts still work.

- **Local builds**: set `MS_CLIENT_ID` in `src-tauri/src/accounts.rs`.
- **CI builds**: add a repository variable named `MS_CLIENT_ID` (Settings, Secrets and variables, Actions, Variables). The workflow injects it at build time. A client id is public, so a variable is enough.

## Project layout

```
src/                 Svelte UI (shell, pages, modals)
src/lib/             API wrappers, stores, icons
src-tauri/src/       Rust backend, one module per domain
packaging/arch/      PKGBUILD
scripts/             CI helpers
~/.crest/            runtime data: settings, accounts, versions, cache, logs
```

## License

[GPL-3.0](LICENSE)
