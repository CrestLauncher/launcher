# Changelog

All notable changes to Crest Launcher are documented here.

## [1.0.0-alpha.19] - 2026-12-23

- Launcher version bumped to `1.0.0-alpha.19` (npm/Tauri/Rust/Arch metadata).
- Corrupt or unreadable `accounts.json` / `settings.json` files are now backed
  up to a unique timestamped `.bak` file instead of being silently overwritten,
  and startup warnings are surfaced in the console and toast notifications.
  Missing config files continue to behave as a normal first run.
- Microsoft access and refresh tokens moved to the OS keychain via `keyring`,
  with automatic verified migration from plain-text `accounts.json`, deletion
  on account removal, and a restricted `0600` (Unix) fallback file with a
  warning when no keychain is available. Tokens are never logged.
- Self-updater now aborts and deletes the downloaded asset if `SHA256SUMS.txt`
  is missing, fails to download, lacks an entry for the asset, or disagrees
  with the computed SHA-256 digest.
- Replaced the old placeholder analytics toggle with a minimal opt-in anonymous
  active-user heartbeat (`CREST_ANALYTICS_URL`) backed by the new
  `analytics-worker/` Cloudflare Worker. Defaults to off, asks once on first
  launch when configured, and sends only a random install UUID v4 (no
  usernames, accounts, tokens, or IPs). Active counts (24h/7d/30d) are read on
  the backend via `GET /stats` and are not shown in the launcher.
- Lowered the minimum window size to `1100×650` with compact responsive layout
  rules and clamped initial window sizing so smaller screens never start with
  an oversized window.
- Badge registration now sends nothing until the user explicitly agrees via a
  one-time consent dialog (skipped when `CREST_REGISTER_URL` is unset),
  disclosing what is sent including offline usernames. Existing users are asked
  once after updating; the choice remains editable in Settings → Privacy.
- Replaced `"csp": null` with a strict Content Security Policy (no
  `unsafe-inline` or `unsafe-eval` for scripts) allowing Tauri IPC, Google
  Fonts, inline styles, `data:`/`blob:` images, and the remote skin, mod, and
  server image/media hosts used by the app.
- `launch_game` now atomically refuses concurrent or duplicate launches via an
  RAII guard (and checks if a game is already running) without resetting UI
  state or cancelling an active launch.
- Split `src-tauri/src/mods.rs` into `src-tauri/src/mods/` (`types`, `search`,
  `install`, `updates`, `modpacks`, and `mod.rs`) with all command names and
  tests preserved.
- Split `src/lib/pages/PlayPage.svelte` into `VersionPicker`, `NewsPanel`,
  `ChangelogPanel`, and `RecentServersPanel` components under
  `src/lib/components/play/`.
- CI workflow (`.github/workflows/build.yml`) now passes `--locked` to
  `cargo test` and removes the outdated lockfile comment.

## [1.0.0-alpha.18] - 2026-12-18

- Launcher version bumped to `1.0.0-alpha.18` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The self-updater now shows a dialog with a real progress bar —
  "Downloading update…", "Verifying update…", "Installing update…" — instead
  of working silently in the background.
- Launching now has a proper **Loading Minecraft…** stage: the button only
  switches to "GAME RUNNING" once the game window/renderer is actually up
  (with a timeout fallback), instead of the instant the JVM starts.
- NULL Engine now installs from `CrestLauncher/nullengine` matching your
  selected Fabric game version (e.g. `nullengine-1.21.7.jar`,
  `nullengine-1.20.5.jar`), checking the latest release first and falling
  back to recent releases when needed.
- Added a Discord button next to the GitHub button in the Settings footer.
- Repeated console lines (like chat spam) now collapse into a single line
  with a `×N` badge and update on the latest timestamp, with frame-batched
  UI updates so bursts no longer flood or lag the launcher.
- Added **Mod Menu** (`modmenu`) to the Fabric essentials preset.

## [1.0.0-alpha.17] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.17` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The launch button now shows what it's doing — "Installing performance
  mods…", "Checking Java…", "Downloading Java 25…", "Downloading assets…",
  "Setting up Fabric…", "Starting Minecraft…" — instead of sitting silent,
  and it reacts the instant you click Launch.
- Added a **Kill Minecraft** button while the game is running.
- Auto-updates on Arch and .deb now reopen the launcher after installing;
  the relaunch used to fail silently and leave it closed.
- Version installs no longer stall the progress bar at 50% and then jump to
  100%: asset progress is now measured in bytes over the assets that are
  actually missing.
- Closing the launcher window now actually exits the process. Previously it
  could stay alive in the background after the window was gone, so an in-flight
  install (a slow Fabric download, say) could finish later and spawn Minecraft
  with no visible launcher.

## [1.0.0-alpha.16] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.16` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Fixed offline skins not showing in single-player on Minecraft 26.3:
  the generated skin pack declared a pre-1.21.9 format range, which
  1.21.9+ rejects outright, so the pack was silently ignored. 26.3 now
  declares its real resource format, and unknown future versions stay
  at or above the 1.21.9 baseline.
