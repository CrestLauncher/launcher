<script>
  import { scrollbar } from "../../scrollbar.js";
  import { fade } from "svelte/transition";
  import Icon from "../Icon.svelte";
  import { familyArt, subArt, PLACEHOLDER } from "../../versionArt.js";
  import { getVersionInfo } from "../../versionInfo.js";
  import { selectedVersion, selectedLoader, selectedAddon, patchSettings } from "../../stores.js";

  let {
    open = $bindable(false),
    view = $bindable("majors"),
    loaders = [],
    loading = false,
    loadError = "",
    reduceMotion = false,
    onretry,
  } = $props();

  const loader = $derived(loaders.find((l) => l.name === $selectedLoader) || loaders[0]);
  const major = $derived(loader?.majors.find((m) => m.id === pickMajorId) || null);

  let pickMajorId = $state("");
  let majorFocus = $state(0);
  let focus = $state(1);
  let sub = $state("");
  let addon = $state("");
  let query = $state("");
  let menu = $state(false);
  let note = $state("");
  let picked = $state(false);
  let pickerEl = $state(null);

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

  const loaderIcon = (name) =>
    name === "Vanilla"
      ? `<img src="/assets/addons/vanilla.png" alt="">`
      : `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M15.5 2.3A10.2 10.2 0 1 0 21.7 16 8.3 8.3 0 0 1 15.5 2.3Z"/></svg>`;

  const artFor = (familyId) => familyArt(familyId);
  const subArtFor = (versionId, familyId = null) => subArt(versionId, familyId);
  const detailArtFor = () => subArt(sub, major?.id || null);

  const onArtError = (e) => {
    const img = e.currentTarget;
    const fallback = img.dataset.fallback;
    if (fallback && !img.dataset.fallbackTried) {
      img.dataset.fallbackTried = "1";
      if (!img.src.endsWith(fallback)) { img.src = fallback; return; }
    }
    if (!img.src.endsWith("/placeholder.svg")) img.src = PLACEHOLDER;
  };

  const subOf = (v) => major?.subs.find((s) => s.v === v) || null;
  const detailInfo = $derived(getVersionInfo(sub, subOf(sub)?.releaseTime, major?.id));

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

  const majorFocusSafe = $derived.by(() => {
    const n = filteredMajors.length;
    if (!n) return 0;
    return Math.min(Math.max(majorFocus, 0), n - 1);
  });

  // Reset picker state whenever it opens.
  $effect(() => {
    if (open) {
      view = "majors";
      menu = false;
      query = "";
      picked = false;
      note = "";
      const idx = loader
        ? loader.majors.findIndex((m) => m.subs.some((s) => s.v === $selectedVersion))
        : -1;
      majorFocus = idx >= 0 ? idx : 0;
    }
  });

  $effect(() => {
    if (open && pickerEl && view) pickerEl.focus({ preventScroll: true });
  });

  $effect(() => {
    if (!open) return;
    const off = (e) => {
      if (menu && !e.target.closest(".p-pill")) { menu = false; }
    };
    window.addEventListener("click", off);
    return () => window.removeEventListener("click", off);
  });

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

  function pickSub(v) {
    sub = v;
    addon = defaultAddonOf(loader);
    view = "detail";
    picked = false;
    note = "";
  }

  async function confirmPick() {
    if (picked) return;
    picked = true;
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

  function onPickerKeydown(e) {
    if (!open) return;
    if (e.key === "Escape") { e.preventDefault(); goBack(); return; }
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
</script>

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
            <button class="retry" onclick={() => onretry?.()}>Retry</button>
          </div>
        {:else if !loader}
          <div class="empty-note">No loaders available.</div>
        {:else if !loader.majors.length}
          <div class="empty-note">
            <p>No versions for {loader.name} yet.</p>
            <button class="retry" onclick={() => onretry?.()}>Refresh</button>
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

<style>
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
  .vcard {
    position: relative; isolation: isolate; container-type: inline-size; display: grid; place-items: center; overflow: hidden;
    border-radius: 12px; background: #15181d; color: #fff; min-height: 0; text-align: center;
    transition: transform .18s ease-out, box-shadow .18s, opacity .18s;
  }
  .vcard .art {
    position: absolute; inset: 0; z-index: 0; width: 100%; height: 100%;
    object-fit: cover; object-position: center; pointer-events: none;
  }
  .vcard::before { content: ""; position: absolute; inset: 0; z-index: 1; background: linear-gradient(180deg, rgba(0,0,0,.08), rgba(0,0,0,.32)); }
  .vcard.mid { transform: scale(1); }
  .vcard.mid:hover { box-shadow: 0 8px 24px rgba(0,0,0,.5); }
  .vcard:active { transform: scale(.985); }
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

  .car { height: 100%; display: grid; grid-template-columns: minmax(0, .82fr) minmax(0, 1fr) minmax(0, .82fr); gap: clamp(40px, 7%, 76px); position: relative; align-items: center; container-type: size; }
  .car .vcard {
    width: min(100%, calc(100cqh * 16 / 9)); height: auto; aspect-ratio: 16 / 9;
    justify-self: center; align-self: center;
  }
  .car .ghost { visibility: hidden; }
  .sk-car { pointer-events: none; }
  .sk-card {
    width: min(100%, calc(100cqh * 16 / 9)); aspect-ratio: 16 / 9;
    justify-self: center; align-self: center; border-radius: 12px; background: #15181d;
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
    width: min(600px, 100%, calc(100cqh * 16 / 9)); max-height: 394px; height: auto; aspect-ratio: 16 / 9;
    justify-self: center; align-self: center;
  }
  .detail .vcard:hover { box-shadow: none; }
  .detail .vcard:active { transform: none; }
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
