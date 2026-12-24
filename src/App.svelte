<script>
  import { skinHead } from "./lib/posedSkin.js";
  import { scrollbar } from "./lib/scrollbar.js";
  import { onMount } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { openUrl } from "@tauri-apps/plugin-opener";

  import Icon from "./lib/components/Icon.svelte";
  import PlayPage from "./lib/pages/PlayPage.svelte";
  import SkinsPage from "./lib/pages/SkinsPage.svelte";
  import ServersPage from "./lib/pages/ServersPage.svelte";
  import ModsPage from "./lib/pages/ModsPage.svelte";
  import AccountDrawer from "./lib/components/AccountDrawer.svelte";
  import SettingsModal from "./lib/components/SettingsModal.svelte";

  import * as api from "./lib/api.js";
  import {
    page,
    consoleLines,
    launchState,
    launchStatus,
    updateState,
    toast,
    pushLine,
    clearConsole,
    refreshSettings,
    patchSettings,
    accounts,
    activeAccountId,
    refreshAccounts,
    news,
    recent,
    selectedVersion,
    selectedLoader,
    selectedAddon,
    consoleOpen,
    toggleConsole,
    restoreConsoleOpen,
    progress,
  } from "./lib/stores.js";

  const appWindow = getCurrentWindow();

  // ---------------- navigation ----------------
  // One fixed nav everywhere: Play / Mods / Skins / Servers.
  // (The old build showed "Versions" in the second slot on some pages and
  // "Mods" on others — same icon, two different destinations. The Versions
  // picker is reachable from the Play page's launch button, like version.html.)
  const NAV = [
    { id: "play", label: "Play", icon: "Play", target: "play" },
    { id: "mods", label: "Mods", icon: "Versions", target: "mods" },
    { id: "skins", label: "Skins", icon: "Skins", target: "skins" },
    { id: "servers", label: "Servers", icon: "Servers", target: "servers" },
  ];

  function navClick(item) {
    page.set(item.target);
  }

  // ---------------- console column ----------------
  // The Console tool button (next to the account chip, before GitHub) shows
  // or hides the console. The console column itself only exists on the Play
  // page (per the user's request); on skins/mods/servers the page's own side
  // panel or main content fills the window instead.
  // Follow new output until the user scrolls up; resume once they are
  // back at the bottom. Tracked from scroll events, so a large batch of
  // lines can't be mistaken for the user having scrolled away.
  function followTail(node) {
    let stick = true;
    let lastTop = 0;
    const onScroll = () => {
      const dist = node.scrollHeight - node.scrollTop - node.clientHeight;
      if (dist <= 2) stick = true;
      else if (node.scrollTop < lastTop) stick = false;
      lastTop = node.scrollTop;
    };
    const follow = () => {
      if (stick) node.scrollTop = node.scrollHeight;
    };
    node.addEventListener("scroll", onScroll, { passive: true });
    const lines = new MutationObserver(follow);
    lines.observe(node, { childList: true, subtree: true, characterData: true });
    const size = new ResizeObserver(follow);
    size.observe(node);
    follow();
    return {
      destroy() {
        node.removeEventListener("scroll", onScroll);
        lines.disconnect();
        size.disconnect();
      },
    };
  }

  // ---------------- window controls ----------------
  const minimize = () => appWindow.minimize();
  const toggleMax = () => appWindow.toggleMaximize();
  const close = () => appWindow.close();

  // ---------------- account chip ----------------
  let drawerOpen = $state(false);
  let settingsOpen = $state(false);
  const activeAccount = $derived(
    $accounts.length
      ? $accounts.find((a) => a.id === $activeAccountId) || null
      : null
  );

  // Chip shows the selected account like account.html paintUser():
  // name (with .long style for long names) and its skin avatar; Guest
  // defaults otherwise.
  const chipName = $derived(activeAccount ? activeAccount.name : "Guest");
  const chipLong = $derived(!!activeAccount && activeAccount.name.length > 6);
  // Face render of the applied skin (source UUID if a skin was applied
  // in-app, else the Microsoft account's own UUID); falls back to the
  // stored texture, then the guest avatar.
  // Skins applied in-app are stored as raw textures; crop the head.
  let headFor = $state({ texture: null, url: null });
  $effect(() => {
    const texture = activeAccount?.skinUrl;
    if (!texture?.startsWith("data:")) return;
    let cancelled = false;
    skinHead(texture)
      .then((url) => {
        if (!cancelled) headFor = { texture, url };
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  });
  const chipAvatar = $derived.by(() => {
    const a = activeAccount;
    if (!a) return "/assets/avatars/default.jpg";
    if (a.skinUrl?.startsWith("data:")) {
      return headFor.texture === a.skinUrl ? headFor.url : "/assets/avatars/default.jpg";
    }
    const faceId = (a.skinSourceUuid || (a.kind !== "Offline" && a.skinUrl ? a.uuid : null))?.replaceAll("-", "");
    if (faceId) return `https://visage.surgeplay.com/face/116/${faceId}`;
    return a.skinUrl || "/assets/avatars/default.jpg";
  });

  async function openGithub() {
    // The mockups point at the corecommit fork.
    const url = "https://github.com/corecommit";
    try {
      await openUrl(url);
    } catch {
      window.open(url, "_blank");
    }
  }

  onMount(async () => {
    // Native-feel guards: no browser context menu (Reload/Inspect/...),
    // no Tab traversal, and no built-in devtools shortcuts. F12 asks the
    // backend to toggle devtools; Rust only honors it for `--dev` launches
    // (or `tauri dev`), so the inspector stays unavailable in normal runs.
    const noContextMenu = (e) => e.preventDefault();
    const onKeyDown = (e) => {
      if (e.key === "Tab") {
        e.preventDefault();
        return;
      }
      const code = e.code || "";
      const key = (e.key || "").toLowerCase();
      const devtoolKey =
        code === "KeyI" || code === "KeyJ" || code === "KeyC" ||
        key === "i" || key === "j" || key === "c";
      const isDevShortcut =
        (((e.ctrlKey || e.metaKey) && e.shiftKey) || (e.metaKey && e.altKey)) && devtoolKey;
      const isViewSource = (e.ctrlKey || e.metaKey) && key === "u";

      if (e.key === "F12" || code === "F12") {
        e.preventDefault();
        e.stopPropagation();
        if (!e.repeat) api.toggleDevtools().catch(() => {});
        return;
      }
      if (isDevShortcut || isViewSource) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    // Every http(s) link opens in the user's default browser, never in the
    // webview. Capture phase + stopPropagation also wins over inline
    // onclick handlers (e.g. the Settings GitHub footer link).
    const onLinkClick = (e) => {
      const a =
        e.target instanceof Element
          ? e.target.closest('a[href^="http://"], a[href^="https://"]')
          : null;
      if (!a) return;
      e.preventDefault();
      e.stopPropagation();
      const url = a.getAttribute("href");
      if (url) openUrl(url).catch(() => window.open(url, "_blank"));
    };
    window.addEventListener("contextmenu", noContextMenu, true);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("click", onLinkClick, true);
    const openAccounts = () => (drawerOpen = true);
    window.addEventListener("crest:open-accounts", openAccounts);

    const unsubs = [
      await listen("console://line", (e) => {
        pushLine(e.payload.kind, e.payload.message, e.payload.ts);
      }),
      await listen("console://progress", (e) => {
        /* progress renders as console lines; also kept in the store
           for components that want the numeric value/note */
        progress.set(e.payload);
      }),
      await listen("console://state", (e) => {
        launchState.set(e.payload);
        // Stage text only applies while launching; clear it on any
        // terminal/transitional state so a stale line can't linger.
        if (e.payload !== "working" && e.payload !== "loading") launchStatus.set("");
      }),
      await listen("console://status", (e) => launchStatus.set(e.payload || "")),
      await listen("update://progress", (e) =>
        updateState.set({
          active: true,
          phase: e.payload?.phase || "",
          value: e.payload?.value || 0,
        }),
      ),
      await listen("console://toast", (e) => {
        toast(e.payload.message, e.payload.kind);
      }),
      await listen("recent://updated", (e) => recent.set(e.payload || [])),
      // Background GitHub release fetch finished (see news.rs refresh).
      await listen("news://updated", (e) => {
        if (e.payload) news.set(e.payload);
      }),
    ];

    try {
      const st = await refreshSettings();
      if (st.selectedVersion) selectedVersion.set(st.selectedVersion);
      if (st.selectedLoader) selectedLoader.set(st.selectedLoader);
      if (st.selectedAddon) selectedAddon.set(st.selectedAddon);
      // Restore the console column state (default: open).
      restoreConsoleOpen(st.keepConsoleOpen);
    } catch (e) {
      console.error("settings load failed", e);
    }

    // First launch always opens on Play. (The old build persisted lastPage
    // and started on whatever page you last visited — e.g. Mods.)
    page.set("play");

    api.getStartupWarnings().then((warnings) => {
      for (const w of warnings || []) {
        pushLine("warn", `[Crest Launcher] ${w}`);
      }
    }).catch(() => {});
    refreshAccounts().catch(() => {});
    api.getNews().then((n) => news.set(n)).catch(() => {});
    api.recentServers().then((r) => recent.set(r)).catch(() => {});

    return () => {
      window.removeEventListener("contextmenu", noContextMenu, true);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("click", onLinkClick, true);
      window.removeEventListener("crest:open-accounts", openAccounts);
      unsubs.forEach((u) => u());
    };
  });
</script>

<div
  class="window"
  class:no-console={!($consoleOpen && $page === "play")}
  class:on-servers={$page === "servers"}
  class:on-skins={$page === "skins"}
  class:on-mods={$page === "mods"}
>
  <!-- ================= Top bar ================= -->
  <header class="topbar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <!-- 1:1 with the mockups: the 40x40 crescent path -->
      <svg class="brand-logo" viewBox="0 0 40 40" aria-hidden="true">
        <path fill="#f0ede8" d="M26.5 3.2A17.5 17.5 0 1 0 36.8 28 14 14 0 0 1 26.5 3.2Z"/>
      </svg>
      <div class="brand-name"><b>CREST</b> LAUNCHER</div>
    </div>

    <nav class="nav" aria-label="Main">
      {#each NAV as item (item.id)}
        <button
          aria-label={item.label}
          title={item.label}
          aria-current={item.target === $page ? "page" : undefined}
          onclick={() => navClick(item)}
        >
          <Icon name={item.icon} />
        </button>
      {/each}
    </nav>

    <div class="top-right">
      <button
        class="user"
        id="user-btn"
        aria-haspopup="dialog"
        aria-expanded={drawerOpen}
        aria-label="Open accounts"
        onclick={() => (drawerOpen = true)}
      >
        {#key chipAvatar}<img id="user-avatar" src={chipAvatar} alt="" onerror={(e) => { if (!e.currentTarget.dataset.fb) { e.currentTarget.dataset.fb = "1"; e.currentTarget.src = "/assets/avatars/default.jpg"; } }} />{/key}
        <div>
          <small>Signed in as</small>
          <strong id="user-name" class:long={chipLong} title={chipName}>{chipName}</strong>
        </div>
      </button>
      <div class="tools">
        <button
          class="tool"
          aria-label="Console"
          title="Console"
          aria-pressed={$consoleOpen}
          onclick={() => toggleConsole()}
        >
          <Icon name="Console" />
        </button>
        <button class="tool" aria-label="GitHub" title="GitHub" onclick={openGithub}>
          <Icon name="GitHub" />
        </button>
        <button
          class="tool"
          aria-label="Settings"
          title="Settings"
          aria-expanded={settingsOpen}
          onclick={() => (settingsOpen = true)}
        >
          <Icon name="Settings" />
        </button>
        <button class="tool window-btn" aria-label="Minimize" title="Minimize" onclick={minimize}>
          <Icon name="Minimize" />
        </button>
        <button class="tool window-btn" aria-label="Maximize" title="Maximize" onclick={toggleMax}>
          <Icon name="Maximize" />
        </button>
        <button class="tool close" aria-label="Close" title="Close" onclick={close}>
          <Icon name="Close" />
        </button>
      </div>
    </div>
  </header>

  <!-- ================= Main content ================= -->
  <!--
    On skins/mods the reference places the side panel as a window grid area
    (.side); render the page fragment with display:contents so the aside
    becomes a direct grid child of .window.
  -->
  <main class="content" class:transparent={$page === "skins" || $page === "mods"}>
    {#if $page === "play"}
      <PlayPage />
    {:else if $page === "skins"}
      <SkinsPage />
    {:else if $page === "servers"}
      <ServersPage />
    {:else if $page === "mods"}
      <ModsPage />
    {/if}
  </main>

  <!-- ================= Console column =================
       Toggled by the Console tool button. Only rendered on the Play page —
       on skins/mods/servers the page's own layout fills the window. -->
  {#if $consoleOpen && $page === "play"}
    <aside class="console">
      <div class="console-head">
        <h2>Console</h2>
        <button
          type="button"
          class="console-clear"
          onclick={() => clearConsole()}
          disabled={!$consoleLines.length}
          title="Clear the on-screen log (the log file on disk is untouched)"
        >Clear</button>
      </div>
      <pre aria-label="Launcher console" use:scrollbar use:followTail>{#each $consoleLines as ln (ln.id)}<span class="ln {ln.kind}">{#if ln.ts}<span class="ts">{ln.ts}</span>{/if}{#if ln.count > 1}<span class="ln-count" title="Repeated {ln.count} times">×{ln.count}</span>{/if}{ln.message}</span>{"\n"}{/each}</pre>
    </aside>
  {/if}
</div>

<SettingsModal bind:open={settingsOpen} />
{#if drawerOpen}
  <div class="drawer-layer">
    <AccountDrawer onclose={() => (drawerOpen = false)} />
  </div>
{/if}

<!-- ================= Self-update dialog ================= -->
{#if $updateState.active}
  <div class="update-layer" role="dialog" aria-modal="true" aria-label="Updating Crest Launcher">
    <div class="update-card">
      <h3>Updating Crest Launcher</h3>
      <p class="update-phase">{$updateState.phase || "Downloading update…"}</p>
      <div class="update-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={$updateState.value}>
        <span style={`width:${Math.max(2, Math.min(100, $updateState.value))}%`}></span>
      </div>
      <p class="update-hint">The launcher restarts automatically when it's done.</p>
    </div>
  </div>
{/if}

<style>
  .drawer-layer { position: fixed; inset: 0; z-index: 60; }
  .update-layer {
    position: fixed; inset: 0; z-index: 70;
    display: grid; place-items: center;
    background: rgba(0, 0, 0, .55);
  }
  .update-card {
    width: min(420px, 86vw);
    padding: 22px 24px 18px;
    border-radius: 14px;
    background: var(--panel);
    border: 1px solid #2a2a2a;
    box-shadow: 0 24px 60px rgba(0, 0, 0, .5);
  }
  .update-card h3 {
    margin: 0 0 6px;
    font: 600 18px var(--font-display);
    color: var(--text);
  }
  .update-phase {
    margin: 0 0 12px;
    font: 500 13px var(--font-ui);
    color: var(--text-dim);
  }
  .update-bar { height: 8px; border-radius: 5px; overflow: hidden; background: #1a1a1a; }
  .update-bar span {
    display: block; height: 100%;
    background: var(--accent);
    transition: width .25s ease-out;
  }
  .update-hint {
    margin: 12px 0 0;
    font: 500 11px var(--font-ui);
    color: var(--text-dim);
  }
</style>