- The performance preset is now a full Lunar-style bundle: real Entity
  Culling (the old entry was an unrelated Forge-only project, so
  Fabric/NeoForge installed nothing), plus More Culling,
  BadOptimizations, Noisium, Krypton and ThreadTweak on Fabric and the
  closest equivalents on NeoForge/Forge.
- Fresh instances start with stronger fast graphics defaults (lower
  render/simulation distance, fast graphics, no smooth lighting or
  entity shadows, minimal particles, biome blend off).
- Removed the manual "Performance preset" JVM button from Settings;
  JVM arguments are still editable by hand.

## [1.0.0-alpha.15] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.15` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The window now opens at 1440×900 and can't shrink below that,
  so layouts no longer crush or overlap when you resize.
- Fixed the version-picker detail view: long descriptions no
  longer clip under the header or push the Select button off
  the edge — everything is reachable by scrolling. Spacing is
  now even, the Select button is bigger and easier to hit, and
  empty notes collapse instead of leaving a gap.
- The Mods page preset buttons are gone — presets already
  install themselves on launch, so the buttons were just noise.
- Update checks now handle GitHub's rate limits gracefully
  (a clear "try again in a few minutes" instead of a raw HTTP
  error), and remember the last check across restarts so they
  stay free via 304 responses.
- Picker notes rewritten short and plain, with no other
  launcher references.
- Large downloads are steadier on slow connections: progress
  no longer floods the console, files pull in parallel chunks,
  and interrupted downloads resume instead of restarting from
  zero.
- The console gained a Clear button.
- Server tag filters now wrap onto multiple lines instead of
  scrolling sideways, so no tag is hidden off-screen.
- The Skins page shows a pulsing skeleton model while skins
  load.

## [1.0.0-alpha.14] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.14` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Presets now install themselves: first launch of a modded
  version automatically installs the performance bundle (Sodium
  and friends, now including Sodium Extra, Entity Culling and
  ModernFix where builds exist), and Crest profiles also get
  the essentials bundle (AppleSkin, Jade, Xaero's Minimap +
  World Map). Both are toggleable in Settings > Mods & Loaders,
  and the Mods page buttons remain for manual reinstalls.
- The Crest version picker is curated to supported lines:
  26.x (except 26.4 for now), 1.21.x, 1.20.x, 1.19.x, 1.18.x,
  1.17.x, 1.16.x, 1.12.x, 1.8.x and 1.7.x. The Vanilla profile
  still lists every release.
- Version-picker notes rewritten short and plain — no mod
  name-dropping, no other-launcher references.

## [1.0.0-alpha.13] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.13` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The "What's new" dialog now speaks human: entries are written
  in plain language and developer-only details stay in the
  Changelog panel where they belong.
- The Crest version picker is curated to supported versions
  (26.x, the newest 1.21.x, 1.20.1, 1.16.5); the Vanilla profile
  keeps the full version list.
- New Performance preset in the Mods page installs the FPS mod
  bundle for your loader (Sodium and friends) in one click —
  mods without a build for your version are skipped. Fresh
  instances also get fast graphics defaults, and the RAM slider
  now shows the recommended amount for your machine.
- Settings gains a one-click JVM performance preset and a
  "Force discrete GPU" toggle for hybrid laptops, so the game
  stops silently running on the weak integrated GPU.
- Arch and .deb installs now truly auto-update: after
  downloading, the launcher asks for your password through your
  system's own prompt and installs + restarts itself. Cancel
  that prompt anytime and you'll get the manual install command
  instead.

## [1.0.0-alpha.12] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.12` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The launcher now updates itself: it regularly checks for a
  newer version in the background, downloads it safely, and
  installs it automatically — but never while you're playing.
  Updates wait and apply themselves as soon as you close the
  game. There's also a manual "Check now" button in Settings.
- First launch after an update shows a "What's new" dialog with
  that version's highlights (once per version).
- Offline accounts can now be renamed from the account drawer
  with the Edit button — handy if you typed your name with the
  wrong capitalization. Microsoft account names stay as-is, since
  premium servers require the exact spelling from your profile.
- Various under-the-hood fixes and cleanups.

## [1.0.0-alpha.11] - 2026-12-16

- Launcher version bumped to `1.0.0-alpha.11` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The Mods pager now sits at the end of the scrollable results
  (scroll down to reach it; paging still returns to the top).
- Microsoft sign-in now opens a launcher-styled modal with the
  device code, Copy button and live waiting state (the actual
  sign-in still opens in your browser, as Microsoft requires).
- Recent Servers show each server's icon (older entries are
  backfilled by a one-time ping, which also refreshes player
  counts), row text truncates cleanly when the window narrows,
  and mod installs auto-select your profile's modloader instead
  of asking every time.
- Notifications redesigned as status cards with a kind-colored
  accent edge, status icon, and dismiss button.
- Latest News is no longer hardcoded: entries live in `news.json`
  in the repo and are fetched at startup (editable on GitHub
  without an app update), with the built-in announcement kept as
  the offline fallback.

## [1.0.0-alpha.10] - 2026-12-15

