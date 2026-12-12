<script>
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import * as api from "../api.js";
  import { toast } from "../stores.js";

  const TABS = ["Trending", "Tagged", "New", "Random"];
  let tab = $state("Trending");
  let q = $state("");
  let pageNum = $state(1);
  let skins = $state([]);
  let faces = $state({}); // uuid -> dataURL of the skin's face (8x8 head scaled)
  let loading = $state(false);

  let chosen = $state(null); // index into skins
  let selected = $state(false);

  async function load() {
    loading = true;
    chosen = null;
    selected = false;
    try {
      const list = await api.searchSkins(tab.toLowerCase(), q);
      skins = list;
      // Fetch face renders (skin face -> data url) for each entry in the background.
      for (const s of list) {
        api
          .skinFace(s.name)
          .then((dataUrl) => {
            if (dataUrl) faces[s.uuid] = dataUrl;
            faces = faces; // trigger reactivity
          })
          .catch(() => {});
      }
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    const query = q;
    const t = setTimeout(() => {
      if (query === q) load();
    }, 400);
    return () => clearTimeout(t);
  });

  onMount(() => {
    load();
  });

  function setTab(t) {
    tab = t;
    load();
  }

  function pick(i) {
    chosen = i;
    selected = false;
    selectBtnLabel = "Select";
  }

  // Select button: "Select" -> click applies -> "Selected" + .done (skins.html)
  let selectBtnLabel = $state("Select");
  async function confirm() {
    if (chosen == null) return;
    const s = skins[chosen];
    try {
      await api.applySkin(s.name);
      toast(`Skin applied: ${s.name}`, "ok");
      selected = true;
      selectBtnLabel = "Selected";
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }
</script>

<section class="browser" aria-label="Browse skins">
  <div class="toolbar">
    <button class="tagbtn" title="Filter by tags (coming soon)">Filter by Tags...</button>
    <label class="search">
      <Icon name="Search" />
      <input type="search" placeholder="Search by username..." autocomplete="off" bind:value={q} />
    </label>
  </div>

  <div class="tabs">
    {#each TABS as t (t)}
      <button aria-selected={t === tab} onclick={() => setTab(t)}>{t}</button>
    {/each}
  </div>

  <div class="pager">
    <button disabled={pageNum === 1} onclick={() => (pageNum = Math.max(1, pageNum - 1))} aria-label="Previous page">
      <Icon name="Previouspage" />
    </button>
    <span>Page {pageNum}</span>
    <button onclick={() => (pageNum += 1)} aria-label="Next page">
      <Icon name="Nextpage" />
    </button>
  </div>

  <div class="grid" class:loading={loading && skins.length}>
    {#if loading && !skins.length}
      {#each [1, 2, 3, 4, 5, 6] as n (n)}
        <div class="sk sk-skin" aria-hidden="true">
          <span class="sk-line sk-skin-bar"></span>
          <span class="sk sk-skin-face"></span>
          <span class="sk-line sk-skin-foot"></span>
        </div>
      {/each}
      <span class="sr-only" role="status">Loading skins…</span>
    {:else if !skins.length}
      <div class="empty">No players found for “{q}”.</div>
    {/if}
    {#each skins as s, i (s.uuid)}
      <button class="skin list-in" style={`animation-delay:${Math.min(i * 35, 280)}ms`} aria-pressed={i === chosen} onclick={() => pick(i)}>
        <div class="name">{s.name}</div>
        <div class="rank">#{i + 1}</div>
        <div class="art">
          {#if faces[s.uuid]}
            <img class="face" src={faces[s.uuid]} alt="" />
          {:else}
            <span class="sk sk-face"></span>
          {/if}
        </div>
        <div class="foot">
          <span>{i + 1}<Icon name="Heart" /></span>
          <span>{tab}<Icon name="Star" /></span>
        </div>
      </button>
    {/each}
  </div>
</section>

<aside class="side">
  <h2>Skins</h2>
  <div class="preview">
    <div class="stage">
      {#key chosen != null && skins[chosen] ? skins[chosen].uuid : "empty"}
        <div class="stage-pop">
          {#if chosen != null && skins[chosen]}
            {#if faces[skins[chosen].uuid]}
              <img class="bigface" src={faces[skins[chosen].uuid]} alt="" />
            {:else}
              {skins[chosen].name}'s skin
            {/if}
            <small>{skins[chosen].name}</small>
          {:else}
            Select a skin
          {/if}
        </div>
      {/key}
    </div>
    <button class="select-btn" disabled={chosen == null} class:done={selected} onclick={confirm}>
      {selected ? "Selected" : "Select"}
    </button>
  </div>
</aside>

<style>
  :global(:root) { --bar: #191919; --muted: #555555; --faint: #444444; }
  .side { grid-area: side; display: flex; flex-direction: column; min-height: 0; }
  .side h2 {
    font-family: var(--font-display); font-weight: 600; font-size: 28px;
    text-align: center; line-height: 1; margin: 0 0 10px;
  }

  .browser {
    flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; align-items: stretch;
    background: var(--panel); border-radius: var(--r-panel); padding: 20px 14px 12px 40px;
  }
  .toolbar { display: flex; gap: 10px; padding: 0 56px 0 36px; }
  .tagbtn {
    height: 42px; padding: 0 14px; border-radius: var(--r-row); background: var(--card);
    font: 600 16px var(--font-ui); color: #a7a7a7; white-space: nowrap;
    transition: background .15s, transform .15s;
  }
  .tagbtn:hover { background: #1a1a1a; transform: translateY(-1px); }
  .search {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px;
    background: var(--card); border-radius: var(--r-row); padding: 0 14px; height: 42px; color: var(--text-mute);
  }
  .search :global(svg) { width: 18px; height: 18px; flex: none; }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: 0; font: 500 16px var(--font-ui); color: var(--text); }
  .search input::placeholder { color: var(--text-mute); }
  .search:focus-within { box-shadow: 0 0 0 2px var(--accent); }
  .tabs { display: flex; justify-content: center; gap: 44px; margin: 22px 0 14px; padding-right: 26px; }
  .tabs button {
    position: relative; padding: 2px 4px 6px; font: 600 18px var(--font-ui); color: var(--faint);
    transition: color .15s;
  }
  .tabs button:hover { color: #8a8a8a; }
  .tabs button[aria-selected="true"] { color: var(--text); }
  .tabs button[aria-selected="true"]::after {
    content: ""; position: absolute; left: 8px; right: 8px; bottom: 0; height: 3px; border-radius: 2px; background: var(--accent);
    transform-origin: left center;
    animation: tab-in .18s ease-out;
  }
  @keyframes tab-in {
    from { transform: scaleX(.25); opacity: 0; }
    to   { transform: scaleX(1); opacity: 1; }
  }
  .pager { align-self: center; display: flex; align-items: center; gap: 10px; margin: 0 26px 16px 0; padding: 6px 12px; background: var(--card); border-radius: var(--r-row); }
  .pager span { font: 600 17px var(--font-ui); min-width: 66px; text-align: center; }
  .pager button { width: 18px; height: 18px; color: #909090; display: grid; place-items: center; }
  .pager button:hover { color: var(--text); }
  .pager button:disabled { color: var(--faint); cursor: default; }
  .pager :global(svg) { width: 14px; height: 14px; }
  .grid {
    flex: 1; min-height: 0; overflow-y: auto; padding-right: 14px;
    display: grid; grid-template-columns: repeat(6, minmax(0, 1fr)); grid-auto-rows: 280px; gap: 22px 22px;
    scrollbar-width: thin; scrollbar-color: #303030 transparent;
  }
  .empty { grid-column: 1 / -1; text-align: center; padding: 40px 0; color: var(--text-mute); font: 500 15px var(--font-ui); }
  .grid.loading { opacity: .55; pointer-events: none; transition: opacity .18s; }
  .sk-skin { display: flex; flex-direction: column; padding: 10px; gap: 10px; }
  .sk-skin-bar { width: 72%; }
  .sk-skin-face { width: 96px; height: 96px; margin: auto; flex: none; }
  .sk-skin-foot { width: 48%; margin-top: auto; }
  .skin {
    position: relative; display: flex; flex-direction: column; text-align: center;
    background: var(--card); border-radius: 8px 8px 0 0; overflow: hidden; width: 100%;
    transition: background .15s, box-shadow .15s, transform .18s ease-out;
  }
  .skin:hover { background: #151515; transform: translateY(-2px); }
  .skin[aria-pressed="true"] { box-shadow: 0 0 0 2px var(--accent); }
  .skin .name { background: var(--bar); font: 500 15px var(--font-ui); line-height: 27px; height: 27px; color: var(--text); padding: 0 4px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .skin .rank { text-align: left; font: 400 11px var(--font-ui); color: var(--muted); padding: 3px 5px 0; }
  .skin .art { flex: 1; display: grid; place-items: center; font: 500 15px var(--font-ui); color: var(--text); padding: 0 4px; }
  .skin .art .face { image-rendering: pixelated; width: 96px; height: 96px; border-radius: 10px; background: #202020; }
  .skin .art .sk-face { width: 96px; height: 96px; border-radius: 10px; }
  .skin .foot { display: flex; justify-content: space-between; padding: 0 5px 4px; font: 400 9px var(--font-ui); color: var(--muted); }
  .skin .foot span { display: inline-flex; align-items: center; gap: 2px; }
  .skin .foot :global(svg) { width: 9px; height: 9px; }

  .preview {
    flex: 1; min-height: 0; display: flex; flex-direction: column; align-items: center; justify-content: space-between;
    background: var(--panel); border-radius: var(--r-panel); padding: 0 20px 22px;
  }
  .preview .stage { flex: 1; display: grid; place-items: center; text-align: center; font: 600 28px/1.2 var(--font-ui); max-width: 260px; }
  .preview .stage .stage-pop { display: grid; place-items: center; text-align: center; animation: preview-in .22s ease-out both; }
  @keyframes preview-in {
    from { opacity: 0; transform: translateY(6px) scale(.985); }
    to   { opacity: 1; transform: none; }
  }
  .preview .stage .bigface { image-rendering: pixelated; width: 160px; height: 160px; border-radius: 16px; background: #202020; }
  .preview .stage small { display: block; margin-top: 8px; font: 500 14px var(--font-ui); color: var(--text-mute); }
  .select-btn {
    min-width: 164px; height: 44px; padding: 0 28px; border-radius: var(--r-row); background: var(--bar);
    font: 600 26px var(--font-ui); color: var(--text); transition: background .18s, color .15s, transform .15s;
  }
  .select-btn:not(:disabled):hover { background: #222; transform: translateY(-1px); }
  .select-btn:disabled { color: var(--faint); cursor: default; background: var(--card); }
  .select-btn.done { background: var(--accent); color: #fff; animation: pop-in .2s ease-out backwards; }
</style>
