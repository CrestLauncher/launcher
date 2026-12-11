# Crest Launcher

A Minecraft launcher built with **Tauri 2 + Svelte 5 + Rust**, recreated 1:1 from the
Crest mockups (`account/main/modpage/server/settings/skins/version.html`).

![screenshot](docs-screenshot.png)

## Feature map (mockup → implementation)

| Mockup | Where | What's real |
|---|---|---|
| main.html | `PlayPage.svelte` | Launch button, news + changelog panels (from Rust `news`), recent servers list (persisted `~/.crest/recent-servers.json`) |
| version.html | `PlayPage.svelte` (picker) | 3-view version picker (majors → subs → detail) fed by the **Mojang Piston manifest**; search; loader switch (Crest/Vanilla); addons |
| modpage.html | `ModsPage.svelte` | **Modrinth search API** with game-version/loader/category/environment facets, sort, include/exclude filter logic, install-into-version |
| server.html | `ServersPage.svelte` | Cracked/No Cracked/All mode menu, search, live **Server List Ping** (handshake+status over TCP, real latency/players/MOTD/favicon) |
| skins.html | `SkinsPage.svelte` | Trending/Tagged/New/Random tabs (rotating real Mojang profiles), username search, per-player skin face render, apply-skin to account |
| settings.html | `SettingsModal.svelte` | 5-tab modal (General/Java/Mods/Folders/Privacy) with RAM sliders, segments, checkboxes, dropdowns; all values persist to `~/.crest/settings.json` |
| account.html | `AccountDrawer.svelte` | Account list with select/delete (two-step "Sure?"), add offline account (regex-validated, standard offline UUID via MD5), full **Microsoft device-code login flow** (needs `MS_CLIENT_ID`), skin avatar per account |

## Backend (Rust) commands

`versions` (Piston manifest, SHA-1 verified downloads of client/libraries/assets),
`launch` (JVM args incl. Aikar flags, classpath from version JSON, auth injection,
process spawn with stdout streamed into the console panel, kill/running state),
`mods` (Modrinth), `skins` (Mojang session server + base64 texture decode),
`accounts` (offline + Microsoft device-code + XBL/XSTS/Minecraft profile chain),
`servers` (SLP protocol with varint coding), `settings` (JSON persistence),
`news`. All network downloads stream progress events (`console://progress`) to the UI.

## Run

```bash
# Linux desktop with webkit2gtk installed:
npm install
npm run tauri dev      # development
npm run tauri build    # production binary + bundles
```

Rust unit tests: `cd src-tauri && cargo test` (17 tests: MD5 vectors, offline
UUIDs, varint round-trips, base64, family grouping…).

### Sandbox note
This repo was built in a sandbox without webkit2gtk on the host. The toolchain
(libraries, schemas, icons) lives under `.tools/`, and `scripts/run_app.sh`
launches the built app under `bubblewrap` + `Xvfb` with software GL. On a normal
desktop none of that is needed — `npm run tauri dev` just works.

## Microsoft sign-in
Set your Azure app client id in `src-tauri/src/accounts.rs` (`MS_CLIENT_ID`).
Without it, offline accounts still work fully.

## Layout

```
src/                  Svelte UI (App shell, 4 pages, 2 modals)
src/lib/              api.js (typed invoke wrappers), stores.js, icons.js (from mockups)
src-tauri/src/        Rust backend, one module per domain
~/.crest/             runtime data (settings, accounts, instances, cache)
```
