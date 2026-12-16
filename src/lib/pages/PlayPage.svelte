<script>
  import { scrollbar } from "../scrollbar.js";
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import ModIssuesDialog from "../components/ModIssuesDialog.svelte";
  import * as api from "../api.js";
  import {
    news,
    recent,
    selectedVersion,
    selectedLoader,
    selectedAddon,
    profileSummary,
    addonDisplay,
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
  let notifiedKey = "";
  async function notifyIfNewRelease() {
    const s = newestRelease;
    if (!s?.releaseTime) return;
    const seen = ($settings?.[LAST_SEEN_KEY] || "").toString();
    const key = `${s.v}`;
    if (seen === key || notifiedKey === key) return; // already known
    notifiedKey = key;
    toast(`New version out: Minecraft ${s.v}`, "ok");
    markReleaseSeen();
  }

  onMount(() => {
    fetchVersions();
    maybeCheckForUpdate(true);
    // Poll every 30s with ETag conditionals (see updater.rs): a 304
    // costs nothing against GitHub's rate limit, so this is the
    // closest thing to a ChildAdded signal a desktop app can have —
    // the millisecond a new release lands, the next tick sees a 200
    // and the forced update fires. Also checks on focus regain.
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

  const loader = $derived(loaders.find((l) => l.name === $selectedLoader) || loaders[0]);
  const major = $derived(loader?.majors.find((m) => m.id === pickMajorId) || null);

  // ---------- picker state (mirrors version.html P) ----------
  let open = $state(false);
  let view = $state("majors"); // majors | subs | detail
  let pickMajorId = $state("");
  let majorFocus = $state(0); // focused family card in the majors carousel
  let focus = $state(1);
  let sub = $state("");
  let addon = $state("");
  let query = $state("");
  let menu = $state(false);
  let note = $state("");
  let picked = $state(false); // SELECT VERSION button shows SELECTED

  function openPicker() {
    open = true;
    view = "majors";
    menu = false;
    query = "";
    picked = false;
    note = "";
    // Centre the carousel on the family that owns the current selection.
    const idx = loader
      ? loader.majors.findIndex((m) => m.subs.some((s) => s.v === $selectedVersion))
      : -1;
    majorFocus = idx >= 0 ? idx : 0;
  }
  function closePicker() {
    open = false;
    menu = false;
  }
  function goBack() {
    if (menu) { menu = false; return; }
    if (view === "detail") { view = "subs"; picked = false; }
    else if (view === "subs") {
      view = "majors";
      majorFocus = Math.max(0, filteredMajors.findIndex((m) => m.id === pickMajorId));
    }
    else closePicker();
  }
  function openMajor(m) {
    if (!m?.subs?.length) return;
    pickMajorId = m.id;
    focus = Math.min(1, m.subs.length - 1);
    view = "subs";
  }

  // Focus the picker container when it opens (and after each screen change)
  // so Left/Right reach the carousel without clicking first. The clicked
  // card is removed from the DOM, which would otherwise drop focus to <body>.
  let pickerEl = $state(null);
  $effect(() => {
    if (open && pickerEl && view) pickerEl.focus({ preventScroll: true });
  });

  function pickSub(v) {
    sub = v;
    addon = defaultAddonOf(loader);
    view = "detail";
    picked = false;
    note = "";
  }

  async function confirmPick() {
    if (picked) return;
    picked = true; // button -> "SELECTED" + .done
    selectedVersion.set(sub);
    selectedLoader.set(loader?.name || "Crest");
    selectedAddon.set(addon);
    try {
      await patchSettings({
        selectedVersion: sub,
        selectedLoader: loader?.name || "Crest",
        selectedAddon: addon,
      });
    } catch {
      /* offline: selection still applies in-memory */
    }
    setTimeout(closePicker, 450);
  }

  // ---------- addons per loader (1:1 with version.html LOADERS) ----------
  const ADDONS = {
    Crest: [
      { id: "base", name: "Crest base", img: "/assets/addons/stone.png" },
      { id: "fabric", name: "Fabric", img: "/assets/addons/fabric.png" },
    ],
    Vanilla: [
      { id: "vanilla", name: "Vanilla", img: "/assets/addons/vanilla.png" },
      { id: "fabric", name: "Fabric", img: "/assets/addons/fabric.png" },
      { id: "forge", name: "Forge", img: "/assets/addons/forge-anvil.svg" },
      { id: "neoforge", name: "NeoForge", img: "/assets/addons/neo.png" },
    ],
  };
  const DEFAULT_ADDON = { Crest: "fabric", Vanilla: "vanilla" };
  const addonList = $derived(ADDONS[loader?.name || "Crest"] || ADDONS.Crest);
  const defaultAddonOf = (l) => DEFAULT_ADDON[l?.name || "Crest"] || "fabric";

  // Loader icons: Crest = moon (inline svg), Vanilla = stone (vanilla.png).
  const loaderIcon = (name) =>
    name === "Vanilla"
      ? `<img src="/assets/addons/vanilla.png" alt="">`
      : `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M15.5 2.3A10.2 10.2 0 1 0 21.7 16 8.3 8.3 0 0 1 15.5 2.3Z"/></svg>`;

  // ---------- version art (convention registry — see lib/versionArt.js) ----------
  // Family cards use a<family>.jpg, subs use s<version>.jpg; adding art is
  // just dropping a file into static/assets/art/versions/.
  import { familyArt, subArt, PLACEHOLDER } from "../versionArt.js";
  import { getVersionInfo } from "../versionInfo.js";

  const artFor = (familyId) => familyArt(familyId);
  const subArtFor = (versionId, familyId = null) => subArt(versionId, familyId);
  // A KNOWN stem can point at a file that was never committed (or a new sub
  // version can rely on its family art): try family art, then the neutral
  // placeholder instead of leaving a broken image.
  const onArtError = (e) => {
    const img = e.currentTarget;
    const fallback = img.dataset.fallback;
    if (fallback && !img.dataset.fallbackTried) {
      img.dataset.fallbackTried = "1";
      if (!img.src.endsWith(fallback)) { img.src = fallback; return; }
    }
    if (!img.src.endsWith("/placeholder.svg")) img.src = PLACEHOLDER;
  };
  // The sub's own art for the detail view (falls back to family art).
  const detailArtFor = () => subArt(sub, major?.id || null);

  // ---------- detail description ----------
  // Each version gets its own update text; the release date is rendered as
  // the opening sentence of the description (not a separate box).
  const subOf = (v) => major?.subs.find((s) => s.v === v) || null;
  const detailInfo = $derived(getVersionInfo(sub, subOf(sub)?.releaseTime, major?.id));

  // ---------- "new version out" notification (checkGameUpdates setting) ----------
  // When the manifest contains a release newer than the last one we knew
  // about, tell the user once via the news panel + a console line.
  const LAST_SEEN_KEY = "lastSeenRelease";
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

  // ---------- keyboard ----------
  // No tab navigation (per user request): Escape goes back and, in either
  // carousel, Left/Right move the focus — same as version.html.
  function onPickerKeydown(e) {
    if (!open) return;
    if (e.key === "Escape") { e.preventDefault(); goBack(); return; }
    // Don't steal Left/Right from the version search field.
    if (e.target?.closest?.("input, textarea")) return;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const delta = e.key === "ArrowRight" ? 1 : -1;
      if (view === "majors") {
        const next = majorFocusSafe + delta;
        if (next >= 0 && next < filteredMajors.length) { e.preventDefault(); majorFocus = next; }
      } else if (view === "subs" && major) {
        const next = focus + delta;
        if (next >= 0 && next < major.subs.length) { e.preventDefault(); focus = next; }
      }
    }
  }
  // Outside click closes the loader menu.
  $effect(() => {
    if (!open) return;
    const off = (e) => {
      if (menu && !e.target.closest(".p-pill")) { menu = false; }
    };
    window.addEventListener("click", off);
    return () => window.removeEventListener("click", off);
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
  // FORCED means forced: no prompt, no "Later" button to hide behind.
  // The one sacred rule: a live game session is untouchable — updates
  // queue up as `updateInfo` and only land once the launcher is idle.
  let updateInfo = $state(null); // deferred update waiting for idle
  let applyingUpdate = $state(false);
  let lastDeferAt = 0;
  const launchBusy = () => $launchState === "running" || $launchState === "working" || $launchState === "loading";
  async function maybeCheckForUpdate(initial = false) {
    // Brief delay on the first check so restored settings
    // (autoUpdateLauncher) land first.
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
        // Backend saw a live game the frontend state hadn't caught
        // up with (or vice versa). Park it and retry on the next
        // idle transition — with a cooldown so a stale state can't
        // spin this into a download loop of eternal re-download.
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
  // The moment the launcher goes idle (game closed / launch failed
  // back to earth), a queued forced update fires immediately.
  $effect(() => {
    if (launchBusy() || !updateInfo || applyingUpdate) return;
    if (Date.now() - lastDeferAt < 30000) return;
    const info = updateInfo;
    updateInfo = null;
    applyUpdateNow(info);
  });

  // ---------- "What's new" (first launch after an update) ----------
  let whatsNew = $state(null); // {version, lines}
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
  // The changelog is written for developers; this dialog is not.
  // Internal-only bullets are dropped and the worst jargon is
  // translated (the full text still lives in the Changelog panel).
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
    // Offline fallback list (single built-in entry): not real data,
    // don't burn the one-shot check on it — wait for the real fetch.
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
      // Stamp the marker either way: patch notes are a one-time
      // screening, not a recurring jumpscare on every launch.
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
      // Modrinth unreachable/slow must never stall a launch.
      toast(`Mod checks unavailable, launching anyway (${e?.message || e})`, "info");
      return null;
    }
  }

  async function launch() {
    // Launching always shows the console (reopens it if hidden) so
    // download/launch progress and errors are visible.
    if (!$consoleOpen) consoleOpen.set(true);
    if (launching || $launchState === "working" || $launchState === "loading") return;
    launching = true;
    // Optimistic: show activity immediately, before the backend starts,
    // so the button never sits silent while presets/preflight run.
    launchState.set("working");
    launchStatus.set("Preparing launch…");
    let started = false;
    try {
      const isVanilla = $selectedAddon === "vanilla" || $selectedAddon === "base";
      if (!isVanilla) {
        // Silently ensure the performance preset is
        // installed (already-present mods are skipped by the planner).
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
        // Essentials auto-install (Crest profiles only): the user
        // already picked Crest + a loader in the picker, so there's
        // no separate consent step — missing mods just land.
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

        // 1) Mod updates first (never applied without a choice).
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

        // 2) Missing dependencies: offer to install them.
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

        // 3) Compatibility issues on the final mod set.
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
      // Backend normally resets the state; guard against an invoke-level
      // rejection leaving the button stuck on "working".
      if ($launchState === "working") {
        launchState.set("ready");
        launchStatus.set("");
      }
    } finally {
      launching = false;
      // Cancelled out of a dialog before the backend took over: undo the
      // optimistic "working" so the button returns to its ready state.
      if (!started && $launchState === "working") {
        launchState.set("ready");
        launchStatus.set("");
      }
    }
  }

  // Recent server click: copy its IP and bump it to the front of
  // the recents list (it is the most recently played one now).
  async function copyRecent(s) {
    try {
      await navigator.clipboard.writeText(s.address);
    } catch {
      const ta = document.createElement("textarea");
      ta.value = s.address;
      document.body.appendChild(ta);
      ta.select();
      try { document.execCommand("copy"); } catch {}
      ta.remove();
    }
    toast(`Copied IP: ${s.address}`, "ok");
    try {
      await api.addRecentServer(s.name, s.address, s.players || "", s.tags || "", iconOf(s));
      recent.set(await api.recentServers());
    } catch {}
  }

  // Recents recorded before icons were stored have no icon (and stale
  // player counts): ping them once per distinct list to backfill both
  // for display. Stored values win when present.
  let recentInfo = $state({}); // address -> {icon, players}
  const iconOf = (s) => s.icon || recentInfo[s.address]?.icon || "";
  const playersOf = (s) => recentInfo[s.address]?.players || s.players || "";
  let lastPingKey = "";
  $effect(() => {
    const list = $recent;
    const key = list.map((s) => s.address).join("|");
    if (key && key !== lastPingKey) {
      lastPingKey = key;
      refreshRecentInfo(list);
    }
  });
  async function refreshRecentInfo(list) {
    const missing = list.filter((s) => !s.icon && !recentInfo[s.address]);
    if (!missing.length) return;
    const results = await Promise.allSettled(missing.map((s) => api.pingServer(s.address)));
    const next = { ...recentInfo };
    results.forEach((r, i) => {
      if (r.status === "fulfilled" && r.value) {
        next[missing[i].address] = {
          icon: r.value.favicon || r.value.iconUrl || "",
          players: r.value.players || "",
        };
      }
    });
    recentInfo = next;
  }

  // Cancel an in-progress instance download (backend flag; the
  // install loop aborts and launch state resets to ready).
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

  // Stop a running Minecraft process (backend kill_game).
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

  // filtered majors for the grid
  const filteredMajors = $derived.by(() => {
    if (!loader) return [];
    const q = query.trim().toLowerCase();
    if (!q) return loader.majors;
    return loader.majors.filter(
      (m) =>
        `${loader.name} ${m.id}`.toLowerCase().includes(q) ||
        m.subs.some((s) => s.v.toLowerCase().includes(q))
    );
  });

  // Clamp the carousel focus when search/loader changes the list length.
  const majorFocusSafe = $derived.by(() => {
    const n = filteredMajors.length;
    if (!n) return 0;
    return Math.min(Math.max(majorFocus, 0), n - 1);
  });

  // ---------- news + recents ----------
  // Pager state: index 0 is the newest entry; Newer/Older step through the
  // fetched lists (clamped so a shrinking list can't strand the index).
  const newsEntries = $derived($news?.news || []);
  let newsIdx = $state(0);
  const newsIndexSafe = $derived(
    newsEntries.length ? Math.min(Math.max(newsIdx, 0), newsEntries.length - 1) : 0
  );
  const newsEntry = $derived(newsEntries[newsIndexSafe] || null);

  const changelogs = $derived.by(() => {
    if (Array.isArray($news?.changelogs) && $news.changelogs.length) return $news.changelogs;
    return $news?.changelog ? [$news.changelog] : [];
  });
  let changelogIdx = $state(0);
  const changelogIndexSafe = $derived(
    changelogs.length ? Math.min(Math.max(changelogIdx, 0), changelogs.length - 1) : 0
  );
  const changelog = $derived(changelogs[changelogIndexSafe] || null);
  // Changelog: the note line (from the backend) renders before the list.
  const changelogNote = $derived(changelog?.body?.find((b) => b.startsWith("Not an official")) || "");
  const changelogItems = $derived((changelog?.body || []).filter((b) => !b.startsWith("Not an official")));

  // Plain-text news/changelog lines may contain bare URLs. Escape the text,
  // then wrap http(s) URLs in anchors (App.svelte routes them to the
  // system browser). Already-HTML changelog items are left as-is.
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

  <!-- ================= Version picker ================= -->
  {#if open}
    <div class="picker" role="dialog" aria-label="Choose a version" bind:this={pickerEl} onkeydown={onPickerKeydown} tabindex="-1">
      <div class="p-top">
        {#if view === "majors"}
          <div class="p-pill">
            <button
              class="loader-btn"
              id="lb"
              type="button"
aria-expanded={menu}
              onclick={() => (menu = !menu)}
            >
              <span class="ico">{@html loaderIcon(loader?.name || "Crest")}</span>
              {loader?.name || "Crest"}
              <span class="chev"><Icon name="ChevDown" /></span>
            </button>
            <span class="p-divider"></span>
            <input
              class="p-search"
              id="ps"
              type="search"
              placeholder="Search your {loader?.name || 'Crest'} versions..."
              autocomplete="off"
              bind:value={query}
              oninput={() => (majorFocus = 0)}
              aria-label="Search versions"
            />
            {#if menu}
              <ul class="p-menu" id="pm">
                {#each loaders as l (l.id)}
                  <li>
                    <button
                      type="button"
                      class="p-menu-item"
                      data-l={l.id}
                      aria-pressed={l.id === loader?.id}
                      onclick={() => {
                        selectedLoader.set(l.name);
                        menu = false;
                        query = "";
                        const idx = l.majors.findIndex((m) => m.subs.some((s) => s.v === $selectedVersion));
                        majorFocus = idx >= 0 ? idx : 0;
                      }}
                    >
                      <span class="ico">{@html loaderIcon(l.name)}</span>{l.name}
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          </div>
          <button class="p-close" type="button" onclick={closePicker}>
            <Icon name="X" /> Close
          </button>
        {:else}
          <div class="p-pill title">
            {view === "subs"
              ? `Selected version ${loader?.name} ${major?.id}`
              : `Selected subversion ${loader?.name} ${sub}`}
          </div>
          <button class="p-close" type="button" onclick={goBack}>
            <Icon name="Newer" /> Back
          </button>
        {/if}
      </div>

      <div class="p-body">
        {#key view}
          <div class="p-screen" in:fade={{ duration: reduceMotion ? 0 : 120 }}>
        {#if view === "majors"}
          {#if loading}
            <div class="car sk-car" role="status" aria-label="Loading versions">
              <div class="sk sk-card side"></div>
              <div class="sk sk-card mid"></div>
              <div class="sk sk-card side"></div>
              <span class="sr-only">Loading versions…</span>
            </div>
          {:else if loadError}
            <div class="empty-note">
              <p>Couldn't load the version list.</p>
              <p class="err">{loadError}</p>
              <button class="retry" onclick={fetchVersions}>Retry</button>
            </div>
          {:else if !loader}
            <div class="empty-note">No loaders available.</div>
          {:else if !loader.majors.length}
            <div class="empty-note">
              <p>No versions for {loader.name} yet.</p>
              <button class="retry" onclick={fetchVersions}>Refresh</button>
            </div>
          {:else if filteredMajors.length}
            <div class="car majors">
              {#each [majorFocusSafe - 1, majorFocusSafe, majorFocusSafe + 1] as i (i)}
                {#if i >= 0 && i < filteredMajors.length}
                  {@const m = filteredMajors[i]}
                  <button
                    class="vcard {i === majorFocusSafe ? 'mid' : 'side'}"
                    data-focus={i}
                    onclick={() => (i === majorFocusSafe ? openMajor(m) : (majorFocus = i))}
                  >
                    <img class="art" src={artFor(m.id)} alt="" draggable="false" decoding="async" onerror={onArtError} />
                    <span class="t">{loader.name} {m.id}</span>
                  </button>
                {:else}
                  <div class="ghost"></div>
                {/if}
              {/each}
              <button
                class="arrow l"
                disabled={majorFocusSafe <= 0}
                aria-label="Previous version"
                onclick={() => (majorFocus = Math.max(0, majorFocusSafe - 1))}
              ><Icon name="Left" /></button>
              <button
                class="arrow r"
                disabled={majorFocusSafe >= filteredMajors.length - 1}
                aria-label="Next version"
                onclick={() => (majorFocus = Math.min(filteredMajors.length - 1, majorFocusSafe + 1))}
              ><Icon name="Right" /></button>
            </div>
          {:else}
            <div class="empty-note">No versions match “{query}”.</div>
          {/if}
        {:else if view === "subs"}
          <div class="car">
            {#if major}
              {#each [focus - 1, focus, focus + 1] as i (i)}
                {#if i >= 0 && i < major.subs.length}
                  <button
                    class="vcard sub {i === focus ? 'mid' : 'side'}"
                    data-focus={i}
                    onclick={() => (i === focus ? pickSub(major.subs[i].v) : (focus = i))}
                  >
                    <img class="art" src={subArtFor(major.subs[i].v, major.id)} data-fallback={familyArt(major.id)} alt="" draggable="false" decoding="async" onerror={onArtError} />
                    <span class="t">{major.subs[i].v}</span>
                  </button>
                {:else}
                  <div class="ghost"></div>
                {/if}
              {/each}
              <button
                class="arrow l"
                disabled={focus <= 0}
                aria-label="Previous version"
                onclick={() => (focus -= 1)}
              ><Icon name="Left" /></button>
              <button
                class="arrow r"
                disabled={focus >= major.subs.length - 1}
                aria-label="Next version"
                onclick={() => (focus += 1)}
              ><Icon name="Right" /></button>
            {/if}
          </div>
        {:else if view === "detail"}
          <div class="detail">
            <div class="vcard">
              <img class="art" src={detailArtFor()} data-fallback={familyArt(major?.id || "")} alt="" draggable="false" decoding="async" onerror={onArtError} />
              <span class="t" style="font-size:clamp(34px,20cqw,62px)">{sub}</span>
            </div>
            <div class="d-info" use:scrollbar>
              <p class="d-desc">
                {#if detailInfo.released}<span class="d-date">Released {detailInfo.released}.</span>{/if}
                {detailInfo.description}
              </p>
              <div class="d-addons">
                <h3>Addons</h3>
                {#each addonList as a (a.id)}
                  <button
                    class="tile"
                    type="button"
                    data-addon={a.id}
                    title={a.name}
                    aria-label={a.name}
                    aria-pressed={addon === a.id}
                    onclick={() => (addon = a.id)}
                  >
                    {#if a.svg}<Icon name={a.svg} />{:else}<img src={a.img} alt="" />{/if}
                  </button>
                {/each}
              </div>
              {#if addon === "base"}
                <p class="d-note">Note: pure vanilla — no modloader, so no mods, HUD or FPS boosts here. Pick Fabric above for Sodium, presets and the full Crest experience. Resource packs and datapacks still work.</p>
              {:else if addon === "vanilla"}
                <p class="d-note">Note: no modloader selected — mods can't be installed. Pick Fabric, Forge or NeoForge above for Sodium and presets. Resource packs and datapacks still work.</p>
              {:else if addon === "fabric" && loader?.name === "Crest"}
                <p class="d-note">Note: just launch — your performance and essential mods install themselves the first time you play this version.</p>
              {:else if addon === "fabric" || addon === "forge" || addon === "neoforge"}
                <p class="d-note">Note: just launch — your performance mods install themselves the first time you play this version.</p>
              {/if}
              <button class="pick" type="button" class:done={picked} onclick={confirmPick}>
                {picked ? "SELECTED" : "SELECT VERSION"}
              </button>
              <div class="d-note" aria-live="polite">{note}</div>
            </div>
          </div>
        {/if}
          </div>
        {/key}
      </div>
    </div>
  {/if}
</section>

<div class="columns">
  <!-- News -->
  <section class="col">
    <h2>Latest News</h2>
    <div class="panel news">
      <div class="news-head">
        {#if newVersionNotice}
          <div class="release-note" role="status">
            <Icon name="Play" />
            <span>{newVersionNotice}</span>
          </div>
        {/if}
        {#if newsEntry}
          <div class="entry-head">
            <span class="entry-date">{newsEntry.date}</span>
            <div class="pager">
              <button aria-label="Newer" disabled={newsIndexSafe <= 0} onclick={() => (newsIdx = Math.max(0, newsIndexSafe - 1))}><Icon name="Newer" /></button>
              <button aria-label="Older" disabled={newsIndexSafe >= newsEntries.length - 1} onclick={() => (newsIdx = Math.min(newsEntries.length - 1, newsIndexSafe + 1))}><Icon name="Older" /></button>
            </div>
          </div>
          <h3 class="entry-title">{newsEntry.title}</h3>
        {/if}
      </div>
      {#if newsEntry}
        <div class="news-body" use:scrollbar>
          <div class="body">
            {#each newsEntry.body as p (p)}<p>{@html linkifyText(p)}</p>{/each}
          </div>
        </div>
      {:else}
        <div class="sk-lines" aria-hidden="true">
          <span class="sk-line" style="width: 34%"></span>
          <span class="sk-line" style="width: 76%"></span>
          <span class="sk-line" style="width: 92%"></span>
          <span class="sk-line" style="width: 88%"></span>
          <span class="sk-line" style="width: 54%"></span>
        </div>
        <span class="sr-only" role="status">Loading news…</span>
      {/if}
    </div>
  </section>

  <!-- Changelog -->
  <section class="col">
    <h2>Changelog</h2>
    <div class="panel changelog">
      {#if changelog}
        <div class="changelog-head">
          <div class="entry-head">
            <span class="entry-date">{changelog.date}</span>
            <div class="pager">
              <button aria-label="Newer" disabled={changelogIndexSafe <= 0} onclick={() => (changelogIdx = Math.max(0, changelogIndexSafe - 1))}><Icon name="Newer" /></button>
              <button aria-label="Older" disabled={changelogIndexSafe >= changelogs.length - 1} onclick={() => (changelogIdx = Math.min(changelogs.length - 1, changelogIndexSafe + 1))}><Icon name="Older" /></button>
            </div>
          </div>
          <h3 class="entry-title">{changelog.title}</h3>
        </div>
        <div class="changelog-body" use:scrollbar>
          {#if changelogNote}<div class="note">{@html linkifyText(changelogNote)}</div>{/if}
          <ul class="changes">
            {#each changelogItems as li (li)}
              <li>{@html li}</li>
            {/each}
          </ul>
        </div>
      {:else}
        <div class="sk-lines" aria-hidden="true">
          <span class="sk-line" style="width: 38%"></span>
          <span class="sk-line" style="width: 90%"></span>
          <span class="sk-line" style="width: 82%"></span>
          <span class="sk-line" style="width: 86%"></span>
        </div>
        <span class="sr-only" role="status">Loading changelog…</span>
      {/if}
    </div>
  </section>

  <!-- Recent servers -->
  <section class="col">
    <h2>Recent Servers</h2>
    <div class="panel" use:scrollbar>
      <div class="servers">
        {#each $recent as s (s.address)}
          <button class="server" onclick={() => copyRecent(s)} title={s.address}>
            <span class="icon"><Icon name="Image" />{#if iconOf(s)}<img src={iconOf(s)} alt="" loading="lazy" onerror={(e) => (e.target.style.display = "none")} />{/if}</span>
            <span class="info">
              <span class="name">{s.name}</span>
              <span class="tags">{s.tags || s.address}</span>
            </span>
            <span class="count">{playersOf(s) || "—"}</span>
          </button>
        {:else}
          <div class="body"><p>No servers yet — join one from the Servers page.</p></div>
        {/each}
      </div>
    </div>
  </section>
</div>
</div>

<style>
  /* main.html content column: hero on top, three columns below. */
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
  .playpage .columns {
    flex: 1; min-height: 0;
    display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 22px;
  }
  .playpage .col { display: flex; flex-direction: column; min-height: 0; }
  .playpage .col > h2 {
    font-size: 24px; font-weight: 700; line-height: 1; letter-spacing: .3px;
    margin-bottom: 14px; text-transform: uppercase;
  }
  .playpage .panel {
    flex: 1; min-height: 0; overflow: auto;
    background: var(--panel); border-radius: var(--r-panel); padding: 14px;
  }
  /* The news/changelog headers (date, title, arrows — plus the news
     release banner) stay pinned; only the content below them scrolls. */
  .playpage .panel.changelog, .playpage .panel.news { display: flex; flex-direction: column; overflow: hidden; }
  .playpage .changelog-head, .playpage .news-head { flex: none; }
  .playpage .changelog-body, .playpage .news-body { flex: 1; min-height: 0; overflow: auto; }
  .playpage .entry-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px; }
  .playpage .entry-date { font-size: 13px; font-weight: 600; color: var(--text-dim); letter-spacing: .3px; }
  .playpage .pager { display: flex; gap: 12px; }
  .playpage .pager button { width: 22px; height: 22px; color: var(--text); }
  .playpage .pager button:disabled { color: #444; cursor: default; }
  .playpage .pager :global(svg) { width: 22px; height: 22px; }
  .playpage .entry-title { font-size: 22px; font-weight: 600; line-height: 1.1; margin: 4px 0 8px 12px; }
  .playpage .panel.changelog .entry-title { margin-left: 0; font-size: 20px; font-weight: 500; }
  .playpage .body p { font-size: 13px; line-height: 1.4; font-weight: 500; margin-bottom: 14px; }
  .playpage .note {
    margin: 8px 0 14px; padding: 8px 12px;
    background: var(--accent-soft); border-left: 3px solid var(--accent);
    font-size: 12px; line-height: 1.4; font-style: italic; color: #cfc6b6;
    border-radius: 0 6px 6px 0;
  }
  .playpage .changes { list-style: none; }
  .playpage .changes li {
    position: relative; padding-left: 16px; margin-bottom: 12px;
    font-size: 12px; line-height: 1.4; font-weight: 500;
  }
  .playpage .changes li::before {
    content: ""; position: absolute; left: 3px; top: .55em;
    width: 3px; height: 3px; border-radius: 50%; background: var(--text);
  }
  .sk-lines { display: flex; flex-direction: column; gap: 12px; padding: 6px 2px; }

  /* ================= Version picker (from version.html) ================= */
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

  .picker:focus { outline: 0; }
  .picker {
    position: absolute; inset: 0; z-index: 4; display: flex; flex-direction: column; gap: 14px;
    padding: 24px 14px 14px; background: rgba(0, 0, 0, .55);
    animation: picker-in .14s ease-out backwards;
  }
  @keyframes picker-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .p-top { display: flex; align-items: center; gap: 56px; padding-left: 16.5%; min-height: 40px; flex: none; }
  .p-pill {
    position: relative; flex: 1; min-width: 0; height: 40px; display: flex; align-items: center;
    background: var(--pill); border-radius: 10px; padding: 0 8px; color: var(--text);
  }
  .p-pill.title { justify-content: center; font: 700 17px var(--font-display); letter-spacing: .2px; text-transform: uppercase; }
  .p-close { display: flex; align-items: center; gap: 8px; height: 40px; padding: 0 4px; font: 600 22px var(--font-display); color: var(--text); border-radius: 8px; white-space: nowrap; transition: color .15s, transform .15s; }
  .p-close:hover { color: var(--accent); }
  .p-close :global(svg) { width: 17px; height: 17px; }

  .loader-btn { display: flex; align-items: center; gap: 8px; height: 32px; padding: 0 10px 0 4px; font: 600 19px var(--font-display); border-radius: 6px; transition: background .15s, transform .15s; }
  .loader-btn:hover { background: rgba(255,255,255,.07); }
  .loader-btn .ico { width: 26px; height: 26px; display: grid; place-items: center; }
  .loader-btn .ico :global(img) { width: 24px; height: 24px; image-rendering: pixelated; }
  .loader-btn .ico :global(svg) { width: 22px; height: 22px; }
  .loader-btn .chev { width: 10px; height: 10px; color: #bbb; transition: transform .15s; }
  .loader-btn[aria-expanded="true"] .chev { transform: rotate(180deg); }
  .p-divider { width: 1px; height: 22px; background: #2a2a2a; margin: 0 10px 0 2px; flex: none; }
  .p-search { flex: 1; min-width: 0; height: 32px; background: none; border: 0; outline: 0; font: 500 18px var(--font-display); color: var(--text); }
  .p-search::placeholder { color: #4a4a4a; }
  .p-menu {
    position: absolute; left: 6px; top: 44px; z-index: 6; min-width: 112px; padding: 4px; list-style: none;
    background: #0a0a0a; border: 1px solid #1f1f1f; border-radius: 8px; box-shadow: 0 10px 30px rgba(0,0,0,.6);
    animation: menu-in .14s ease-out;
  }
  .p-menu li { list-style: none; }
  .p-menu-item { display: flex; align-items: center; gap: 8px; height: 30px; width: 100%; padding: 0 8px 0 4px; border-radius: 5px; font: 600 16px var(--font-display); cursor: pointer; color: #bdbdbd; text-align: left; }
  .p-menu-item:hover, .p-menu-item[aria-pressed="true"] { background: #1b1b1b; color: var(--text); }
  .p-menu .ico { width: 24px; height: 24px; display: grid; place-items: center; }
  .p-menu :global(img) { width: 22px; height: 22px; image-rendering: pixelated; }
  .p-menu :global(svg) { width: 20px; height: 20px; }

  .p-body { flex: 1; min-height: 0; }
  .p-screen { height: 100%; }
  /* The carousel fits in the normal 38% hero. The detail screen has more
     text below the art and needs a taller picker. */
  .playpage .hero.detail-open { flex-basis: 56%; }
  .vcard {
    position: relative; isolation: isolate; container-type: inline-size; display: grid; place-items: center; overflow: hidden;
    border-radius: 12px;
    background: #15181d;
    color: #fff; min-height: 0; text-align: center;
    transition: transform .18s ease-out, box-shadow .18s, opacity .18s;
  }
  /* Art as a real <img>: CSS background images on a scrolling grid made
     WebKitGTK drop tiles (black cards) while decoding/scrolling. */
  .vcard .art {
    position: absolute; inset: 0; z-index: 0; width: 100%; height: 100%;
    object-fit: cover; object-position: center; pointer-events: none;
  }
  .vcard::before { content: ""; position: absolute; inset: 0; z-index: 1; background: linear-gradient(180deg, rgba(0,0,0,.08), rgba(0,0,0,.32)); }
  .vcard.mid { transform: scale(1); }
  .vcard.mid:hover { box-shadow: 0 8px 24px rgba(0,0,0,.5); }
  .vcard:active { transform: scale(.985); }
  /* Unselected side cards get the reference blur. The art is only 700x394
     now, so filtering two small <img> cards no longer causes black tiles.
     Filter is deliberately not transitioned: interpolating blur radius on
     every frame is what flashed black in WebKitGTK while scrolling. */
  .vcard.side { filter: blur(3px) brightness(.75); opacity: .75; transform: scale(.93); }
  .vcard.side:hover { filter: blur(3px) brightness(.85); opacity: .85; }
  .vcard .t { position: relative; z-index: 2; font: 700 clamp(26px, 14cqw, 52px)/1 var(--font-display); letter-spacing: -.5px; text-transform: uppercase; text-shadow: 0 2px 14px rgba(0,0,0,.45); padding: 0 6px; }
  .vcard.sub .t { font-size: clamp(30px, 19cqw, 62px); }
  .empty-note { height: 100%; display: grid; place-items: center; color: #8a8a8a; font: 500 15px var(--font-display); }
  .empty-note p { margin: 4px 0; }
  .empty-note .err { color: #6f6f6f; font-size: 11px; max-width: 420px; }
  .empty-note .retry {
    margin-top: 10px; height: 26px; padding: 0 14px; border-radius: 6px;
    background: var(--accent); color: #fff; font: 700 12px var(--font-display); letter-spacing: .2px;
  }
  .empty-note .retry:hover { filter: brightness(1.1); }
  /* "New version out" banner at the top of the news panel. */
  .release-note {
    display: flex; align-items: center; gap: 8px; margin-bottom: 10px; padding: 8px 10px;
    background: var(--accent-soft); border-left: 3px solid var(--accent); border-radius: 0 6px 6px 0;
    font: 500 12.5px/1.4 var(--font-ui); color: var(--text);
  }
  .release-note :global(svg) { width: 14px; height: 14px; color: var(--accent); flex: none; }

  .car { height: 100%; display: grid; grid-template-columns: minmax(0, .82fr) minmax(0, 1fr) minmax(0, .82fr); gap: clamp(40px, 7%, 76px); position: relative; align-items: center; container-type: size; }
  /* Keep every carousel card 16:9 at any window size. The width is capped by
     the carousel height so the card can never grow taller than the picker. */
  .car .vcard {
    width: min(100%, calc(100cqh * 16 / 9));
    height: auto;
    aspect-ratio: 16 / 9;
    justify-self: center;
    align-self: center;
  }
  .car .ghost { visibility: hidden; }
  .sk-car { pointer-events: none; }
  .sk-card {
    width: min(100%, calc(100cqh * 16 / 9));
    aspect-ratio: 16 / 9;
    justify-self: center;
    align-self: center;
    border-radius: 12px;
    background: #15181d;
  }
  .sk-card.side { opacity: .65; transform: scale(.93); }
  .car .arrow {
    position: absolute; top: 50%; transform: translate(-50%, -50%); width: 36px; height: 36px; display: grid; place-items: center;
    color: var(--text); border-radius: 50%; z-index: 2;
    transition: color .15s, background .15s, transform .15s;
  }
  .car .arrow:hover { color: var(--accent); background: rgba(0,0,0,.35); }
  .car .arrow:active { transform: translate(-50%, -50%) scale(.95); }
  .car .arrow:disabled { opacity: 0; pointer-events: none; }
  .car .arrow :global(svg) { width: 22px; height: 22px; }
  .car .arrow.l { left: calc((100% - 2 * clamp(40px, 7%, 76px)) * .82 / 2.64 + clamp(40px, 7%, 76px) / 2); }
  .car .arrow.r { right: auto; left: calc(100% - ((100% - 2 * clamp(40px, 7%, 76px)) * .82 / 2.64) - clamp(40px, 7%, 76px) / 2); }

  .detail { height: 100%; display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.04fr); gap: 8px 8px; align-items: stretch; padding: 14px 0 16px 10px; container-type: size; }
  .detail .vcard {
    cursor: default;
    /* Keep the detail artwork at the source 700x394 size; it used to keep
       growing with the fullscreen window until it dominated the screen. */
    width: min(600px, 100%, calc(100cqh * 16 / 9));
    max-height: 394px;
    height: auto;
    aspect-ratio: 16 / 9;
    justify-self: center;
    align-self: center;
  }
  .detail .vcard:hover { box-shadow: none; }
  .detail .vcard:active { transform: none; }
  /* align-self:stretch + safe centering: plain centering overflows
     both ends when the text is tall (top clipped under the header
     pill, bottom clipped at the panel edge, scroll can't reach it). */
  .d-info { display: flex; align-self: stretch; justify-content: safe center; flex-direction: column; gap: 12px; min-width: 0; padding: 8px 24px 8px 12px; overflow-y: auto; animation: detail-in .16s ease-out backwards; }
  @keyframes detail-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .d-info > * { flex: none; }
  .d-info p { color: var(--text); }
  .d-info .d-desc { font: 400 14px/1.6 var(--font-ui); }
  .d-info .d-date { font-weight: 700; color: #fff; }
  .d-addons { display: flex; align-items: center; gap: 10px; }
  .d-addons h3 { font: 600 20px var(--font-display); margin-right: 4px; }
  .tile { position: relative; width: 32px; height: 32px; border-radius: 7px; background: var(--tile); display: grid; place-items: center; transition: background .15s, transform .15s; }
  .tile:hover { background: #34373c; }
  .tile :global(img), .tile :global(svg) { filter: grayscale(1) brightness(.65); opacity: .55; transition: filter .15s, opacity .15s; }
  .tile :global(img) { width: 26px; height: 26px; image-rendering: pixelated; }
  .tile :global(svg) { width: 24px; height: 24px; color: #e8e8e8; }
  .tile[aria-pressed="true"] :global(img),
  .tile[aria-pressed="true"] :global(svg) { filter: none; opacity: 1; }
  .tile[aria-pressed="true"]::after {
    content: "✓";
    position: absolute; top: -6px; right: -6px; z-index: 1;
    width: 14px; height: 14px; border-radius: 50%;
    display: grid; place-items: center;
    background: var(--on);
    font: 700 10px/1 var(--font-ui);
    animation: pop-in .18s ease-out both;
  }
  .pick { align-self: flex-start; height: 36px; padding: 0 18px; background: var(--accent); color: #fff; border-radius: 6px; font: 700 14px var(--font-display); letter-spacing: .2px; transition: background .18s, filter .15s, transform .15s; }
  .pick:hover { filter: brightness(1.1); }
  .pick.done { background: #1f9d55; animation: pop-in .2s ease-out backwards; }
  .d-info .d-note:empty { display: none; }
  .d-info .d-note { font: 500 12.5px/1.5 var(--font-display); color: #9a9a9a; }
  @media (prefers-reduced-motion: reduce) { .vcard, .loader-btn .chev { transition: none; } }
</style>
