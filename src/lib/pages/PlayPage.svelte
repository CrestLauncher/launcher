<script>
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import ModIssuesDialog from "../components/ModIssuesDialog.svelte";
  import VersionPicker from "../components/play/VersionPicker.svelte";
  import NewsPanel from "../components/play/NewsPanel.svelte";
  import ChangelogPanel from "../components/play/ChangelogPanel.svelte";
  import RecentServersPanel from "../components/play/RecentServersPanel.svelte";
  import * as api from "../api.js";
  import {
    news,
    selectedVersion,
    selectedLoader,
    selectedAddon,
    profileSummary,
    launchState,
    launchStatus,
    updateState,
    consoleOpen,
    patchSettings,
    settings,
    page,
    toast,
  } from "../stores.js";

  const reduceMotion =
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // ---------- data ----------
  let loaders = $state([]); // [{id,name,majors:[{id,subs:[{v,kind,releaseTime}]}]}]
  let loading = $state(true);
  let loadError = $state("");

  async function fetchVersions() {
    loading = true;
    loadError = "";
    try {
      loaders = await api.listVersions();
      notifyIfNewRelease();
    } catch (e) {
      loadError = e?.message || String(e);
      loaders = [];
    } finally {
      loading = false;
    }
  }

  // One-time "new version out" toast + console line (checkGameUpdates).
  const LAST_SEEN_KEY = "lastSeenRelease";
  let notifiedKey = "";
  const newestRelease = $derived.by(() => {
    let best = null;
    let bestT = 0;
    for (const l of loaders) {
      for (const m of l.majors) {
        for (const s of m.subs) {
          if (s.kind !== "release") continue;
          const t = Date.parse(s.releaseTime || "");
          if (!isNaN(t) && t > bestT) { bestT = t; best = s; }
        }
      }
    }
    return best;
  });
  const newVersionNotice = $derived.by(() => {
    if (!newestRelease?.releaseTime) return null;
    return `Minecraft ${newestRelease.v} released on ${new Date(newestRelease.releaseTime).toLocaleDateString()} — pick it in the version selector.`;
  });

  async function markReleaseSeen() {
    if (!newestRelease) return;
    try {
      await patchSettings({ [LAST_SEEN_KEY]: newestRelease.v });
    } catch { /* offline */ }
  }

  async function notifyIfNewRelease() {
    const s = newestRelease;
    if (!s?.releaseTime) return;
    const seen = ($settings?.[LAST_SEEN_KEY] || "").toString();
    const key = `${s.v}`;
    if (seen === key || notifiedKey === key) return;
    notifiedKey = key;
    toast(`New version out: Minecraft ${s.v}`, "ok");
    markReleaseSeen();
  }

  let open = $state(false);
  let view = $state("majors");
  function openPicker() {
    open = true;
  }

  onMount(() => {
    fetchVersions();
    maybeCheckForUpdate(true);
    const updateTimer = setInterval(() => maybeCheckForUpdate(), 30 * 1000);
    const onFocus = () => maybeCheckForUpdate();
    window.addEventListener("focus", onFocus);
    window.addEventListener("crest:open-picker", openPicker);
    return () => {
      window.removeEventListener("crest:open-picker", openPicker);
      window.removeEventListener("focus", onFocus);
      clearInterval(updateTimer);
    };
  });

  // ---------- launch ----------
  const statusText = $derived(
    $launchState === "working"
      ? "LAUNCHING..."
      : $launchState === "loading"
        ? "LOADING MINECRAFT"
        : $launchState === "running"
          ? "GAME RUNNING"
          : $launchState === "error"
            ? "ERROR — SEE CONSOLE"
            : "READY TO LAUNCH"
  );

  let launching = $state(false);

  // ---------- launcher self-update (forced, but never mid-game) ----------
  let updateInfo = $state(null);
  let applyingUpdate = $state(false);
  let lastDeferAt = 0;
  const launchBusy = () => $launchState === "running" || $launchState === "working" || $launchState === "loading";
  async function maybeCheckForUpdate(initial = false) {
    if (initial) await new Promise((r) => setTimeout(r, 600));
    if ($settings?.autoUpdateLauncher === false) return;
    if (applyingUpdate) return;
    try {
      const info = await api.checkForUpdate();
      if (!info?.available) return;
      if (launchBusy()) {
        if (!updateInfo) {
          updateInfo = info;
          toast(
            `Crest Launcher ${info.latest.replace(/^v/, "")} will update automatically after you close the game.`,
            "info",
          );
        }
        return;
      }
      applyUpdateNow(info);
    } catch {
      /* offline or GitHub unreachable: stay silent */
    }
  }
  async function applyUpdateNow(info) {
    if (!info || applyingUpdate) return;
    applyingUpdate = true;
    toast(`Downloading Crest Launcher ${info.latest}…`, "info");
    try {
      const msg = await api.applyUpdate();
      toast(msg, "ok");
    } catch (e) {
      const m = e?.message || String(e);
      if (m === "GAME_RUNNING_DEFERRED") {
        lastDeferAt = Date.now();
        updateInfo = info;
      } else {
        toast(m, "error");
      }
    } finally {
      applyingUpdate = false;
      updateState.set({ active: false, phase: "", value: 0 });
    }
  }
  $effect(() => {
    if (launchBusy() || !updateInfo || applyingUpdate) return;
    if (Date.now() - lastDeferAt < 30000) return;
    const info = updateInfo;
    updateInfo = null;
    applyUpdateNow(info);
  });

  // ---------- "What's new" (first launch after an update) ----------
  let whatsNew = $state(null);
  let whatsNewChecked = false;
  const stripTags = (h) =>
    h
      .replace(/<[^>]*>/g, "")
      .replace(/&nbsp;/g, " ")
      .replace(/&lt;/g, "<")
      .replace(/&gt;/g, ">")
      .replace(/&quot;/g, '"')
      .replace(/&#39;/g, "'")
      .replace(/&amp;/g, "&");
  const INTERNAL_BULLET = /Rust warnings|CI builds|fetch_update|planner field|terminal helper|npm\/Tauri/i;
  const PLAIN_WORDS = [
    [/ETag conditional requests/gi, "background checks"],
    [/SHA-256 verified/gi, "checked for safety before installing"],
    [/the offline UUID is recomputed from the new exact spelling/gi, "the new spelling takes effect right away"],
    [/canonical profile name/gi, "name on your Minecraft profile"],
    [/canonical/gi, "exact"],
  ];
  const plainLine = (l) =>
    PLAIN_WORDS.reduce((s, [re, to]) => s.replace(re, to), l);
  $effect(() => {
    if (whatsNewChecked) return;
    const changelogs = $news?.changelogs;
    if (!changelogs?.length) return;
    if (changelogs.length === 1 && (changelogs[0].title || "").startsWith("Fork v1.0.0")) return;
    whatsNewChecked = true;
    showWhatsNew(changelogs);
  });
  async function showWhatsNew(changelogs) {
    try {
      const info = await api.checkForUpdate();
      const current = info?.current || "";
      if (!current) return;
      const seen = ($settings?.lastSeenLauncherVersion || "").toString();
      if (seen === current) return;
      patchSettings({ lastSeenLauncherVersion: current }).catch(() => {});
      const entry = changelogs.find((c) => (c.title || "").trim() === `Crest Launcher ${current}`);
      if (!entry) return;
      const lines = (entry.body || [])
        .map(stripTags)
        .filter((l) => l.trim() && !l.startsWith("Launcher version bumped") && !INTERNAL_BULLET.test(l))
        .map(plainLine)
        .filter(Boolean)
        .slice(0, 10);
      if (lines.length) whatsNew = { version: current, lines };
    } catch {
      /* offline: no dialog, marker unstamped, try again next launch */
    }
  }

  // Reusable preflight dialog (updates / missing deps / conflicts).
  let modDialog = $state(null);
  let modDialogResolve = null;
  function askModDialog(cfg) {
    return new Promise((resolve) => {
      modDialog = cfg;
      modDialogResolve = resolve;
    });
  }
  function onModDialogChoice(v) {
    const r = modDialogResolve;
    modDialog = null;
    modDialogResolve = null;
    r?.(v);
  }
  async function safePreflight() {
    try {
      return await api.modPreflight($selectedVersion, $selectedLoader, $selectedAddon);
    } catch (e) {
      toast(`Mod checks unavailable, launching anyway (${e?.message || e})`, "info");
      return null;
    }
  }

  async function launch() {
    if (!$consoleOpen) consoleOpen.set(true);
    if (launching || $launchState === "working" || $launchState === "loading") return;
    launching = true;
    launchState.set("working");
    launchStatus.set("Preparing launch…");
    let started = false;
    try {
      const isVanilla = $selectedAddon === "vanilla" || $selectedAddon === "base";
      if (!isVanilla) {
        if ($settings?.performancePreset !== false) {
          launchStatus.set("Installing performance mods…");
          try {
            const presetRes = await api.ensurePerformancePreset(
              $selectedVersion,
              $selectedLoader,
              $selectedAddon,
            );
            if (presetRes?.installed?.length) {
              toast(`Performance preset installed: ${presetRes.installed.join(", ")}`, "ok");
            }
          } catch {
            /* preset is best-effort; never block a launch on it */
          }
        }
        if ($selectedLoader === "Crest" && $settings?.essentialsPreset !== false) {
          launchStatus.set("Installing essentials…");
          try {
            const essRes = await api.ensureEssentialsPreset(
              $selectedVersion,
              $selectedLoader,
              $selectedAddon,
            );
            if (essRes?.installed?.length) {
              toast(`Essentials preset installed: ${essRes.installed.join(", ")}`, "ok");
            }
          } catch {
            /* essentials are best-effort too */
          }
        }
        launchStatus.set("Checking mods…");
        let pre = await safePreflight();

        if (pre?.updates?.length) {
          const choice = await askModDialog({
            title: "Mod updates available",
            lines: pre.updates.map((u) => `${u.name}: ${u.oldVersion} → ${u.newVersion}`),
            buttons: [
              { label: "Update and launch", value: "update", primary: true },
              { label: "Launch without updating", value: "skip" },
              { label: "Cancel", value: "cancel" },
            ],
          });
          if (choice === "cancel") return;
          if (choice === "update") {
            launchStatus.set("Updating mods…");
            const res = await api.applyModUpdates($selectedVersion, $selectedLoader, $selectedAddon);
            if (res?.failed?.length) {
              toast(`Some updates failed, old versions kept: ${res.failed.join("; ")}`, "error");
            } else if (res?.updated?.length) {
              const deps = res.installedDeps?.length
                ? ` Installed new dependencies: ${res.installedDeps.join(", ")}.`
                : "";
              toast(`Mods updated.${deps}`, "ok");
            }
            if (res?.unmet?.length) {
              toast(`Could not install some new dependencies: ${res.unmet.join(", ")}`, "error");
            }
            pre = await safePreflight();
          }
        }

        if (pre?.missing?.length && $settings?.deps) {
          const choice = await askModDialog({
            title: "Missing dependencies",
            lines: pre.missing.map(
              (m) => `${m.name} (required by ${m.requiredBy.join(", ")})`,
            ),
            buttons: [
              { label: "Install and launch", value: "install", primary: true },
              { label: "Launch without", value: "skip" },
              { label: "Cancel", value: "cancel" },
            ],
          });
          if (choice === "cancel") return;
          if (choice === "install") {
            launchStatus.set("Installing dependencies…");
            const res = await api.installMissingDeps($selectedVersion, $selectedLoader, $selectedAddon);
            if (res?.installed?.length) {
              toast(`Installed: ${res.installed.join(", ")}`, "ok");
            }
            if (res?.unmet?.length) {
              toast(`Could not install: ${res.unmet.join(", ")}`, "error");
            }
            pre = await safePreflight();
          }
        }

        const issues = pre?.issues ?? [];
        if (issues.length) {
          const hard = issues.some((i) => i.severity === "hard");
          const blocked = hard && pre.blockConflict;
          const choice = await askModDialog({
            title: blocked ? "Mod conflicts block launch" : "Mod compatibility issues",
            lines: issues.map((i) => `${i.message} — ${i.fix}`),
            buttons: blocked
              ? [
                  { label: "Open Mods", value: "mods", primary: true },
                  { label: "Cancel", value: "cancel" },
                ]
              : [
                  { label: "Launch anyway", value: "launch", primary: true },
                  { label: "Open Mods", value: "mods" },
                  { label: "Cancel", value: "cancel" },
                ],
          });
          if (choice === "cancel") return;
          if (choice === "mods") {
            page.set("mods");
            return;
          }
        }
      }
      launchStatus.set("Starting Minecraft…");
      started = true;
      await api.launchGame($selectedVersion, $selectedLoader, $selectedAddon);
    } catch (e) {
      const msg = e?.message || String(e);
      if (msg.includes("cancel")) toast("Download cancelled", "info");
      else toast(msg, "error");
      if ($launchState === "working") {
        launchState.set("ready");
        launchStatus.set("");
      }
    } finally {
      launching = false;
      if (!started && $launchState === "working") {
        launchState.set("ready");
        launchStatus.set("");
      }
    }
  }

  let cancelling = $state(false);
  async function cancelDownload() {
    if (cancelling) return;
    cancelling = true;
    try {
      const ok = await api.cancelInstall();
      if (!ok) toast("Nothing to cancel right now", "info");
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      cancelling = false;
    }
  }

  let killing = $state(false);
  async function killGame() {
    if (killing) return;
    killing = true;
    try {
      const ok = await api.killGame();
      if (ok) toast("Minecraft stopped", "info");
      else toast("Minecraft is not running", "info");
      launchStatus.set("");
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      killing = false;
    }
  }

  const newsEntries = $derived($news?.news || []);
  const changelogs = $derived.by(() => {
    if (Array.isArray($news?.changelogs) && $news.changelogs.length) return $news.changelogs;
    return $news?.changelog ? [$news.changelog] : [];
  });

  const escapeHtml = (s) =>
    String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const linkifyText = (text) =>
    escapeHtml(text).replace(/(https?:\/\/[^\s<]+)/g, (url) => {
      const clean = url.replace(/[.,;:!?]+$/, "");
      const trailing = url.slice(clean.length);
      return `<a href="${clean}" target="_blank" rel="noreferrer">${clean}</a>${trailing}`;
    });
</script>

<div class="playpage">
{#if modDialog}
  <ModIssuesDialog
    title={modDialog.title}
    lines={modDialog.lines}
    buttons={modDialog.buttons}
    onchoose={onModDialogChoice}
  />
{/if}
{#if whatsNew}
  <ModIssuesDialog
    title={`What's new in Crest Launcher ${whatsNew.version}`}
    lines={whatsNew.lines}
    buttons={[{ label: "Got it", value: "cancel", primary: true }]}
    onchoose={() => (whatsNew = null)}
  />
{/if}
<section class="hero" class:picking={open} class:detail-open={open && view === "detail"} aria-label="Launch">
  <div class="launch" class:busy={launching || $launchState === "working" || $launchState === "loading"} id="launch" aria-label="Launch">
    <button type="button" class="launch-go" id="launch-go" onclick={launch} title={$profileSummary}>
      <span class="launch-main">
        <strong>LAUNCH {$selectedVersion}</strong>
        <span>
          <Icon name="Play" />
          <em style="font-style:normal" id="launch-status">{$launchState === "ready" ? $profileSummary : ($launchState === "working" || $launchState === "loading") ? ($launchStatus || statusText) : statusText}</em>
        </span>
      </span>
    </button>
    <span class="launch-sep" aria-hidden="true"></span>
    <button
      type="button"
      class="launch-caret"
      id="launch-caret"
      aria-label="Choose version"
      aria-expanded={open}
      onclick={openPicker}
    >
      <Icon name="Chooseversion" />
    </button>
  </div>
  {#if $launchState === "working"}
    <button type="button" class="cancel-download" onclick={cancelDownload} disabled={cancelling}>
      {cancelling ? "Cancelling…" : "Cancel download"}
    </button>
  {/if}
  {#if $launchState === "running" || $launchState === "loading"}
    <button type="button" class="cancel-download kill-mc" onclick={killGame} disabled={killing}>
      {killing ? "Stopping…" : "Kill Minecraft"}
    </button>
  {/if}

  <VersionPicker
    bind:open
    bind:view
    {loaders}
    {loading}
    {loadError}
    {reduceMotion}
    onretry={fetchVersions}
  />
</section>

<div class="columns">
  <NewsPanel {newsEntries} {newVersionNotice} {linkifyText} />
  <ChangelogPanel {changelogs} {linkifyText} />
  <RecentServersPanel />
</div>
</div>

<style>
  .playpage { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; gap: 22px; }
  .playpage :global(.hero) {
    position: relative; flex: 0 0 38%; min-height: 200px;
    border-radius: var(--r-panel); overflow: hidden;
    background: #02060f url("/img/hero.jpg") center 70% / cover no-repeat;
  }
  .playpage .hero {
    position: relative; flex: 0 0 38%; min-height: 200px;
    border-radius: var(--r-panel); overflow: hidden;
    background: #02060f url("/img/hero.jpg") center 70% / cover no-repeat;
  }
  .playpage .hero.detail-open { flex-basis: 56%; }
  .playpage .columns {
    flex: 1; min-height: 0;
    display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 22px;
  }

  :global(:root) { --pill: rgba(6, 6, 6, .72); --tile: #282a2e; --on: #39df52; }
  .hero.picking :global(.launch) { display: none; }
  .hero.picking .cancel-download { display: none; }
  .cancel-download {
    position: absolute; left: 50%; top: calc(50% + 42px); transform: translateX(-50%); z-index: 3;
    height: 34px; padding: 0 16px; border-radius: 8px;
    background: rgba(6, 6, 6, .78); border: 1px solid rgba(255, 255, 255, .16);
    color: var(--text); font: 600 13px var(--font-ui); cursor: pointer;
    transition: background .15s;
  }
  .cancel-download:hover { background: rgba(30, 30, 30, .9); }
  .cancel-download.kill-mc:hover { background: rgba(60, 16, 16, .92); border-color: rgba(255, 90, 90, .45); color: #ffb4b4; }
  .cancel-download:disabled { opacity: .6; cursor: default; }
</style>