- Launcher version bumped to `1.0.0-alpha.10` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The Mods page gained a Delete button for installed mods and a
  loader choice when downloading (no more silently downloading
  another loader's build); installed state now refreshes when the
  window regains focus, and the pager moved to the bottom.
- Loader installation now streams progress output in the console
  and Cancel works during the Java/Fabric/Forge download stages
  (previously those stages were silent and uncancellable).
- Launches now use the per-version instance as the game directory,
  so installed mods, resource packs and shaders actually load
  in-game (previously the game looked in the shared root folder).

## [1.0.0-alpha.9] - 2026-12-15

- Launcher version bumped to `1.0.0-alpha.9` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Modrinth browsing gained the missing filters: Resource Packs
  have Categories, Features and Resolutions; Shaders have
  Categories, Features, Performance Impact and Loaders; Modpacks
  gained a Loader filter; and there is a new Datapacks tab
  (installs to the instance `datapacks/` folder).
- Fixed facet fallbacks (loader/tag groups no longer lost when one
  Modrinth endpoint fails), kept `.zip` files out of the mods
  folder, and fixed the `8x-` resolution label.
- The Play page launch button now shows the selected profile and
  modloader (e.g. `Vanilla · NeoForge`, `LAUNCHING CREST FABRIC`);
  picker addon tiles gained text labels and the Mods page explains
  when a no-modloader profile blocks installs.
## [1.0.0-alpha.8] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.8` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- The Mods page gained a pager, per-type category filters for
  Modpacks/Resource Packs/Shaders, and a guard for vanilla
  profiles (installs explain that a modloader is needed).
- Servers you copy/play from the launcher are recorded in
  Recent Servers on the Play page.
- Settings > Folders gained a Mods folder row (Browse opens it
  in your file manager).

## [1.0.0-alpha.7] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.7` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Discord Rich Presence now also shows an idle "In launcher"
  status while no game is running, switching to the game
  version/loader on launch and back on exit.
- Mod cards show "Installed" for mods already installed in the
  selected version.
- Settings > Folders "Browse" buttons open the folder in your
  file manager (native Linux file managers like Dolphin/Thunar
  are preferred).
- The in-launcher changelog no longer shows sections without a
  date (such as `[Unreleased]`).
- Downloaded Java runtimes keep their executable bits (fixes
  "Permission denied" on first launch with a downloaded runtime).

## [1.0.0-alpha.6] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.6` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Browse and install Modpacks, Resource Packs, and Shaders from
  the Mods page, alongside mods.
- Mod installs resolve required dependencies automatically;
  launch checks offer mod updates, missing-dependency installs,
  and compatibility warnings — with hard conflicts able to block
  launch when that setting is on.
- Discord Rich Presence shows the running game version and
  loader with elapsed time (crest_logo/minecraft artwork).
- The 3D skin preview shows a floating Minecraft nametag.

## [1.0.0-alpha.5] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.5` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Server banners now play their animations: listing banners render
  as muted looping videos when visible (with the static poster as
  fallback), and the placeholder icon no longer shows through
  behind banners.
- Server gamemode tags are multi-select: pick several tags to see
  only servers carrying all of them.

## [1.0.0-alpha.4] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.4` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Offline skin pack: legacy versions (1.6–1.12, including 1.8) now
  use the correct `entity/steve.png` / `entity/alex.png` paths
  (verified against the 1.8.9 jar, hash-parity selection included).
- Offline skin pack: 1.21.9+ and 26.x versions use plain-integer
  `min_format`/`max_format` matching vanilla's own packs (exact
  values through 26.4, wide-open range for future versions), with
  the same targeted default-skin variant verified on 26.4.

## [1.0.0-alpha.3] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.3` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Offline applied skins now show on your own player in multiplayer
  (offline-mode servers) as well as singleplayer, under both the
  Vanilla and Crest-base launches: the generated resource pack now
  targets only your UUID's assigned default-skin variant instead
  of every default skin.
- The 3D skin preview canvas fills the preview pane, stays
  contained when the window is resized, and shows a floating
  Minecraft-style nametag above the model's head.
- Build is warning-clean.

## [1.0.0-alpha.1] - 2026-12-14

- Launcher version bumped to `1.0.0-alpha.1` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label). This is a test build for
  the in-game skin changes below; `1.0.0-beta.2` remains Latest.
- Applied skins now show **in game**: Microsoft accounts set the
  skin on their Mojang profile (visible in singleplayer and
  multiplayer, with slim/classic detection and token refresh),
  and offline accounts get a generated resource pack so the skin
  shows in singleplayer.
- Catalog skins are applied exactly as previewed (stored texture,
  no player lookup) and render posed in the account drawer; the
  drawer itself now floats with a gap and rounded corners, and
  captures a posed snapshot when a skin is applied.
- The news panel header (date, title, arrows) stays pinned while
  scrolling, like the changelog.
- Default avatar corrected to a genuine posed Steve; duplicate
  `guest.jpg`/`pixel.png` avatars removed.
- Skin fetching hardened (validated https-only downloads with
  size caps) and applied skins target the selected account only.

## [1.0.0-beta.2] - 2026-12-14

