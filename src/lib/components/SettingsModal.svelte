<script>
  import Icon from "./Icon.svelte";
  import { version } from "../../../package.json";
  import * as api from "../api.js";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { settings, refreshSettings, patchSettings, toast, launchState, updateState } from "../stores.js";

  let { open = $bindable(false) } = $props();

  const TABS = [
    { id: "general", label: "General", icon: "General", title: "General Settings", q: "game resolution window size on launch fullscreen windowed maximum ram memory cap for the game process minimum allocated auto-update launcher download automatically check for game updates notify when a new minecraft version is out" },
    { id: "java", label: "Java & Runtime", icon: "Java", title: "Java & Runtime Settings", q: "java runtime select the jvm used to launch the game jvm arguments extra flags passed to the jvm" },
    { id: "mods", label: "Mods & Loaders", icon: "Mods", title: "Mods & Loaders Settings", q: "mods modrinth compatibility checking warn before launching if conflicts are detected check missing dependencies detect and offer to install required block launch on conflict prevent when a hard is found auto-update all mods automatically and apply on" },
    { id: "folders", label: "Folders", icon: "Folders", title: "Folders Settings", q: "crest game folder .crest root directory screenshots saves" },
    { id: "privacy", label: "Privacy", icon: "Privacy", title: "Privacy Settings", q: "share anonymous usage count active users discord rich presence show game activity in crest badge" },
  ];
  let tab = $state("general");
  let q = $state("");

  // Java dropdown options: the four labels from settings.html; the detected
  // list is used to pick the "Auto Detect (JAVA n)" default label.
  const JAVA_OPTIONS = ["Auto Detect (JAVA 21)", "Java 17", "Java 21", "Java 8"];
  let javaOptions = $state(JAVA_OPTIONS);
  let javaMenu = $state(null); // whether the Java dropdown is open

  // RAM slider ranges sized from this machine's installed memory
  // (defaults 16/8 GB until detection reports back).
  let ramMaxLimit = $state(16);
  let ramMinLimit = $state(8);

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
      api
        .systemMemory()
        .then((m) => {
          const total = m?.totalGb || 0;
          if (total > 0) {
            ramMaxLimit = Math.max(2, Math.floor(total * 2) / 2);
            ramMinLimit = Math.max(1, Math.floor(ramMaxLimit / 2));
            // Clamp a saved allocation that exceeds the real RAM.
            if (s?.maxRam > ramMaxLimit) set({ maxRam: ramMaxLimit });
          }
        })
        .catch(() => {});
    }
  });

  const s = $derived($settings);

  // RAM guidance: more is NOT better (longer GC pauses).
  // ramMaxLimit tracks total system RAM (see detection effect above).
  const ramRecommended = $derived(ramMaxLimit >= 24 ? 6 : ramMaxLimit >= 12 ? 4 : 3);

  // ---------- launcher update check ----------
  let checkingUpdate = $state(false);
  let applyingUpdate = $state(false);
  let updateMsg = $state("");
  let availUpdate = $state(null);
  async function checkUpdatesNow() {
    checkingUpdate = true;
    updateMsg = "";
    try {
      const info = await api.checkForUpdate();
      availUpdate = info?.available ? info : null;
      updateMsg = info?.available
        ? `Crest Launcher ${info.latest} is available (you have ${info.current}).`
        : `You're up to date (${info.current}).`;
    } catch (e) {
      availUpdate = null;
      const m = e?.message || String(e);
      // Backend rate-limit errors already read like a sentence;
      // don't wrap them in the generic technical prefix.
      updateMsg = /rate limit/i.test(m) ? `${m}.` : `Couldn't check for updates (${m}).`;
    } finally {
      checkingUpdate = false;
    }
  }
  async function applyFromSettings() {
    applyingUpdate = true;
    updateMsg = "Downloading update…";
    try {
      updateMsg = await api.applyUpdate();
      availUpdate = null;
    } catch (e) {
      const m = e?.message || String(e);
      updateMsg =
        m === "GAME_RUNNING_DEFERRED"
          ? "Game is running — the update will install automatically after you close it."
          : `Update failed: ${m}`;
    } finally {
      applyingUpdate = false;
      updateState.set({ active: false, phase: "", value: 0 });
    }
  }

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
      // switch to the first tab with hits
      const first = TABS.find((t) => t.q.includes(trimmed));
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
            <button aria-pressed={t.id === tab} class:dim={qq && !tabHits[t.id]} onclick={() => navClick(t.id)}>
              <Icon name={t.icon} />{t.label}
            </button>
          {/each}
        </div>
        <div class="m-foot">
          <div class="m-foot-links">
            <a href="https://github.com/CrestLauncher/launcher" aria-label="GitHub" title="GitHub" onclick={(e) => { e.preventDefault(); openUrl("https://github.com/CrestLauncher/launcher").catch(() => window.open("https://github.com/CrestLauncher/launcher", "_blank")); }}><Icon name="GitHub" /></a>
            <a href="https://discord.gg/dwFCQucaAD" aria-label="Discord" title="Discord" onclick={(e) => { e.preventDefault(); openUrl("https://discord.gg/dwFCQucaAD").catch(() => window.open("https://discord.gg/dwFCQucaAD", "_blank")); }}><Icon name="Discord" /></a>
          </div>
          <span class="m-version">v{version}</span>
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
                <output style={`left:${outLeft(pctOf(s.maxRam, 1, ramMaxLimit))}`}>{s.maxRam.toFixed(1)}GB</output>
                <input
                  type="range"
                  min="1" max={ramMaxLimit} step="0.5"
                  value={s.maxRam}
                  aria-label="Maximum RAM"
                  style={`--p:${pctOf(s.maxRam, 1, ramMaxLimit)}%`}
                  oninput={(e) => set({ maxRam: parseFloat(e.target.value) })}
                />
                <div class="ram-hint">Recommended: about {ramRecommended} GB — allocating more usually causes stutter, not less.</div>
              </div>
            </div>

            <div class="s-row" data-q="minimum ram memory allocated at launch" hidden={!rowVisible("minimum ram memory allocated at launch")}>
              <span>
                <span class="s-lbl">Minimum RAM</span>
                <span class="s-sub">Memory allocated at launch</span>
              </span>
              <div class="slider">
                <output style={`left:${outLeft(pctOf(s.minRam, 0.5, ramMinLimit))}`}>{s.minRam.toFixed(1)}GB</output>
                <input
                  type="range"
                  min="0.5" max={ramMinLimit} step="0.5"
                  value={s.minRam}
                  aria-label="Minimum RAM"
                  style={`--p:${pctOf(s.minRam, 0.5, ramMinLimit)}%`}
                  oninput={(e) => set({ minRam: parseFloat(e.target.value) })}
                />
              </div>
            </div>

            <label class="s-row" data-q="auto-update launcher download launcher updates automatically" hidden={!rowVisible("auto-update launcher download launcher updates automatically")}>
              <span>
                <span class="s-lbl">Auto-update launcher</span>
                <span class="s-sub">Install updates automatically when you're not playing</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.autoUpdateLauncher} onchange={(e) => set({ autoUpdateLauncher: e.target.checked })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>

            <div class="s-row" data-q="check for updates now manual launcher update check" hidden={!rowVisible("check for updates now manual launcher update")}>
              <span>
                <span class="s-lbl">Launcher updates</span>
                <span class="s-sub">Check GitHub for the newest Crest Launcher release</span>
              </span>
              <span class="upd-btns">
                {#if availUpdate}<button type="button" class="upd-go" onclick={applyFromSettings} disabled={applyingUpdate || $launchState === "running" || $launchState === "loading" || $launchState === "working"}>{applyingUpdate ? "Updating…" : $launchState === "running" || $launchState === "loading" || $launchState === "working" ? "Close the game to update" : "Update now"}</button>{/if}
                <button type="button" onclick={checkUpdatesNow} disabled={checkingUpdate}>{checkingUpdate ? "Checking…" : "Check now"}</button>
              </span>
            </div>
            {#if updateMsg}<div class="upd-msg" role="status">{updateMsg}</div>{/if}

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

            <label class="s-row" data-q="discrete gpu dedicated graphics hybrid laptop" hidden={!rowVisible("discrete gpu dedicated graphics")}>
              <span>
                <span class="s-lbl">Force discrete GPU</span>
                <span class="s-sub">Hybrid laptops: launch the game on the dedicated GPU (Linux PRIME offload)</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.discreteGpu} onchange={(e) => set({ discreteGpu: e.target.checked })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>
          </div>

          <div class="panel-body" class:on={tab === "mods"} data-panel="mods">
            {#each [
              { k: "compat", lbl: "Compatibility checking", sub: "Warn before launching if mod conflicts are detected", q: "compatibility checking warn before launching if mod conflicts are detected" },
              { k: "deps", lbl: "Check missing dependencies", sub: "Detect and offer to install required mod dependencies", q: "check missing dependencies detect and offer to install required mod dependencies" },
              { k: "blockConflict", lbl: "Block launch on conflict", sub: "Prevent launch when a hard conflict is found", q: "block launch on conflict prevent when a hard conflict is found" },
              { k: "autoUpdateMods", lbl: "Auto-update all mods", sub: "Automatically download and apply mod updates on launch", q: "auto-update all mods automatically download and apply mod updates on launch" },
              { k: "performancePreset", lbl: "Auto-install performance preset", sub: "Install Sodium and performance mods automatically on first launch of a version", q: "performance preset auto install performance mods sodium bundle first launch" },
              { k: "essentialsPreset", lbl: "Auto-install essentials preset", sub: "Install AppleSkin, Jade, Xaero and Mod Menu mods automatically on launch (Crest profiles)", q: "essentials preset auto install appleskin jade xaero mod menu modmenu mods" },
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
            <div class="s-row path" data-q="mods folder" hidden={!rowVisible("mods folder")}>
              <div>
                <span class="s-lbl">Mods folder</span>
                <div class="field">
                  <input aria-label="Mods folder" spellcheck="false" value={resolveFolder(s.modsDir)} onchange={(e) => set({ modsDir: e.target.value })} />
                  <button type="button" onclick={() => browse(s.modsDir)}>Browse</button>
                </div>
              </div>
            </div>
            <div style="flex:1"></div>
            <div class="m-actions" hidden={!rowVisible("screenshots folder saves mods crest game folder")}>
              <button class="danger" type="button" onclick={clearCache}>Clear Cache</button>
              <button type="button" onclick={reset}>Reset to defaults</button>
              <button type="button" onclick={openLogs}>Open logs folder</button>
            </div>
          </div>

          <div class="panel-body" class:on={tab === "privacy"} data-panel="privacy">
            <label class="s-row" data-q="share anonymous usage count active users" hidden={!rowVisible("share anonymous usage count active users")}>
              <span>
                <span class="s-lbl">Anonymous usage count</span>
                <span class="s-sub">Send a random anonymous ID so the developer can count active users</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.analytics} onchange={(e) => set({ analytics: e.target.checked, analyticsConsentAsked: true })} />
                <i><Icon name="Check" /></i>
              </span>
            </label>
            <label class="s-row" data-q="crest badge show other players" hidden={!rowVisible("crest badge show other players")}>
              <span>
                <span class="s-lbl">Crest badge</span>
                <span class="s-sub">Publish your username so other players see your badge</span>
              </span>
              <span class="chk">
                <input type="checkbox" checked={s.badge} onchange={(e) => set({ badge: e.target.checked, badgeConsentAsked: true })} />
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
  .m-nav { display: flex; flex-direction: column; gap: 8px; flex: 1; min-height: 0; overflow-y: auto; }
  .m-nav button {
    display: flex; align-items: center; gap: 14px; height: 49px; padding: 0 13px; border-radius: 6px;
    font: 500 22px var(--font-ui); color: #999; text-align: left;
    transition: background .15s, color .15s, transform .15s, opacity .15s;
  }
  .m-nav button :global(svg) { width: 29px; height: 29px; flex: none; }
  .m-nav button:hover { color: var(--text); }
  .m-nav button[aria-pressed="true"] { background: var(--track); color: var(--text); }
  .m-nav button.dim { opacity: .35; }
  .m-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 0 4px; }
  .m-foot-links { display: flex; align-items: center; gap: 4px; }
  .m-foot a { display: grid; place-items: center; width: 30px; height: 30px; border-radius: 6px; color: var(--text-dim); transition: color .15s, background .15s; }
  .m-foot a:hover { color: var(--text); background: var(--track); }
  .m-foot :global(svg) { width: 25px; height: 25px; }
  .m-version { color: var(--text-dim); font: 500 20px var(--font-ui); white-space: nowrap; user-select: text; }
  .upd-btns { display: flex; gap: 8px; flex: none; }
  .upd-btns button { height: 30px; padding: 0 12px; border-radius: 6px; border: 0; background: var(--btn); color: var(--text); font: 600 13px var(--font-ui); cursor: pointer; }
  .upd-btns button:hover { background: #2a2a2a; }
  .upd-btns button:disabled { opacity: .55; cursor: default; }
  .upd-btns .upd-go { background: var(--accent); color: #fff; }
  .upd-btns .upd-go:hover { background: var(--accent); filter: brightness(1.1); }
  .upd-msg { font: 500 12px var(--font-ui); color: var(--text-dim); padding: 0 2px 6px; }
  .ram-hint { font: 500 11px var(--font-ui); color: var(--text-dim); margin-top: 4px; max-width: 299px; }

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
  .seg button[aria-pressed="true"] { background: var(--accent); }

  .chk { position: relative; width: 26px; height: 26px; flex: none; }
  .chk input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .chk i { position: absolute; inset: 0; border-radius: 5px; border: 2px solid var(--accent); background: transparent; display: grid; place-items: center; pointer-events: none; transition: background .14s, transform .14s; }
  .chk i :global(svg) { width: 17px; height: 17px; color: #fff; opacity: 0; transform: scale(.65); transition: opacity .12s, transform .12s; }
  .chk input:checked + i { background: var(--accent); }
  .chk input:checked + i :global(svg) { opacity: 1; transform: none; }
  .chk input:focus-visible + i { outline: 2px solid #fff; outline-offset: 2px; }

  .slider { position: relative; width: 299px; padding-top: 21px; }
  .slider output { position: absolute; top: 0; transform: translateX(-50%); font: 600 14px var(--font-ui); color: var(--text); white-space: nowrap; }
  .slider input[type="range"] {
    -webkit-appearance: none; appearance: none; width: 100%; height: 6px; border-radius: 3px; outline: 0; cursor: pointer;
    background: linear-gradient(to right, var(--accent) var(--p, 50%), var(--track) var(--p, 50%));
  }
  .slider input[type="range"]::-webkit-slider-thumb { -webkit-appearance: none; width: 16px; height: 16px; border-radius: 50%; background: #fff; border: 0; transition: transform .12s; }
  .slider input[type="range"]::-moz-range-thumb { width: 16px; height: 16px; border-radius: 50%; background: #fff; border: 0; transition: transform .12s; }

  .dd { position: relative; }
  .dd > button { display: flex; align-items: center; gap: 13px; height: 47px; padding: 0 16px; background: var(--field); border-radius: 8px; font: 600 16px var(--font-ui); color: var(--text); white-space: nowrap; transition: background .15s, transform .15s; }
  .dd > button:hover { background: #181818; }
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

  .path { display: block; }
  .path .s-lbl { font-size: 22px; }
  .path .field { display: flex; align-items: center; margin-top: 10px; height: 36px; background: var(--field); border-radius: 6px; }
  .path .field input { flex: 1; min-width: 0; height: 100%; padding: 0 13px; background: none; border: 0; outline: 0; font: 400 16px var(--font-ui); color: #999; }
  .path .field button { height: 100%; padding: 0 16px; font: 500 16px var(--font-ui); color: var(--text); border-radius: 0 6px 6px 0; transition: background .15s, transform .15s; }
  .path .field button:hover { background: #1c1c1c; }

  .m-actions { display: flex; justify-content: flex-end; gap: 10px; padding-top: 13px; }
  .m-actions button { height: 39px; padding: 0 16px; background: var(--field); border-radius: 6px; font: 500 17px var(--font-ui); color: var(--text); transition: background .15s, transform .15s; }
  .m-actions button:hover { background: #1c1c1c; }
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
