<p align="center">
  <img src="static/img/icon.png" alt="Crest Launcher logo" width="128">
</p>

<h1 align="center">Crest Launcher</h1>

<p align="center">A fast, lightweight Minecraft: Java Edition launcher for Windows, Linux and macOS.</p>

---

Crest Launcher brings game versions, mods, servers, skins and accounts together in one desktop app. It is built with a Rust backend and a Svelte interface, and is maintained independently as an open-source project.

## Features

- **Versions**: browse and install releases from Mojang's official manifest, with SHA-1 verified downloads
- **Mods**: search and install from Modrinth, filtered by game version, loader and category
- **Servers**: live server list with latency, player count, MOTD and icon
- **Skins**: look up players, preview skins and apply them to your account
- **Accounts**: Microsoft sign-in, with offline accounts unlocked once an account that owns Minecraft: Java Edition is added
- **Settings**: control memory, Java, folders and privacy options

## Privacy and security

- Sign-in uses Microsoft's device code flow, so the launcher never sees your password.
- Account data is stored locally on your computer.

## Tech stack

| Layer | Technology |
|---|---|
| App framework | Tauri 2 |
| Backend | Rust, Tokio, Reqwest, Serde |
| Interface | Svelte 5 |
| Build tool | Vite |
| Automation | GitHub Actions |

## Platforms

| Platform | Packages |
|---|---|
| Windows | `.exe`, `.msi` |
| Linux | `.AppImage`, `.deb`, `.pkg.tar.zst` |
| macOS | `.dmg` (universal) |

## License

Released under the [GPL-3.0](LICENSE).

---

<sub>Crest Launcher is an unofficial project and is not affiliated with or endorsed by Mojang or Microsoft.</sub>