- Launcher version bumped to `1.0.0-beta.2` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label).
- Offline accounts now show a full-body Steve pose in the account
  drawer instead of the `pixel.png` placeholder.
- The 3D skin preview keeps showing after switching skins: the
  existing viewer canvas is moved into the rebuilt preview stage
  instead of being left in the removed DOM.
- CI actions bumped off deprecated Node 20 (`actions/cache` v6,
  `actions/setup-java` v6).

## [1.0.0-beta.1] - 2026-12-14

- Launcher version bumped to `1.0.0-beta.1` (npm/Tauri/Rust/Arch
  metadata and the Settings footer label) for the beta.1 tag.
- RAM sliders now size from the machine's installed memory
  (new `system_memory` backend command: `/proc/meminfo` on Linux,
  `sysctl` on macOS, `GlobalMemoryStatusEx` on Windows) instead of
  hardcoded 16 GB / 8 GB ranges; a saved allocation above the real
  RAM is clamped on open.
- Instance downloads can be cancelled: a Cancel download button
  shows under the launch pill while working, backed by a backend
  cancel flag that aborts the install (client jar race, libraries,
  assets) and resets state to ready. Pressing Launch also reopens
  the console if it was hidden.
- Server cards show a live "N playing" badge (the ping's online
  player count) in the banner corner.
- Offline accounts can be created without a Microsoft account:
  the require-Microsoft-for-offline gate is removed entirely
  (backend const/setting, launch block, drawer check, and the
  hidden Debug toggle), so offline accounts and Guest launches
  are allowed by default. Old `requireMsForOffline` keys in
  existing settings files are ignored.
- Release workflow: artifact names are normalized/flattened before
  checksumming, and `workflow_dispatch` gained an optional release
  tag input so a release can be published manually from CI.
- The in-app Changelog now reads this `CHANGELOG.md` (one entry per
  version section) instead of GitHub release notes, and its
  version/date/pager header stays pinned while the notes scroll.
- Windows beta builds ship the NSIS installer only: the MSI (WiX)
  target rejects non-numeric prerelease identifiers such as
  `beta.1`.
- Both Windows installers use the launcher icon: the MSI through the
  app icon and NSIS setup/uninstaller through explicit
  `installerIcon`/`uninstallerIcon` entries (NSIS otherwise falls
  back to its generic icon).
- Build warnings cleaned up: test-only ping helpers and the
  Linux-only RAM parser are `cfg`-gated, and the lazy 3D
  skin-viewer chunk no longer trips Vite's default size warning.

## [1.0.0-beta] - 2026-12-13

- Server search now queries the whole minecraft-server-list.com
  catalog (its POST `/searcher/` form) instead of filtering only
  the 20 servers on the current listing page — searching
  "hypixel" now finds Hypixel even though it isn't on page 1.

- Server cards are black now (hover slightly lifted), the mode menu
  gains a middle "All" option alongside Cracked/Premium, empty
  searches show "Sorry, no server could be found matching this
  search criteria.", and each card lists its gamemode tags (Prison,
  Towny, Lifesteal, …) parsed from the listing's tag badges.

- Server cards now show the server IP under the name and copy it on
  click; the SLP response parser is fixed (it mis-skipped the JSON
  string-length varint, so every ping failed and cards had no
  favicon/MOTD/players), MOTDs flatten chat components properly,
  listing-site logos back up missing favicons, and browse loads faster
  (2.5 s ping timeout at 16-way concurrency, 60 s result cache, no
  duplicate initial fetch).

- Servers browse now pulls live listings from
  minecraft-server-list.com (`/`, `/page/N/`, `/sort/<Tag>/…`),
  replacing the Cracked/Premium dropdown with gamemode tag chips
  (All, Survival, SkyBlock, Prison, Earth, …); cards use the
  listing's banner/logo when a server sends no favicon, and the
  curated built-in directory remains as the offline fallback.
  Paging is server-side (the Prev/Next buttons fetch the next
  listing page).

- Servers page now has a real directory: a curated built-in list
  (premium: Hypixel, Wynncraft, CubeCraft, Mineplex; cracked:
  DonutSMP, PikaNetwork, JartexNetwork, BlocksMC, ExtremeCraft,
  LemonCloud) pinged live and ranked by players, with the
  Cracked/Premium menu actually filtering (auth type isn't
  in the ping protocol, so the category comes from the directory;
  your recent servers join in All mode). Added an Add Server form
  (address + optional name) and made the pager functional
  (10 per page, client-side).

- Skins grid previews now reveal one by one (each render loads
  before the next starts, skeleton until its turn), the sidebar 3D
  viewer preloads the texture (Mojang entries via the backend data
  URL) and forces a full-resolution redraw so it no longer sits
  blurry while the texture arrives, and skin cards keep the
  mockup's fixed portrait aspect ratio at every window size.

- Skins page: real pagination (Page 1/2/… now reloads the next
  SkinMC catalog page), faster loads (gzip-decoded catalog fetch,
  10-minute catalog cache, and parallel Mojang lookups in the
  fallback), a mouse-draggable 3D preview in the sidebar
  (skinview3d, lazily loaded, static render as fallback), and no
  orange selected-card/tab borders. Mods page view sizes are now
  5/10/20/50/100.

