<script>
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
    progress,
    launchState,
    toasts,
    pushLine,
    refreshSettings,
    accounts,
    activeAccountId,
    refreshAccounts,
    news,
    recent,
    selectedVersion,
    selectedLoader,
    selectedAddon,
  } from "./lib/stores.js";

  const appWindow = getCurrentWindow();

  // ---------------- navigation ----------------
  // 4 nav slots like the mockups. "Versions" opens the picker on the Play page;
  // Settings is the gear in the tools row; Account is the user chip.
  const nav = [
    { id: "play", label: "Play", icon: "Play", target: "play" },
    { id: "versions", label: "Versions", icon: "Versions", target: "play", picker: true },
    { id: "skins", label: "Skins", icon: "Skins", target: "skins" },
    { id: "servers", label: "Servers", icon: "Servers", target: "servers" },
    { id: "mods", label: "Mods", icon: "Mods", target: "mods" },
  ];

  function navClick(item) {
    if (item.picker) {
      page.set("play");
      window.dispatchEvent(new CustomEvent("crest:open-picker"));
    } else {
      page.set(item.target);
    }
  }

  // The pages that show the console column.
  const consoleVisible = $derived(["play", "servers"].includes($page));

  // ---------------- window controls ----------------
  const minimize = () => appWindow.minimize();
  const toggleMax = () => appWindow.toggleMaximize();
  const close = () => appWindow.close();

  // ---------------- account chip ----------------
  let drawerOpen = $state(false);
  let settingsOpen = $state(false);

  const activeAccount = $derived(
    $accounts.length
      ? $accounts.find((a) => a.id === $activeAccountId) || $accounts[$accounts.length - 1]
      : null
  );

  async function openGithub() {
    try {
      await openUrl("https://github.com/CrestLauncher/launcher");
    } catch {
      window.open("https://github.com/CrestLauncher/launcher", "_blank");
    }
  }

  // Console auto-scroll. $state so binding updates trigger the effect.
  let consoleEl = $state(null);
  $effect(() => {
    $consoleLines;
    if (consoleEl) consoleEl.scrollTop = consoleEl.scrollHeight;
  });

  onMount(async () => {
    const unsubs = [
      await listen("console://line", (e) => {
        pushLine(e.payload.kind, e.payload.message, e.payload.ts);
      }),
      await listen("console://progress", (e) => progress.set(e.payload)),
      await listen("console://state", (e) => launchState.set(e.payload)),
      await listen("console://toast", (e) => {
        toasts.update((t) => [...t, { ...e.payload, id: Math.random() }]);
      }),
    ];

    try {
      const st = await refreshSettings();
      if (st.selectedVersion) selectedVersion.set(st.selectedVersion);
      if (st.selectedLoader) selectedLoader.set(st.selectedLoader);
      if (st.selectedAddon) selectedAddon.set(st.selectedAddon);
      if (st.lastPage && ["play", "skins", "servers", "mods"].includes(st.lastPage)) {
        page.set(st.lastPage);
      }
    } catch (e) {
      console.error("settings load failed", e);
    }

    refreshAccounts().catch(() => {});
    api.getNews().then((n) => news.set(n)).catch(() => {});
    api.recentServers().then((r) => recent.set(r)).catch(() => {});

    return () => unsubs.forEach((u) => u());
  });
</script>

<div class="window" class:no-console={!consoleVisible}>
  <!-- ================= Top bar ================= -->
  <header class="topbar">
    <div class="brand" data-tauri-drag-region>
      <img class="brand-logo" src="/img/logo.svg" alt="Crest" draggable="false" />
      <div class="brand-name"><b>CREST</b> LAUNCHER</div>
    </div>

    <nav class="nav" aria-label="Main">
      {#each nav as item (item.id)}
        <button
          aria-label={item.label}
          title={item.label}
          aria-current={item.target === $page && !item.picker ? "page" : undefined}
          onclick={() => navClick(item)}
        >
          <Icon name={item.icon} />
        </button>
      {/each}
    </nav>

    <div class="top-right">
      <div
        class="user"
        id="user-btn"
        role="button"
        tabindex="0"
        aria-haspopup="dialog"
        aria-expanded={drawerOpen}
        onclick={() => (drawerOpen = true)}
        onkeydown={(e) => e.key === "Enter" && (drawerOpen = true)}
      >
        <img src="/img/icon.png" alt="" />
        <div>
          <small>Signed in as</small>
          <strong>{activeAccount ? activeAccount.name : "Guest"}</strong>
        </div>
      </div>
      <div class="tools">
        <button
          class="tool"
          aria-label="Console"
          title="Console"
          onclick={() => page.set($page === "play" ? "servers" : "play")}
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
  <main class="content">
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

  <!-- ================= Console column ================= -->
  {#if consoleVisible}
    <aside class="console">
      <h2>Console</h2>
      <pre bind:this={consoleEl} tabindex="-1" aria-label="Launcher console">{#each $consoleLines as ln, i (i)}<span class="ln {ln.kind}">{#if ln.ts}<span class="ts">{ln.ts}</span>{/if}{ln.message}</span>{"\n"}{/each}</pre>
      <div
        class="cprog"
        role="progressbar"
        aria-valuenow={$progress.value}
        aria-valuemin="0"
        aria-valuemax="100"
      >
        <i style="width:{$progress.value}%"></i>
      </div>
    </aside>
  {/if}
</div>

<SettingsModal bind:open={settingsOpen} />
{#if drawerOpen}
  <AccountDrawer onclose={() => (drawerOpen = false)} />
{/if}

<!-- ================= Toasts ================= -->
<div class="toasts" aria-live="polite">
  {#each $toasts as t (t.id)}
    <div class="toast {t.kind}">{t.message}</div>
  {/each}
</div>
