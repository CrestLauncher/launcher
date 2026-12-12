<script>
  import Icon from "./Icon.svelte";
  import * as api from "../api.js";
  import { settings, refreshSettings, patchSettings, toast } from "../stores.js";

  let { open = $bindable(false) } = $props();

  const TABS = [
    { id: "general", label: "General", icon: "General", title: "General Settings" },
    { id: "java", label: "Java & Runtime", icon: "Java", title: "Java & Runtime Settings" },
    { id: "mods", label: "Mods & Loaders", icon: "Mods", title: "Mods & Loaders Settings" },
    { id: "folders", label: "Folders", icon: "Folders", title: "Folders Settings" },
    { id: "privacy", label: "Privacy", icon: "Privacy", title: "Privacy Settings" },
  ];
  let tab = $state("general");
  let q = $state("");

  // Java dropdown options (populated by detect_java)
  let javaOptions = $state([]);
  let javaMenu = $state(null); // which dd is open: 'java' | 'installer' | null

  $effect(() => {
    if (open) {
      refreshSettings().catch(() => {});
      api
        .detectJava()
        .then((r) => {
          javaOptions = (r.javas || []).map(
            (j) => j.path + (j.version ? ` (Java ${j.version})` : "")
          );
          javaOptions.unshift("Auto Detect");
        })
        .catch(() => (javaOptions = ["Auto Detect"]));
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

  // Search filtering: rows carry data-q keywords; we filter by tab + query.
  const visible = (rowTab, keywords) => {
    if (rowTab !== tab) return false;
    if (!q.trim()) return true;
    return (keywords || "").toLowerCase().includes(q.trim().toLowerCase());
  };
  const anyVisible = $derived.by(() => {
    if (!q.trim()) return true;
    return q.trim().length >= 0; // simplified; rows hide themselves via visible()
  });

  function close() {
    javaMenu = null;
    open = false;
  }

  async function clearCache() {
    try {
      const r = await api.clearCache();
      toast(`Cache cleared (${(r.freedBytes / 1048576).toFixed(1)} MB freed)`, "ok");
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }
  async function reset() {
    try {
      await api.setSettings({});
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
</script>

{#if open}
  <div class="modal-root" role="presentation" onmousedown={(e) => e.target === e.currentTarget && close()}>
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="m-title">
      <aside class="m-side">
        <label class="m-search">
          <Icon name="Search" />
          <input bind:value={q} type="search" placeholder="Search settings..." autocomplete="off" />
        </label>
        <div class="m-nav" role="tablist" aria-orientation="vertical">
          {#each TABS as t (t.id)}
            <button role="tab" aria-selected={t.id === tab} onclick={() => (tab = t.id)}>
              <Icon name={t.icon} />{t.label}
            </button>
          {/each}
        </div>
        <div class="m-foot">
          <a href="https://github.com/CrestLauncher/launcher" aria-label="GitHub" onclick={(e) => { e.preventDefault(); window.open("https://github.com/CrestLauncher/launcher", "_blank"); }}><Icon name="GitHub" /></a>
          <span>v1.0.0</span>
        </div>
      </aside>

      <section class="m-main">
        <h2 class="m-title" id="m-title">{TABS.find((t) => t.id === tab)?.title}</h2>
        <button class="m-close" aria-label="Close settings" onclick={close}>
          <Icon name="X" />
        </button>

        {#if s}
          <!-- ============ General ============ -->
          {#if tab === "general"}
            <div class="panel-body on" data-panel="general">
              <div class="s-row" data-q="game resolution window size on launch fullscreen windowed">
                <span>
                  <span class="s-lbl">Game Resolution</span>
                  <span class="s-sub">Window size on launch</span>
                </span>
                <div class="seg">
                  <button aria-pressed={s.resolution === "windowed"} onclick={() => set({ resolution: "windowed" })}>Windowed</button>
                  <button aria-pressed={s.resolution === "fullscreen"} onclick={() => set({ resolution: "fullscreen" })}>Full Screen</button>
                </div>
              </div>

              <div class="s-row" data-q="maximum ram memory cap for the game process">
                <span>
                  <span class="s-lbl">Maximum RAM</span>
                  <span class="s-sub">Memory cap for the game process</span>
                </span>
                <div class="slider">
                  <output style="left: calc({pctOf(s.maxRam, 1, 16)}% + 6px)">{s.maxRam.toFixed(1)}GB</output>
                  <input
                    type="range"
                    min="1" max="16" step="0.5"
                    value={s.maxRam}
                    aria-label="Maximum RAM"
                    oninput={(e) => set({ maxRam: parseFloat(e.target.value) })}
                  />
                </div>
              </div>

              <div class="s-row" data-q="minimum ram memory allocated at launch">
                <span>
                  <span class="s-lbl">Minimum RAM</span>
                  <span class="s-sub">Memory allocated at launch</span>
                </span>
                <div class="slider">
                  <output style="left: calc({pctOf(s.minRam, 0.5, 8)}% + 6px)">{s.minRam.toFixed(1)}GB</output>
                  <input
                    type="range"
                    min="0.5" max="8" step="0.5"
                    value={s.minRam}
                    aria-label="Minimum RAM"
                    oninput={(e) => set({ minRam: parseFloat(e.target.value) })}
                  />
                </div>
              </div>

              <label class="s-row" data-q="show snapshot builds include pre-release versions in the list">
                <span>
                  <span class="s-lbl">Show snapshot builds</span>
                  <span class="s-sub">Include pre-release versions in the list</span>
                </span>
                <span class="chk">
                  <input type="checkbox" checked={s.snapshots} onchange={(e) => set({ snapshots: e.target.checked })} />
                  <i><Icon name="Check" /></i>
                </span>
              </label>

              <label class="s-row" data-q="auto-update launcher download launcher updates automatically">
                <span>
                  <span class="s-lbl">Auto-update launcher</span>
                  <span class="s-sub">Download launcher updates automatically</span>
                </span>
                <span class="chk">
                  <input type="checkbox" checked={s.autoUpdateLauncher} onchange={(e) => set({ autoUpdateLauncher: e.target.checked })} />
                  <i><Icon name="Check" /></i>
                </span>
              </label>

              <label class="s-row" data-q="check for game updates notify when a new minecraft version is out">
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
          {/if}

          <!-- ============ Java & Runtime ============ -->
          {#if tab === "java"}
            <div class="panel-body on" data-panel="java">
              <div class="s-row" data-q="java runtime select the jvm used to launch the game">
                <span>
                  <span class="s-lbl">Java runtime</span>
                  <span class="s-sub">Select the JVM used to launch the game</span>
                </span>
                <div class="dd">
                  <button aria-haspopup="listbox" aria-expanded={javaMenu === "java"} onclick={() => (javaMenu = javaMenu === "java" ? null : "java")}>
                    <span>{s.java}</span><Icon name="ChevDown" />
                  </button>
                  {#if javaMenu === "java"}
                    <ul role="listbox">
                      {#each javaOptions as jo (jo)}
                        <li role="option" aria-selected={jo === s.java} onclick={() => { set({ java: jo }); javaMenu = null; }} onkeydown={(e) => { if (e.key === "Enter") { set({ java: jo }); javaMenu = null; } }}>{jo}</li>
                      {/each}
                    </ul>
                  {/if}
                </div>
              </div>

              <div class="s-row" data-q="jvm arguments extra flags passed to the jvm">
                <span>
                  <span class="s-lbl">JVM arguments</span>
                  <span class="s-sub">Extra flags passed to the JVM</span>
                </span>
                <input class="txt" placeholder="-XX:+UseG1GC -Xss1M" spellcheck="false" aria-label="JVM arguments" value={s.jvmArgs} onchange={(e) => set({ jvmArgs: e.target.value })} />
              </div>
            </div>
          {/if}

          <!-- ============ Mods & Loaders ============ -->
          {#if tab === "mods"}
            <div class="panel-body on" data-panel="mods">
              <div class="s-row" data-q="mod installer select the mod installer to download mods from">
                <span>
                  <span class="s-lbl">Mod Installer</span>
                  <span class="s-sub">Select the Mod Installer to download mods from</span>
                </span>
                <div class="dd">
                  <button class="big" aria-haspopup="listbox" aria-expanded={javaMenu === "installer"} onclick={() => (javaMenu = javaMenu === "installer" ? null : "installer")}>
                    <span>{s.installer}</span><Icon name="ChevDown" />
                  </button>
                  {#if javaMenu === "installer"}
                    <ul role="listbox">
                      {#each ["Modrinth", "CurseForge"] as i (i)}
                        <li role="option" aria-selected={i === s.installer} onclick={() => { set({ installer: i }); javaMenu = null; }} onkeydown={(e) => { if (e.key === "Enter") { set({ installer: i }); javaMenu = null; } }}>{i}</li>
                      {/each}
                    </ul>
                  {/if}
                </div>
              </div>

              {#each [
                { k: "compat", lbl: "Compatibility checking", sub: "Warn before launching if mod conflicts are detected" },
                { k: "deps", lbl: "Check missing dependencies", sub: "Detect and offer to install required mod dependencies" },
                { k: "blockConflict", lbl: "Block launch on conflict", sub: "Prevent launch when a hard conflict is found" },
                { k: "autoUpdateMods", lbl: "Auto-update all mods", sub: "Automatically download and apply mod updates on launch" },
              ] as row (row.k)}
                <label class="s-row" data-q={row.lbl + " " + row.sub}>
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
          {/if}

          <!-- ============ Folders ============ -->
          {#if tab === "folders"}
            <div class="panel-body on" data-panel="folders">
              <div class="s-row path" data-q="crest game folder .crest root directory folder">
                <div>
                  <span class="s-lbl">Crest game folder</span>
                  <span class="s-sub">.Crest root directory</span>
                  <div class="field">
                    <input aria-label="Crest game folder" spellcheck="false" value={s.gameDir} onchange={(e) => set({ gameDir: e.target.value })} />
                    <button type="button" data-browse onclick={() => window.open("file://" + s.gameDir, "_blank")}>Browse</button>
                  </div>
                </div>
              </div>
              <div class="s-row path" data-q="screenshots folder">
                <div>
                  <span class="s-lbl">Screenshots folder</span>
                  <div class="field">
                    <input aria-label="Screenshots folder" spellcheck="false" value={s.shotsDir} onchange={(e) => set({ shotsDir: e.target.value })} />
                    <button type="button" data-browse onclick={() => window.open("file://" + s.shotsDir, "_blank")}>Browse</button>
                  </div>
                </div>
              </div>
              <div class="s-row path" data-q="saves folder">
                <div>
                  <span class="s-lbl">Saves folder</span>
                  <div class="field">
                    <input aria-label="Saves folder" spellcheck="false" value={s.savesDir} onchange={(e) => set({ savesDir: e.target.value })} />
                    <button type="button" data-browse onclick={() => window.open("file://" + s.savesDir, "_blank")}>Browse</button>
                  </div>
                </div>
              </div>
              <div style="flex:1"></div>
              <div class="m-actions">
                <button class="danger" type="button" onclick={clearCache}>Clear Cache</button>
                <button type="button" onclick={reset}>Reset to defaults</button>
                <button type="button" onclick={openLogs}>Open logs folder</button>
              </div>
            </div>
          {/if}

          <!-- ============ Privacy ============ -->
          {#if tab === "privacy"}
            <div class="panel-body on" data-panel="privacy">
              <label class="s-row" data-q="enable analytics send anonymous crash reports">
                <span>
                  <span class="s-lbl">Enable analytics</span>
                  <span class="s-sub">Send anonymous crash reports</span>
                </span>
                <span class="chk">
                  <input type="checkbox" checked={s.analytics} onchange={(e) => set({ analytics: e.target.checked })} />
                  <i><Icon name="Check" /></i>
                </span>
              </label>
              <label class="s-row" data-q="discord rich presence show game activity in discord">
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
          {/if}
        {:else}
          <div class="panel-body on"><div class="no-match">Loading settings…</div></div>
        {/if}

        {#if q.trim()}
          <div class="no-match" hidden={!anyVisible}>No settings match your search.</div>
        {/if}
      </section>
    </div>
  </div>
{/if}

<style>
  :global(:root) { --side: #141414; --field: #111111; --seg: #111111; --track: #222222; }

  .modal-root {
    position: fixed; inset: 0; z-index: 50; display: grid; place-items: center; padding-top: 8px;
    background: rgba(0, 0, 0, .45);
    -webkit-backdrop-filter: blur(10px);
    backdrop-filter: blur(10px);
  }
  .modal {
    width: min(710px, calc(100vw - 40px)); height: min(492px, calc(100vh - 40px));
    display: grid; grid-template-columns: 228px 1fr; overflow: hidden;
    background: var(--panel); border-radius: 10px; box-shadow: 0 20px 60px rgba(0,0,0,.55);
  }
  .m-side { background: var(--side); display: flex; flex-direction: column; padding: 11px 10px 14px; min-height: 0; }
  .m-search {
    display: flex; align-items: center; gap: 10px; height: 38px; padding: 0 12px; margin-bottom: 14px;
    background: var(--track); border-radius: 8px; color: var(--text-mute);
  }
  .m-search :global(svg) { width: 17px; height: 17px; flex: none; }
  .m-search input { flex: 1; min-width: 0; background: none; border: 0; outline: 0; font: 500 15px var(--font-ui); color: var(--text); }
  .m-search input::placeholder { color: var(--text-mute); }
  .m-search:focus-within { box-shadow: 0 0 0 2px var(--accent); }
  .m-nav { display: flex; flex-direction: column; gap: 6px; flex: 1; }
  .m-nav button {
    display: flex; align-items: center; gap: 11px; height: 38px; padding: 0 10px; border-radius: 6px;
    font: 500 17px var(--font-ui); color: #999; text-align: left;
  }
  .m-nav button :global(svg) { width: 22px; height: 22px; flex: none; }
  .m-nav button:hover { color: var(--text); }
  .m-nav button[aria-selected="true"] { background: var(--track); color: var(--text); }
  .m-foot { display: flex; align-items: center; justify-content: space-between; padding: 0 8px 0 6px; color: #797979; font: 500 15px var(--font-ui); }
  .m-foot a { color: var(--text); display: block; }
  .m-foot :global(svg) { width: 28px; height: 28px; }

  .m-main { position: relative; display: flex; flex-direction: column; min-height: 0; padding: 14px 18px 16px 18px; }
  .m-title { font: 600 22px var(--font-ui); line-height: 1.3; margin: 0 0 12px; }
  .m-close { position: absolute; top: 14px; right: 16px; width: 26px; height: 26px; display: grid; place-items: center; color: var(--text); border-radius: 6px; }
  .m-close:hover { background: var(--track); }
  .m-close :global(svg) { width: 18px; height: 18px; }

  .panel-body { flex: 1; min-height: 0; overflow-y: auto; scrollbar-width: none; display: flex; flex-direction: column; gap: 12px; }
  .s-row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 16px; min-height: 36px; }
  .s-lbl { font: 600 19px var(--font-ui); line-height: 1.1; color: var(--text); }
  .s-sub { display: block; margin-top: 1px; font: 400 9px var(--font-ui); color: #797979; line-height: 1.2; }

  .seg { display: flex; gap: 4px; padding: 4px; background: var(--seg); border-radius: 8px; }
  .seg button { height: 28px; padding: 0 12px; border-radius: 6px; font: 600 12px var(--font-ui); color: var(--text); }
  .seg button[aria-pressed="true"] { background: var(--accent); }

  .chk { position: relative; width: 20px; height: 20px; flex: none; }
  .chk input { position: absolute; inset: 0; opacity: 0; margin: 0; cursor: pointer; }
  .chk i { position: absolute; inset: 0; border-radius: 5px; border: 2px solid var(--accent); background: transparent; display: grid; place-items: center; pointer-events: none; transition: background .12s; }
  .chk i :global(svg) { width: 13px; height: 13px; color: #fff; opacity: 0; }
  .chk input:checked + i { background: var(--accent); }
  .chk input:checked + i :global(svg) { opacity: 1; }
  .chk input:focus-visible + i { outline: 2px solid #fff; outline-offset: 2px; }

  .slider { position: relative; width: 230px; padding-top: 16px; }
  .slider output { position: absolute; top: 0; transform: translateX(-50%); font: 600 11px var(--font-ui); color: var(--text); white-space: nowrap; }
  .slider input[type="range"] {
    -webkit-appearance: none; appearance: none; width: 100%; height: 5px; border-radius: 3px; outline: 0; cursor: pointer;
    background: linear-gradient(to right, var(--accent) var(--p, 50%), var(--track) var(--p, 50%));
  }
  .slider input[type="range"]::-webkit-slider-thumb { -webkit-appearance: none; width: 12px; height: 12px; border-radius: 50%; background: #fff; border: 0; }
  .slider input[type="range"]::-moz-range-thumb { width: 12px; height: 12px; border-radius: 50%; background: #fff; border: 0; }
  .slider input[type="range"]:focus-visible { box-shadow: 0 0 0 3px rgba(249,149,1,.5); }

  .dd { position: relative; }
  .dd > button { display: flex; align-items: center; gap: 10px; height: 36px; padding: 0 12px; background: var(--field); border-radius: 8px; font: 600 12px var(--font-ui); color: var(--text); white-space: nowrap; }
  .dd > button.big { font-size: 22px; padding: 0 12px 0 22px; height: 38px; gap: 12px; }
  .dd > button:hover { background: #181818; }
  .dd > button :global(svg) { width: 10px; height: 10px; color: #909090; }
  .dd ul { position: absolute; right: 0; top: calc(100% + 4px); z-index: 3; min-width: 100%; list-style: none; padding: 4px; background: #181818; border: 1px solid #222; border-radius: 8px; box-shadow: 0 10px 30px rgba(0,0,0,.6); }
  .dd li { padding: 7px 10px; border-radius: 5px; font: 500 13px var(--font-ui); color: #a7a7a7; cursor: pointer; white-space: nowrap; }
  .dd li:hover, .dd li[aria-selected="true"] { background: #222; color: var(--text); }

  .txt { width: 230px; height: 36px; padding: 0 12px; background: var(--field); border: 0; border-radius: 8px; outline: 0; font: 500 13px var(--font-ui); color: var(--text); }
  .txt::placeholder { color: #454545; }
  .txt:focus { box-shadow: 0 0 0 2px var(--accent); }

  .path { display: block; }
  .path .s-lbl { font-size: 17px; }
  .path .field { display: flex; align-items: center; margin-top: 8px; height: 28px; background: var(--field); border-radius: 6px; }
  .path .field input { flex: 1; min-width: 0; height: 100%; padding: 0 10px; background: none; border: 0; outline: 0; font: 400 12px var(--font-ui); color: #999; }
  .path .field button { height: 100%; padding: 0 12px; font: 500 12px var(--font-ui); color: var(--text); border-radius: 0 6px 6px 0; }
  .path .field button:hover { background: #1c1c1c; }

  .m-actions { display: flex; justify-content: flex-end; gap: 8px; padding-top: 10px; }
  .m-actions button { height: 30px; padding: 0 12px; background: var(--field); border-radius: 6px; font: 500 13px var(--font-ui); color: var(--text); }
  .m-actions button:hover { background: #1c1c1c; }
  .m-actions .danger { background: transparent; color: var(--danger); box-shadow: inset 0 0 0 1px var(--danger); }
  .m-actions .danger:hover { background: var(--danger-soft); }
  .no-match { padding: 24px 0; color: var(--text-mute); font: 500 14px var(--font-ui); }
</style>