- Skins browsing now uses the SkinMC catalog for Trending (popular),
  New (latest), Random, and Tagged (tag picker; `tagged:<slug>`
  pages) — Mojang has no catalog/tags API, so entries are parsed
  from SkinMC's public pages and fall back to the curated
  famous-players list via Mojang when unreachable. Username search
  still goes straight to Mojang. Applying a skin shows everywhere:
  the topbar chip renders the skin's face and the accounts drawer
  renders the full 3D body (both via the applied skin's source UUID;
  uploads fall back to the stored texture).

- Mods page now runs on live Modrinth data: the sidebar's game
  versions (all releases, newest first), loaders, and category tags
  are fetched from Modrinth's `/tag/game_version`, `/tag/loader`, and
  `/tag/category` endpoints (cached for an hour, with manifest /
  baked-in fallbacks when offline). Fixed the filters returning
  nothing — facet values are now the lowercase slugs Modrinth stores
  (`categories:fabric`, not `Fabric`; Environment maps to
  required/optional client/server-side facets). Loader/category
  exclusions (the Ban marks) are honored via backend post-filtering,
  result-card tags are clickable category filters, the version filter
  defaults to your selected Play-page version, and Install prefers a
  build for the filtered loader and refuses incompatible-game jars
  instead of installing the wrong file.

- Removed the Modrinth API key setting and the Mod Installer provider
  dropdown from Settings → Mods & Loaders: Modrinth is the only mod
  provider, and its public endpoints need no key — the launcher
  fetches anonymously from the api.modrinth.com endpoint URL (the
  persisted `modrinthApiKey`/`installer` settings are dropped).

- Settings folders fixed: the Folders tab now shows real resolved paths
  (`~/.crest/versions/<selected>/screenshots` etc.) instead of the
  `{gameDir}/versions/{version}/…` Figma templates, and Browse / Open
  logs folder open the folder via a new backend `open_folder` command
  that resolves templates, creates missing dirs, and tries
  `xdg-open` → `gio open` → `kde-open` → … → common file managers on
  Linux (failures now surface as a toast instead of doing nothing).
  The settings modal also shrinks with the window (sidebar, type, and
  controls step down at narrow/short sizes).

- File downloads retry transient mid-stream failures (CDN connection
  resets showed up as "error decoding response body" on asset downloads),
  use a longer per-download timeout, and assets download 8-at-a-time
  instead of 16.
- HTTP JSON fetching hardened: `get_json` now decompresses gzip bodies
  (CDNs such as Fabric's meta serve them, and our reqwest build has no
  gzip feature — surfacing as "error decoding response body"),
  retries transient transport/decode failures, and includes the URL in
  errors.
- Build warnings fixed: Svelte a11y/HTML warnings cleared (real buttons
  for menus/backdrops, `aria-pressed` on toggle buttons, keyboard support
  on filter rows, unused CSS removed) and the redundant dynamic import in
  stores.js dropped, so `npm run build` is warning-free.
- Hidden Debug settings: Ctrl/Cmd+click the version number in Settings
  7 times to reveal a Debug tab (hammer icon) with a "Require Microsoft
  account for offline" toggle, backed by the new persisted
  `requireMsForOffline` setting (defaults to the compiled
  `REQUIRE_MS_FOR_OFFLINE` policy, so CI can still flip the default).
  The toggle now awaits the backend save and verifies the stored value
  (previously fire-and-forget with errors swallowed); blocked
  offline/launch attempts log the effective gate value.
