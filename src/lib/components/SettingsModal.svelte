<script>
  import Icon from "./Icon.svelte";
  import * as api from "../api.js";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { settings, refreshSettings, patchSettings, toast } from "../stores.js";

  let { open = $bindable(false) } = $props();

  const TABS = [
    { id: "general", label: "General", icon: "General", title: "General Settings", q: "game resolution window size on launch fullscreen windowed maximum ram memory cap for the game process minimum allocated auto-update launcher download automatically check for game updates notify when a new minecraft version is out" },
    { id: "java", label: "Java & Runtime", icon: "Java", title: "Java & Runtime Settings", q: "java runtime select the jvm used to launch the game jvm arguments extra flags passed to the jvm" },
    { id: "mods", label: "Mods & Loaders", icon: "Mods", title: "Mods & Loaders Settings", q: "mod installer select the to download mods from modrinth api key token pat personal access token authentication compatibility checking warn before launching if conflicts are detected check missing dependencies detect and offer to install required block launch on conflict prevent when a hard is found auto-update all mods automatically and apply on" },
    { id: "folders", label: "Folders", icon: "Folders", title: "Folders Settings", q: "crest game folder .crest root directory screenshots saves" },
    { id: "privacy", label: "Privacy", icon: "Privacy", title: "Privacy Settings", q: "enable analytics send anonymous crash reports discord rich presence show game activity in" },
    // Hidden until unlocked by Ctrl/Cmd+clicking the version 7 times.
    { id: "debug", label: "Debug", icon: "Hammer", title: "Debug", q: "debug require microsoft account offline guest sign in developer testing" },
  ];
  let tab = $state("general");
  let q = $state("");

  // Hidden Debug section: Ctrl/Cmd+click the version number 7 times.
  let debugUnlocked = $state(false);
  let versionPresses = $state(0);
  function onVersionClick(e) {
    if (!e.ctrlKey && !e.metaKey) {
      versionPresses = 0;
      return;
    }
    versionPresses += 1;
    if (versionPresses >= 7 && !debugUnlocked) {
      debugUnlocked = true;
      q = "";
      tab = "debug";
      toast("Debug section unlocked", "ok");
    }
  }

  // Awaited toggle: confirm the backend actually stored the new value
  // (the generic fire-and-forget set() silently swallowed failures,
  // which left the MS-for-offline gate on after turning it off).
  async function toggleRequireMs(e) {
    const val = e.target.checked;
    try {
      const updated = await patchSettings({ requireMsForOffline: val });
      if (updated?.requireMsForOffline !== val) {
        toast(`Setting didn't save (backend: ${updated?.requireMsForOffline})`, "error");
      }
    } catch (err) {
      toast(err?.message || String(err), "error");
    }
  }

  // Java dropdown options: the four labels from settings.html; the detected
  // list is used to pick the "Auto Detect (JAVA n)" default label.
  const JAVA_OPTIONS = ["Auto Detect (JAVA 21)", "Java 17", "Java 21", "Java 8"];
  let javaOptions = $state(JAVA_OPTIONS);
  let javaMenu = $state(null); // which dd is open: 'java' | 'installer' | null

  $effect(() => {
    if (open) {
      refreshSettings().catch(() => {});
      api
        .detectJava()
        .then((r) => {
          // If detection found a java, keep the reference option list but
          // reflect the detected major version in the Auto Detect label.
          const javas = r.javas || [];
          if (javas.length && javas[0].version) {
            javaOptions = [`Auto Detect (JAVA ${javas[0].version})`, ...JAVA_OPTIONS.slice(1)];
          }
        })
        .catch(() => {});
    }
  });

  const s = $derived($settings);

  function set(patch) {
    // Sliders keep min<=max consistent like the mockup.
    if (patch.minRam && s && patch.minRam > s.maxRam) patch.maxRam = patch.minRam;
    if (patch.maxRam && s && patch.minRam > patch.maxRam) patch.minRam = patch.maxRam;
    patchSettings(patch).catch(() => {});
  }

  // Slider percentage for the track fill + output position.
  function pctOf(v, min, max) {
    return ((v - min) / (max - min)) * 100;
  }
  // settings.html: output at calc(p% + (6 - p*0.12)px)
  function outLeft(p) {
    return `calc(${p}% + ${(8 - p * 0.16).toFixed(2)}px)`;
  }

  // ---------- search (1:1 with settings.html applySearch) ----------
  // Rows filter by their data-q keywords; tabs without hits dim; the open
  // tab auto-switches to the first with hits; "No settings match." otherwise.
  const qq = $derived(q.trim().toLowerCase());
  const rowVisible = (dataQ) => !qq || (dataQ || "").includes(qq);
  const tabHits = $derived.by(() => {
    const hits = {};
    for (const t of TABS) hits[t.id] = rowVisible(t.q) ? 1 : 0;
    return hits;
  });
  const tabDim = $derived((t) => !!qq && !tabHits[t]);
  const curTab = $derived(TABS.find((t) => t.id === tab));
  const curHasHits = $derived(!qq || tabHits[curTab.id] > 0);
  const noMatch = $derived(!!qq && !curHasHits);

  function onSearchInput(e) {
    q = e.target.value;
    const trimmed = q.trim().toLowerCase();
    if (trimmed) {
      // switch to the first tab with hits (Debug stays hidden until unlocked)
      const first = TABS.find(
        (t) => (t.id !== "debug" || debugUnlocked) && t.q.includes(trimmed)
      );
      if (first && first.id !== tab) tab = first.id;
    }
  }
  function navClick(id) {
    q = "";
    tab = id;
    javaMenu = null;
  }

  function close() {
    javaMenu = null;
    open = false;
  }

  // Escape closes the modal (not keyboard navigation).
  $effect(() => {
    if (!open) return;
    const off = (e) => e.key === "Escape" && close();
    window.addEventListener("keydown", off);
    return () => window.removeEventListener("keydown", off);
  });

  async function clearCache(e) {
    const btn = e.currentTarget;
    try {
      await api.clearCache();
      btn.textContent = "Cache cleared";
      setTimeout(() => (btn.textContent = "Clear Cache"), 1400);
    } catch (err) {
      toast(err?.message || String(err), "error");
    }
  }
  async function reset() {
    try {
      await api.resetSettings();
      await refreshSettings();
      toast("Settings reset to defaults", "ok");
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }
  async function openLogs() {
    try {
      await api.openLogsFolder();
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }
  // Folder fields may carry {gameDir}/{version} templates in older
  // settings files; the backend resolves them too, but resolve here as
  // well so the inputs always show (and Browse always opens) real paths.
  function resolveFolder(p) {
    if (!p) return "";
    const game = s?.gameDir || "";
    const ver = s?.selectedVersion || "";
    return p.replaceAll("{gameDir}", game).replaceAll("{version}", ver);
  }
  async function browse(dir) {
    try {
      await api.openFolder(resolveFolder(dir));
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }
</script>

{#if open}
  <div class="modal-root">
    <button type="button" class="backdrop" aria-label="Close settings" onclick={close}></button>
    <div class="modal" aria-label="Settings">
      <aside class="m-side">
        <label class="m-search">
          <Icon name="Search" />
          <input value={q} oninput={onSearchInput} type="search" placeholder="Search settings..." autocomplete="off" />
        </label>
        <div class="m-nav">
          {#each TABS as t (t.id)}
            {#if t.id !== "debug" || debugUnlocked}
              <button aria-pressed={t.id === tab} class:dim={qq && !tabHits[t.id]} onclick={() => navClick(t.id)}>
                <Icon name={t.icon} />{t.label}
              </button>
            {/if}
          {/each}
        </div>
        <div class="m-foot">
          <a href="https://github.com/corecommit" aria-label="GitHub" onclick={(e) => { e.preventDefault(); openUrl("https://github.com/corecommit").catch(() => window.open("https://github.com/corecommit", "_blank")); }}><Icon name="GitHub" /></a>
          <button type="button" class="version-btn" onclick={onVersionClick}>v1.0.0</button>
        </div>
      </aside>

      <section class="m-main">
        <h2 class="m-title" id="m-title">{TABS.find((t) => t.id === tab)?.title}</h2>
        <button class="m-close" aria-label="Close settings" onclick={close}>
          <Icon name="X" />
        </button>

        {#if s}
          <!-- All five panels stay in the DOM; the active one gets .on,
               exactly like settings.html, so search can hide rows per tab. -->
          <div class="panel-body" class:on={tab === "general"} data-panel="general">
            <div class="s-row" data-q="game resolution window size on launch fullscreen windowed" hidden={!rowVisible("game resolution window size on launch fullscreen windowed")}>
              <span>
                <span class="s-lbl">Game Resolution</span>
                <span class="s-sub">Window size on launch</span>
              </span>
              <div class="seg">
                <button aria-pressed={s.resolution === "windowed"} onclick={() => set({ resolution: "windowed" })}>Windowed</button>
                <button aria-pressed={s.resolution === "fullscreen"} onclick={() => set({ resolution: "fullscreen" })}>Full Screen</button>
              </div>
            </div>

            <div class="s-row" data-q="maximum ram memory cap for the game process" hidden={!rowVisible("maximum ram memory cap for the game process")}>
              <span>
                <span class="s-lbl">Maximum RAM</span>
                <span class="s-sub">Memory cap for the game process</span>
              </span>
              <div class="slider">
                <output style={`left:${outLeft(pctOf(s.maxRam, 1, 16))}`}>{s.maxRam.toFixed(1)}GB</output>
                <input
                  type="range"
                  min="1" max="16" step="0.5"
                  value={s.maxRam}
                  aria-label="Maximum RAM"
                  style={`--p:${pctOf(s.maxRam, 1, 16)}%`}
                  oninput={(e) => set({ maxRam: parseFloat(e.target.value) })}
                />
              </div>
            </div>

            <div class="s-row" data-q="minimum ram memory allocated at launch" hidden={!rowVisible("minimum ram memory allocated at launch")}>
              <span>
                <span class="s-lbl">Minimum RAM</span>
                <span class="s-sub">Memory allocated at launch</span>
              </span>
              <div class="slider">
                <output style={`left:${outLeft(pctOf(s.minRam, 0.5, 8))}`}>{s.minRam.toFixed(1)}GB</output>
                <input
                  type="range"
                  min="0.5" max="8" step="0.5"
                  value={s.minRam}
                  aria-label="Minimum RAM"
                  style={`--p:${pctOf(s.minRam, 0.5, 8)}%`}
                  oninput={(e) => set({ minRam: parseFloat(e.target.value) })}
                />
              </div>
            </div>

            <label class="s-row" data-q="auto-update launcher download launcher updates automatically" hidden={!rowVisible("auto-update launcher download launcher updates automatically")}>
              <span>
                <span class="s-lbl">Auto-update launcher</span>
                <span class="s-sub">Download launcher updates automatically</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.autoUpdateLauncher} onchange={(e) => set({ autoUpdateLauncher: e.target.checked })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>

            <label class="s-row" data-q="check for game updates notify when a new minecraft version is out" hidden={!rowVisible("check for game updates notify when a new minecraft version is out")}>
              <span>
                <span class="s-lbl">Check for game updates</span>
                <span class="s-sub">Notify when a new Minecraft version is out</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.checkGameUpdates} onchange={(e) => set({ checkGameUpdates: e.target.checked })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>
          </div>

          <div class="panel-body" class:on={tab === "java"} data-panel="java">
            <div class="s-row" data-q="java runtime select the jvm used to launch the game" hidden={!rowVisible("java runtime select the jvm used to launch the game")}>
              <span>
                <span class="s-lbl">Java runtime</span>
                <span class="s-sub">Select the JVM used to launch the game</span>
              </span>
              <div class="dd">
                <button aria-haspopup="listbox" aria-expanded={javaMenu === "java"} onclick={() => (javaMenu = javaMenu === "java" ? null : "java")}>
                  <span>{s.java}</span><Icon name="ChevDown" />
                </button>
                {#if javaMenu === "java"}
                  <ul>
                    {#each javaOptions as jo (jo)}
                      <li><button type="button" aria-pressed={jo === s.java} onclick={() => { set({ java: jo }); javaMenu = null; }}>{jo}</button></li>
                    {/each}
                  </ul>
                {/if}
              </div>
            </div>

            <div class="s-row" data-q="jvm arguments extra flags passed to the jvm" hidden={!rowVisible("jvm arguments extra flags passed to the jvm")}>
              <span>
                <span class="s-lbl">JVM arguments</span>
                <span class="s-sub">Extra flags passed to the JVM</span>
              </span>
              <input class="txt" placeholder="-XX:+UseG1GC -Xss1M" spellcheck="false" aria-label="JVM arguments" value={s.jvmArgs} onchange={(e) => set({ jvmArgs: e.target.value })} />
            </div>
          </div>

          <div class="panel-body" class:on={tab === "mods"} data-panel="mods">
            <div class="s-row" data-q="mod installer select the mod installer to download mods from" hidden={!rowVisible("mod installer select the mod installer to download mods from")}>
              <span>
                <span class="s-lbl">Mod Installer</span>
                <span class="s-sub">Select the Mod Installer to download mods from</span>
              </span>
              <div class="dd">
                <button class="big" aria-haspopup="listbox" aria-expanded={javaMenu === "installer"} onclick={() => (javaMenu = javaMenu === "installer" ? null : "installer")}>
                  <span>{s.installer}</span><Icon name="ChevDown" />
                </button>
                {#if javaMenu === "installer"}
                  <ul>
                    {#each ["Modrinth", "CurseForge"] as i (i)}
                      <li><button type="button" aria-pressed={i === s.installer} onclick={() => { set({ installer: i }); javaMenu = null; }}>{i}</button></li>
                    {/each}
                  </ul>
                {/if}
              </div>
            </div>

            <div class="s-row" data-q="modrinth api key token pat personal access token authentication" hidden={!rowVisible("modrinth api key token pat personal access token authentication")}>
              <span>
                <span class="s-lbl">Modrinth API key</span>
                <span class="s-sub">Optional PAT from <a href="https://modrinth.com/settings/account">Modrinth settings</a> — only sent to api.modrinth.com</span>
              </span>
              <input class="txt" type="password" placeholder="mrp_… (optional)" spellcheck="false" autocomplete="off" aria-label="Modrinth API key" value={s.modrinthApiKey ?? ""} onchange={(e) => set({ modrinthApiKey: e.target.value })} />
            </div>

            {#each [
              { k: "compat", lbl: "Compatibility checking", sub: "Warn before launching if mod conflicts are detected", q: "compatibility checking warn before launching if mod conflicts are detected" },
              { k: "deps", lbl: "Check missing dependencies", sub: "Detect and offer to install required mod dependencies", q: "check missing dependencies detect and offer to install required mod dependencies" },
              { k: "blockConflict", lbl: "Block launch on conflict", sub: "Prevent launch when a hard conflict is found", q: "block launch on conflict prevent when a hard conflict is found" },
              { k: "autoUpdateMods", lbl: "Auto-update all mods", sub: "Automatically download and apply mod updates on launch", q: "auto-update all mods automatically download and apply mod updates on launch" },
            ] as row (row.k)}
              <label class="s-row" data-q={row.q} hidden={!rowVisible(row.q)}>
                <span>
                  <span class="s-lbl">{row.lbl}</span>
                  <span class="s-sub">{row.sub}</span>
                </span>
                <span class="chk">
                  <input type="checkbox" checked={s[row.k]} onchange={(e) => set({ [row.k]: e.target.checked })} />
                  <i><Icon name="Check" /></i>
                </span>
              </label>
            {/each}
          </div>

          <div class="panel-body" class:on={tab === "folders"} data-panel="folders">
            <div class="s-row path" data-q="crest game folder .crest root directory folder" hidden={!rowVisible("crest game folder .crest root directory folder")}>
              <div>
                <span class="s-lbl">Crest game folder</span>
                <span class="s-sub">.Crest root directory</span>
                <div class="field">
                  <input aria-label="Crest game folder" spellcheck="false" value={resolveFolder(s.gameDir)} onchange={(e) => set({ gameDir: e.target.value })} />
                  <button type="button" onclick={() => browse(s.gameDir)}>Browse</button>
                </div>
              </div>
            </div>
            <div class="s-row path" data-q="screenshots folder" hidden={!rowVisible("screenshots folder")}>
              <div>
                <span class="s-lbl">Screenshots folder</span>
                <div class="field">
                  <input aria-label="Screenshots folder" spellcheck="false" value={resolveFolder(s.shotsDir)} onchange={(e) => set({ shotsDir: e.target.value })} />
                  <button type="button" onclick={() => browse(s.shotsDir)}>Browse</button>
                </div>
              </div>
            </div>
            <div class="s-row path" data-q="saves folder" hidden={!rowVisible("saves folder")}>
              <div>
                <span class="s-lbl">Saves folder</span>
                <div class="field">
                  <input aria-label="Saves folder" spellcheck="false" value={resolveFolder(s.savesDir)} onchange={(e) => set({ savesDir: e.target.value })} />
                  <button type="button" onclick={() => browse(s.savesDir)}>Browse</button>
                </div>
              </div>
            </div>
            <div style="flex:1"></div>
            <div class="m-actions" hidden={!rowVisible("screenshots folder saves crest game folder")}>
              <button class="danger" type="button" onclick={clearCache}>Clear Cache</button>
              <button type="button" onclick={reset}>Reset to defaults</button>
              <button type="button" onclick={openLogs}>Open logs folder</button>
            </div>
          </div>

          <div class="panel-body" class:on={tab === "privacy"} data-panel="privacy">
            <label class="s-row" data-q="enable analytics send anonymous crash reports" hidden={!rowVisible("enable analytics send anonymous crash reports")}>
              <span>
                <span class="s-lbl">Enable analytics</span>
                <span class="s-sub">Send anonymous crash reports</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.analytics} onchange={(e) => set({ analytics: e.target.checked })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>
            <label class="s-row" data-q="discord rich presence show game activity in discord" hidden={!rowVisible("discord rich presence show game activity in discord")}>
              <span>
                <span class="s-lbl">Discord rich presence</span>
                <span class="s-sub">Show game activity in Discord</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.discord} onchange={(e) => set({ discord: e.target.checked })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>
          </div>

          {#if debugUnlocked}
            <div class="panel-body" class:on={tab === "debug"} data-panel="debug">
              <label class="s-row" data-q="require microsoft account offline debug guest sign in" hidden={!rowVisible("require microsoft account offline debug guest sign in")}>
                <span>
                  <span class="s-lbl">Require Microsoft account for offline</span>
                  <span class="s-sub">Block offline accounts and Guest launches until a Microsoft account is signed in</span>
                </span>
                <span class="chk">
                  <input type="checkbox" checked={s.requireMsForOffline} onchange={toggleRequireMs} />
                  <i><Icon name="Check" /></i>
                </span>
              </label>
            </div>
          {/if}
        {:else}
          <div class="panel-body on">
            <div class="sk-settings" aria-hidden="true">
              <span class="sk-line" style="width: 38%"></span>
              <span class="sk-line" style="width: 76%"></span>
              <span class="sk-line" style="width: 64%"></span>
              <span class="sk-line" style="width: 82%"></span>
              <span class="sk-line" style="width: 58%"></span>
            </div>
            <span class="sr-only" role="status">Loading settings…</span>
          </div>
        {/if}

        {#if noMatch}
          <div class="no-match">No settings match your search.</div>
        {/if}
      </section>
    </div>
  </div>
{/if}

<style>
  :global(:root) { --side: #141414; --field: #111111; --seg: #111111; --track: #222222; }

  .modal-root {
    position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; padding-top: 10px;
    animation: settings-fade-in .14s ease-out backwards;
  }
  .backdrop { position: absolute; inset: 0; background: rgba(0, 0, 0, .55); cursor: default; }
  @keyframes settings-fade-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .modal {
    position: relative;
    width: min(940px, calc(100vw - 40px)); height: min(650px, calc(100vh - 40px));
    display: grid; grid-template-columns: 296px 1fr; overflow: hidden;
    background: var(--panel); border-radius: 10px; box-shadow: 0 20px 60px rgba(0,0,0,.55);
    animation: settings-modal-in .16s ease-out backwards;
  }
  @keyframes settings-modal-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .m-side { background: var(--side); display: flex; flex-direction: column; padding: 14px 13px 18px; min-height: 0; }
  .m-search {
    display: flex; align-items: center; gap: 13px; height: 49px; padding: 0 16px; margin-bottom: 18px;
    background: var(--track); border-radius: 8px; color: var(--text-mute);
  }
  .m-search :global(svg) { width: 22px; height: 22px; flex: none; }
  .m-search input { flex: 1; min-width: 0; background: none; border: 0; outline: 0; font: 500 20px var(--font-ui); color: var(--text); }
  .m-search input::placeholder { color: var(--text-mute); }
  .m-search:focus-within { box-shadow: 0 0 0 2px var(--accent); }
  .m-nav { display: flex; flex-direction: column; gap: 8px; flex: 1; }
  .m-nav button {
    display: flex; align-items: center; gap: 14px; height: 49px; padding: 0 13px; border-radius: 6px;
    font: 500 22px var(--font-ui); color: #999; text-align: left;
    transition: background .15s, color .15s, transform .15s, opacity .15s;
  }
  .m-nav button :global(svg) { width: 29px; height: 29px; flex: none; }
  .m-nav button:hover { color: var(--text); transform: translateX(2px); }
  .m-nav button[aria-pressed="true"] { background: var(--track); color: var(--text); }
  .m-nav button.dim { opacity: .35; }
  .m-foot { display: flex; align-items: center; justify-content: space-between; padding: 0 10px 0 8px; color: #797979; font: 500 20px var(--font-ui); }
  .m-foot a { color: var(--text); display: block; }
  .m-foot :global(svg) { width: 36px; height: 36px; }
  .m-foot .version-btn { padding: 2px 6px; border-radius: 6px; color: inherit; font: inherit; transition: color .15s, background .15s; }
  .m-foot .version-btn:hover { color: var(--text); background: var(--track); }

  .m-main { position: relative; display: flex; flex-direction: column; min-height: 0; padding: 18px 23px 21px 23px; }
  .m-title { font: 600 29px var(--font-ui); line-height: 1.3; margin: 0 0 16px; }
  .m-close { position: absolute; top: 18px; right: 21px; width: 34px; height: 34px; display: grid; place-items: center; color: var(--text); border-radius: 6px; transition: background .15s, color .15s; }
  .m-close:hover { background: var(--danger-soft); color: #f0b7b4; }
  .m-close :global(svg) { width: 23px; height: 23px; }

  .panel-body { flex: 1; min-height: 0; overflow-y: auto; scrollbar-width: none; display: none; flex-direction: column; gap: 20px; }
  .panel-body.on { display: flex; animation: settings-panel-in .14s ease-out backwards; }
  @keyframes settings-panel-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .sk-settings { display: flex; flex-direction: column; gap: 18px; padding-top: 8px; }
  .s-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 21px; min-height: 47px; }
  .s-row[hidden] { display: none; }
  .s-lbl { font: 600 25px var(--font-ui); line-height: 1.1; color: var(--text); }
  .s-sub { display: block; margin-top: 1px; font: 400 13px var(--font-ui); color: #797979; line-height: 1.2; }

  .seg { display: flex; gap: 5px; padding: 5px; background: var(--seg); border-radius: 8px; }
  .seg button { height: 36px; padding: 0 16px; border-radius: 6px; font: 600 16px var(--font-ui); color: var(--text); transition: background .15s, transform .15s; }
  .seg button:not([aria-pressed="true"]):hover { transform: translateY(-1px); }
  .seg button[aria-pressed="true"] { background: var(--accent); }

  .chk { position: relative; width: 26px; height: 26px; flex: none; }
  .chk input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .chk i { position: absolute; inset: 0; border-radius: 5px; border: 2px solid var(--accent); background: transparent; display: grid; place-items: center; pointer-events: none; transition: background .14s, transform .14s; }
  .chk i :global(svg) { width: 17px; height: 17px; color: #fff; opacity: 0; transform: scale(.65); transition: opacity .12s, transform .12s; }
  .chk input:checked + i { background: var(--accent); }
  .chk input:checked + i :global(svg) { opacity: 1; transform: none; }
  .chk:hover i { transform: scale(1.06); }
  .chk input:focus-visible + i { outline: 2px solid #fff; outline-offset: 2px; }

  .slider { position: relative; width: 299px; padding-top: 21px; }
  .slider output { position: absolute; top: 0; transform: translateX(-50%); font: 600 14px var(--font-ui); color: var(--text); white-space: nowrap; }
  .slider input[type="range"] {
    -webkit-appearance: none; appearance: none; width: 100%; height: 6px; border-radius: 3px; outline: 0; cursor: pointer;
    background: linear-gradient(to right, var(--accent) var(--p, 50%), var(--track) var(--p, 50%));
  }
  .slider input[type="range"]::-webkit-slider-thumb { -webkit-appearance: none; width: 16px; height: 16px; border-radius: 50%; background: #fff; border: 0; transition: transform .12s; }
  .slider input[type="range"]:hover::-webkit-slider-thumb { transform: scale(1.15); }
  .slider input[type="range"]::-moz-range-thumb { width: 16px; height: 16px; border-radius: 50%; background: #fff; border: 0; transition: transform .12s; }
  .slider input[type="range"]:hover::-moz-range-thumb { transform: scale(1.15); }
  .slider input[type="range"]:focus-visible { box-shadow: 0 0 0 3px rgba(249,149,1,.5); }

  .dd { position: relative; }
  .dd > button { display: flex; align-items: center; gap: 13px; height: 47px; padding: 0 16px; background: var(--field); border-radius: 8px; font: 600 16px var(--font-ui); color: var(--text); white-space: nowrap; transition: background .15s, transform .15s; }
  .dd > button.big { font-size: 29px; padding: 0 16px 0 29px; height: 49px; gap: 16px; }
  .dd > button:hover { background: #181818; transform: translateY(-1px); }
  .dd > button :global(svg) { width: 13px; height: 13px; color: #909090; transition: transform .18s ease-out; }
  .dd > button[aria-expanded="true"] :global(svg) { transform: rotate(180deg); }
  .dd ul { position: absolute; right: 0; top: calc(100% + 4px); z-index: 3; min-width: 100%; list-style: none; padding: 5px; background: #181818; border: 1px solid #222; border-radius: 8px; box-shadow: 0 10px 30px rgba(0,0,0,.6); animation: settings-menu-in .14s ease-out; }
  @keyframes settings-menu-in {
    from { opacity: 0; transform: translateY(-4px) scale(.98); }
    to   { opacity: 1; transform: none; }
  }
  .dd ul button { display: block; width: 100%; text-align: left; padding: 9px 13px; border-radius: 5px; font: 500 17px var(--font-ui); color: #a7a7a7; cursor: pointer; white-space: nowrap; }
  .dd ul button:hover, .dd ul button[aria-pressed="true"] { background: #222; color: var(--text); }

  .txt { width: 299px; height: 47px; padding: 0 16px; background: var(--field); border: 0; border-radius: 8px; outline: 0; font: 500 17px var(--font-ui); color: var(--text); }
  .txt::placeholder { color: #454545; }
  .txt:focus { box-shadow: 0 0 0 2px var(--accent); }

  .path { display: block; }
  .path .s-lbl { font-size: 22px; }
  .path .field { display: flex; align-items: center; margin-top: 10px; height: 36px; background: var(--field); border-radius: 6px; }
  .path .field input { flex: 1; min-width: 0; height: 100%; padding: 0 13px; background: none; border: 0; outline: 0; font: 400 16px var(--font-ui); color: #999; }
  .path .field button { height: 100%; padding: 0 16px; font: 500 16px var(--font-ui); color: var(--text); border-radius: 0 6px 6px 0; transition: background .15s, transform .15s; }
  .path .field button:hover { background: #1c1c1c; transform: translateY(-1px); }

  .m-actions { display: flex; justify-content: flex-end; gap: 10px; padding-top: 13px; }
  .m-actions button { height: 39px; padding: 0 16px; background: var(--field); border-radius: 6px; font: 500 17px var(--font-ui); color: var(--text); transition: background .15s, transform .15s; }
  .m-actions button:hover { background: #1c1c1c; transform: translateY(-1px); }
  .m-actions .danger { background: transparent; color: var(--danger); box-shadow: inset 0 0 0 1px var(--danger); }
  .m-actions .danger:hover { background: var(--danger-soft); }
  .no-match { padding: 31px 0; color: var(--text-mute); font: 500 18px var(--font-ui); }

  /* Responsive: the modal shrinks (sidebar, type, controls) with the
     window instead of staying at the 940x650 design size and squeezing
     its content. Layout px here already include the webview zoom
     (0.9x at the 1180px window minimum -> ~1310px), hence the thresholds. */
  @media (max-width: 1600px) {
    .modal { width: min(880px, calc(100vw - 40px)); height: min(610px, calc(100vh - 40px)); grid-template-columns: 262px 1fr; }
    .m-search { height: 45px; }
    .m-search input { font-size: 18px; }
    .m-nav button { height: 45px; font-size: 20px; }
    .m-nav button :global(svg) { width: 26px; height: 26px; }
    .m-title { font-size: 26px; }
    .s-lbl { font-size: 22px; }
    .slider { width: 262px; }
    .txt { width: 262px; }
    .dd > button.big { font-size: 25px; }
    .panel-body { gap: 16px; }
  }
  @media (max-width: 1400px) {
    .modal-root { padding-top: 0; }
    .modal { width: min(800px, calc(100vw - 32px)); height: min(565px, calc(100vh - 32px)); grid-template-columns: 224px 1fr; }
    .m-side { padding: 11px 10px 14px; }
    .m-search { height: 41px; margin-bottom: 13px; padding: 0 13px; gap: 10px; }
    .m-search :global(svg) { width: 19px; height: 19px; }
    .m-search input { font-size: 16px; }
    .m-nav { gap: 6px; }
    .m-nav button { height: 41px; padding: 0 11px; gap: 11px; font-size: 18px; }
    .m-nav button :global(svg) { width: 24px; height: 24px; }
    .m-foot { font-size: 17px; }
    .m-foot :global(svg) { width: 30px; height: 30px; }
    .m-main { padding: 14px 18px 16px; }
    .m-title { font-size: 23px; margin-bottom: 12px; }
    .m-close { top: 14px; right: 16px; width: 30px; height: 30px; }
    .m-close :global(svg) { width: 20px; height: 20px; }
    .panel-body { gap: 14px; }
    .s-row { min-height: 42px; gap: 16px; }
    .s-lbl { font-size: 20px; }
    .s-sub { font-size: 12px; }
    .seg button { height: 33px; padding: 0 13px; font-size: 15px; }
    .chk { width: 23px; height: 23px; }
    .slider { width: 225px; }
    .slider output { font-size: 12px; }
    .txt { width: 225px; height: 42px; font-size: 15px; }
    .dd > button { height: 42px; font-size: 15px; }
    .dd > button.big { height: 44px; font-size: 22px; }
    .dd ul button { padding: 7px 11px; font-size: 15px; }
    .path .s-lbl { font-size: 19px; }
    .path .field { height: 33px; margin-top: 8px; }
    .path .field input { font-size: 14px; }
    .path .field button { padding: 0 13px; font-size: 14px; }
    .m-actions button { height: 35px; font-size: 15px; }
    .no-match { font-size: 16px; }
  }
  @media (max-height: 820px) {
    .modal { height: min(560px, calc(100vh - 32px)); }
    .m-title { margin-bottom: 12px; }
  }
</style>