- Minecraft launching (vanilla + modloaders):
  - Fabric/Forge/NeoForge installs are wired into launch. Vanilla
    profiles can run plain, Fabric, Forge, or NeoForge; Crest profiles
    are Fabric-only (Forge/NeoForge selections there are rejected).
    Fabric resolves via the Fabric meta API; Forge/NeoForge run their
    official installers headlessly and launch the generated version
    (libraries merged with the vanilla ones, loader main class/args).
    Loader libraries win by group:artifact:classifier during the merge
    (so Fabric's ASM replaces vanilla's instead of duplicating classes),
    Forge/NeoForge staging dirs get a seeded `launcher_profiles.json`
    their installers require, and installer-produced libraries are
    copied into the shared library cache (NeoForge loads its
    srg/extra/patched-client jars from there at runtime), and the
    vanilla client jar is added to NeoForge's `ignoreList` so it does
    not become a duplicate module next to the patched client.
  - Native libraries are now downloaded per-library (OS/arch classifier
    jars) and extracted into the instance `natives/` folder during install
    and repaired on launch for older installs. Previously natives were
    never extracted, so the game could not start. Both Mojang formats are
    handled (pre-1.21.5 `downloads.classifiers` and 1.21.5+ natives
    artifacts), the interpolated `${classpath}` JVM arg is skipped so
    Java no longer mistakes the classpath for the main class, and jars
    are joined with the real classpath separator (`:`/`;`) instead of
    the path separator.
  - Mojang library/game/JVM-arg rules are evaluated properly instead of
    skipping anything with an OS rule; version-provided JVM args (e.g.
    `--enable-native-access`) are included.
  - Java selection resolves explicit labels like "Java 21" to a real
    binary, and launching checks the version's required Java major.
    When no suitable Java is found (or it's too old), the launcher
    auto-downloads the required Temurin JRE from Adoptium into
    `~/.crest/runtimes/java-<major>` and uses it.
  - Launch failures reset the UI state to error instead of sticking on
    LAUNCHING. Console prefixes are now `[Crest Launcher]` (was
    `[Crest Launcher JAR]`).
  - `.github/workflows/launch-mc.yml` smoke-tests a real headless launch
    on a GitHub runner (Xvfb + software GL, Java 21): it flips
    `REQUIRE_MS_FOR_OFFLINE` to false for CI only, seeds an offline
    "TestingMinecraft" account, runs the launcher with
    `--launch-smoke-test`, and fails unless the game stays alive. The
    running-check is async (the old `blocking_lock()` panicked inside the
    runtime and hung the smoke task), the exit watcher no longer holds
    the child lock while sleeping, smoke exits via `_exit()` (plain
    `process::exit` segfaulted in WebKitGTK atexit cleanup after PASS),
    and the workflow has a hard step timeout with logs uploaded on
    every run.
- Performance pass for opening UI (pages, picker, settings, drawer):
  the stutter/black flashes came from full-screen `backdrop-filter` blur,
  animating `filter: blur()` on carousel cards, the layout-animating hero
  `flex-basis` transition, and stacked transform/fade entrance animations
  on pages/panels/images. Entrances are now short opacity fades, overlays
  use solid scrims, carousel card `filter` is no longer transitioned, and
  the hero size change is instant instead of layout-animated.
- Settings close button: hover rotation removed; hover is now a soft red
  (`--danger-soft` background) instead of grey.
- Window sizing: minimum stays 1180×700, maximum is now 1920×1200. The
  webview zoom scales with the window relative to the 1280×800 design
  baseline, clamped to 0.9×–1.0× in 0.05 steps. It only ever shrinks on
  small windows; fullscreen stays at design size instead of blowing up.
- External links: every http(s) anchor — GitHub buttons, footer links,
  linkified bare URLs in news/changelog text, and the Microsoft sign-in
  URI — opens in the user's default browser via the opener plugin and
  never navigates the webview. Link text renders in `rgb(71, 140, 229)`.
- Changelog fetching: the backend now actually consumes the GitHub
  releases feed it was already requesting. Non-draft releases (newest
  first) are mapped to changelog entries (tag/name title, formatted
  publish date, escaped markdown lines with links), cached, and pushed
  to the UI over `news://updated`. The Latest News and Changelog panel
  Newer/Older pagers page through their entry lists and disable at each
  end. Offline/failure falls back to the built-in changelog entry.
- Browser chrome is suppressed in the webview:
  - The native right-click menu (Reload, Inspect, etc.) is disabled globally.
  - Built-in devtools shortcuts are blocked in the frontend and denied in
    capabilities (`core:webview:deny-internal-toggle-devtools`).
  - DevTools only toggles with **F12** when the launcher is started with
    `--dev` (or via `tauri dev`); the backend command refuses otherwise.
    The old debug auto-open / `CREST_DEVTOOLS` behavior is gone.
- Animation pass:
  - Version picker screens ease between majors/subs/detail; centre cards
    scale in while side cards shrink, blur and dim, and incoming cards fade.
  - Page and side-panel changes fade/slide in, with an animated active-nav
    indicator, menus, settings modal, account drawer, and toast transitions.
  - Buttons/cards get restrained hover and press feedback; selected addon
    and filter checkmarks pop.
  - Version, news, changelog, skins, servers, mods, and settings loading
    states use shimmer skeletons instead of plain loading text.
  - All motion honors `prefers-reduced-motion`.
- Version picker shows **releases only** (no snapshots / pre-releases):
  - `list_versions` no longer takes `includeSnapshots` and filters the
    manifest to `type == release` server-side; the `snapshots` setting, the
    "Show snapshot builds" settings row and the `Major.isSnapshot` flag are
    gone.
  - The detail view uses the manifest's release date inside the description
    instead of a separate "RELEASED …" box.
- Version picker detail view:
  - Artwork is capped at its source **700×394** size, so fullscreening the
    launcher no longer stretches the selected-version image across the hero.
  - Every game drop (26.x and 1.21.x) has its own description and update
    name; older versions use their family's update text. The release date is
    the opening sentence of each description.
- Version picker is now a carousel on **both** screens, like the reference:
  the family screen keeps the current family in the centre with the
  neighbouring families dimmed at the sides, and the sub-version screen does
  the same for sub-versions. Arrows, side-card clicks and **Left/Right**
  move the focus; opening the picker centres it on the current selection.
  The picker container takes focus when it opens, so the keyboard works
  without clicking first.
- Version grouping fixed — modern year releases now live under one **26**
  family instead of each 26.x becoming a main card of its own:
  - Backend `family_of` treats the first number of a modern id as the family,
    so 26.1 / 26.1.1 / 26.1.2 / 26.2 / 26.3 / 26.4 are sub-versions of the
    single 26 card. `versionArt.js` mirrors the same rule.
  - Version art fixed — versions were showing wrong artwork:
    - `s262.jpg` / `s263.jpg` / `s264.jpg` were shipped but missing from the
      `KNOWN` list in `src/lib/versionArt.js`, so 26.2 / 26.3 / 26.4 fell back
      to the shared 1.20.3 art instead of their own images. `s261.jpg` was
      also missing from `KNOWN`; it is listed now.
    - The 26 family card uses `a26.jpg` (subs 26.1…26.4 use
      `s261.jpg`…`s264.jpg`; patch releases without art fall back to `a26`).
  - Old versions no longer borrow modern art: the shared rotation
    (`s1203`/`s1205`/`s12111`) is gone. Anything without its own art now
    shows the neutral `placeholder.svg` (previously 1.0 showed 1.20.5 art,
    etc.).
  - Version cards are locked to **16:9** at every window size (they used to
    stretch into squares when the launcher was fullscreened). The carousel
    screens use the normal 38% hero; only the detail screen expands to 56%
    because it carries the description/addons below the art.
  - Unselected side cards use the reference `blur(3px)` treatment again.
    This is safe now that the art is 700×394: the old black-tile problem came
    from blurring huge 1920×1080 CSS backgrounds.
  - Version cards draw art with an `<img>` instead of a CSS background.
    Oversized 1920×1080 art was downscaled to the reference **700×394**
    (9.3 MB → 1.4 MB) so WebKitGTK stops dropping tiles (black cards) while
    images load or the carousel scrolls.
- Text and image selection/dragging is disabled globally. Text fields keep
  normal selection so search still works.
- Addon (mod loader) tiles match the reference selection behaviour:
  - unselected icons are grayscale/dimmed, the selected one returns to full
    colour;
  - the selected badge is now a **check mark inside the green circle**
    instead of an empty circle;
  - Vanilla uses the stone icon as `vanilla.png` in both the loader picker
    and the addon row, and Forge uses the shipped `forge-anvil.svg`.

## Shell (all pages)
- Brand logo is now the reference 40x40 crescent path (inline SVG).
- Nav shows the per-page icon set from the mockups (Play/Versions/Skins/Servers
  on play; Play/Mods/Skins/Servers on skins/mods/servers pages).
- User chip is a real button that opens the Accounts drawer; shows the selected
  account (skin-based avatar, .long style + ellipsis for long names), Guest
  fallback with the reference guest avatar.
- GitHub buttons open https://github.com/corecommit (mockup URL).
- Console tool focuses/scrolls the console panel (was a buggy page-switcher).
- Window grid per page: console column 400px (servers gap 18px), skins side
  350px, mods side 330px; side panels are window grid areas like the mockups.
- Hero art replaced with the exact reference image (was a different picture).
- Progress bar removed; progress now logs "[PROGRESS] n" console lines like the
  mockup console.

## Play page (main.html + version.html)
- Launch button: status text matches the mockups (READY TO LAUNCH /
  LAUNCHING... / GAME RUNNING / ERROR — SEE CONSOLE); id="launch-status".
- Version picker 1:1: loader button with moon/stone icons, per-loader search
  placeholder ("Search your Crest versions..."), Close/Back buttons, majors
  card carousel with reference art, sub carousel (side/mid, arrows, ghost
  cells, keyboard Left/Right), detail view with per-version descriptions and
  release dates.
- Addons per loader exactly as version.html: Crest -> base(stone)+fabric
  (default fabric); Vanilla -> vanilla(grass)+fabric_off+forge(anvil)+
  neoforge (default vanilla).
- SELECT VERSION -> "SELECTED" + green .done, closes after 450ms, persists
  selection in settings.
- Keyboard: Escape goes back, ArrowDown on the launch button opens the picker;
  outside click closes the loader menu.
- Changelog/news text verbatim from the mockups (incl. <b> badge note);
  note renders before the changes list like settings/main mockups.
- Console log prefixes are "[Crest Launcher]" / "[GAME]" like the mockup.

## Skins page
- Pager uses the reference 16-viewBox chevrons; heading is 28px centered
  ("Skins"), Select -> Selected flow unchanged (applies skin for real).

## Servers page
- Mode menu Cracked/No Cracked/All, reference pager chevrons, two-line card
  meta (name + description) like server.html; join stores players/latency
  info in recents.

## Mods page
- Sort by / View dropdowns now actually work (Relevance/Downloads/Follows/
  Recently updated/Newest; 10/20/40) — styled like the server.html menu.
- Facet groups mirror modpage.html (6 game versions, 3 loaders, 6 categories,
  Client/Server); Categories also get include/exclude marks; install action
  placed so the card geometry stays 1:1.

## Settings modal
- Search dims tabs without hits, filters rows, auto-switches to the first tab
  with hits, shows "No settings match your search." — exactly like
  settings.html. All five panels stay in the DOM (active gets .on).
- Escape closes dropdowns then the modal; Clear Cache swaps its label to
  "Cache cleared" for 1.4s; Reset to defaults calls a new backend
  reset_settings command (the old path silently did nothing).
- Slider outputs use the mockup position formula; track fill via --p.
- Java options are the mockup labels ("Auto Detect (JAVA 21)", ...).
- Folder Browse buttons use the system opener plugin (openPath).

## Accounts drawer
- Reference sizes/typography; dates formatted d/m/yyyy h:mm<AM|PM> with small
  meridiem; Microsoft accounts labelled "Authenticated" like account.html.
- Deleting the selected account falls back to Guest on the chip; newest
  accounts first (insert at 0) like the mockup list order; an account is
  always selected on load.
- Drawer focus management (focus drawer on open, chip on close, Escape).
- Guest + selected-account avatars extracted from the mockups.

## Backend
- settings: new reset_settings command (registered in lib.rs).
- mods: search limit parameter; get_facets returns the mockup lists.
- servers: add_recent_server stores players + tags.
- accounts: "Authenticated" kind, newest-first ordering.
- events: progress() also logs a "[PROGRESS] n" console line.
- launch/versions: console prefixes "[Crest Launcher]"; game output
  prefixed "[GAME]".

# Round 2 — the 8 user-reported issues

1. **Accounts drawer Close button** — the drawer used Svelte 4's
   `createEventDispatcher`; in the Svelte 5 runes component the event never
   fired, so Close (and Escape/backdrop) did nothing. Replaced with an
   `onclose` callback prop; focus/Escape handling moved to a proper onMount
   (was re-running on every state change).
2. **Nav inconsistency** — the second nav slot was "Versions" on the play
   page (opening the picker) and "Mods" elsewhere: same icon, two behaviors.
   Nav is now one fixed set everywhere: Play / Mods / Skins / Servers. The
   version picker stays reachable from the launch button's caret (as in
   version.html).
3. **First launch opened Mods** — the app restored `lastPage`, which was only
   persisted by non-play pages, so "mods" stuck forever. Startup now always
   opens Play; `lastPage` persistence removed.
4. **Missing release-time notification** — the backend already sent
   `releaseTime` per version but nothing used it. Now: the detail view shows
   "RELEASED <date>" / "SNAPSHOT <date>", and when the manifest contains a
   release newer than the last one seen, the News panel shows a banner + a
   one-time toast ("New version out: Minecraft x.y.z"), persisted per version.
5. **Loader dropdown empty** — when `list_versions` failed (or was still
   loading) the picker fell straight into "No versions match" with an empty
   menu. Now the picker has distinct Loading / Error+Retry / "No versions for
   <loader>" states, and the backend serves a stale manifest cache instead of
   erroring when offline.
6. **Console toggle** — the Console tool button (next to the account chip,
   before GitHub, as in the UI preview) now shows/hides the console column on
   every page. Layouts: play/servers 400px console; skins/mods keep their side
   panel and, with the console open, sit side-by-side (side+console columns).
   Persisted as `keepConsoleOpen` (new installs default to open).
7. **"No versions match"** — same root cause as 5 (see above): the empty-note
   now only appears for a genuine no-match search.
8. **Version art is now data-driven** — new convention registry
   (`src/lib/versionArt.js`): family art `a<family>.jpg` (a121.jpg = 1.21),
   sub art `s<version>.jpg` (s1215.jpg = 1.21.5), with automatic fallbacks
   (sub -> family art; family -> shared rotation). Adding art = dropping a
   file in `static/assets/art/versions/`, no code change. Documented in
   `docs/version-art.md`.

# Round 3 — follow-ups

1. **`missing field release_time` / empty version dropdown** — the manifest
   structs in `src-tauri/src/state.rs` were deserialized with snake_case
   fields while the real Mojang manifest (and our own cache) uses camelCase
   (`releaseTime`). `ManifestVersion` now has `rename_all = "camelCase"` and
   `#[serde(default)]` on every field, and `Manifest` a whole-struct default,
   so partial or old caches parse too. Verified against the live manifest
   (932 versions, 104 releases).
2. **DevTools** — enabled the `devtools` cargo feature (tauri + tauri-build)
   and added a hook in `lib.rs`: devtools open automatically in debug builds
   (`npm run tauri dev`), and in release builds set `CREST_DEVTOOLS=1` in the
   environment before launching. Then use the webview inspector like a
   browser (Console / Network / Elements).
3. **Console column is Play-only** — the console aside renders only on the
   Play page now. On skins/mods/servers the page layout fills the window
   (their side panels stay as-is). The Console toolbar button still toggles
   the (Play-page) console and its state persists.
4. **Keyboard/tab navigation removed app-wide** — dropped all `tabindex`
   attributes, `role=tablist/menu/listbox/dialog` semantics, Enter/Space/
   Arrow key handlers and programmatic focus handoffs. A global keydown
   listener swallows Tab/Shift+Tab so nothing can be tabbed to. Escape still
   closes the picker, the account drawer and the settings modal (it is a
   close action, not navigation). `lastPage` persistence also removed
   (startup is always Play).
