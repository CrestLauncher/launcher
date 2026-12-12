<script>
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import * as api from "../api.js";
  import {
    news,
    recent,
    selectedVersion,
    selectedLoader,
    selectedAddon,
    launchState,
    progress,
    patchSettings,
    toast,
  } from "../stores.js";

  // ---------- data ----------
  let loaders = $state([]); // [{id,name,majors:[{id,subs:[{v,kind}]}]}]
  let loading = $state(true);

  onMount(async () => {
    try {
      const ls = await api.listVersions();
      loaders = ls;
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      loading = false;
    }
    window.addEventListener("crest:open-picker", openPicker);
    return () => window.removeEventListener("crest:open-picker", openPicker);
  });

  const loader = $derived(loaders.find((l) => l.name === $selectedLoader) || loaders[0]);
  const major = $derived(loader?.majors.find((m) => m.id === pickMajorId) || null);

  // ---------- picker state ----------
  let open = $state(false);
  let view = $state("majors"); // majors | subs | detail
  let pickLoaderName = $state("");
  let pickMajorId = $state("");
  let focus = $state(1);
  let sub = $state("");
  let addon = $state("fabric");
  let query = $state("");
  let menu = $state(false);
  let note = $state("");

  function openPicker() {
    open = true;
    view = "majors";
    menu = false;
    query = "";
  }
  function closePicker() {
    open = false;
    menu = false;
  }
  function goBack() {
    if (menu) { menu = false; return; }
    if (view === "detail") view = "subs";
    else if (view === "subs") view = "majors";
    else closePicker();
  }

  function pickSub(v) {
    sub = v;
    addon = "fabric";
    view = "detail";
    note = "";
  }

  async function confirmPick() {
    selectedVersion.set(sub);
    selectedLoader.set(loader?.name || "Crest");
    selectedAddon.set(addon);
    await patchSettings({
      selectedVersion: sub,
      selectedLoader: loader?.name || "Crest",
      selectedAddon: addon,
    });
    note = "Selected — ready to launch.";
    setTimeout(closePicker, 450);
  }

  // Addon tiles — art from the Crest mockups (static/assets/addons).
  const ADDONS = [
    { id: "vanilla", name: "Vanilla", img: "/assets/addons/grass.png" },
    { id: "fabric", name: "Fabric", img: "/assets/addons/fabric.png" },
    { id: "forge", name: "Forge", img: "/assets/addons/forge-anvil.svg" },
    { id: "neoforge", name: "NeoForge", img: "/assets/addons/neo.png" },
  ];
  // Loader tiles — Crest moon / Vanilla grass from the mockups.
  const LOADER_IMG = {
    crest: "/assets/addons/crest-moon.svg",
    vanilla: "/assets/addons/grass.png",
  };
  // Version art by family id (mockup ART dict); subs carousel rotates s4-s6
  // the way SUBART did in the mockups.
  const ART = {
    "26.1": "/assets/art/versions/a26.jpg",
    "26": "/assets/art/versions/a26.jpg",
    "1.21": "/assets/art/versions/a121.jpg",
    "1.20": "/assets/art/versions/a120.jpg",
    "1.8": "/assets/art/versions/a18.jpg",
  };
  const SUBART = [
    "/assets/art/versions/s4.jpg",
    "/assets/art/versions/s5.jpg",
    "/assets/art/versions/s6.jpg",
  ];
  const artFor = (familyId) => ART[familyId] || SUBART[familyId.length % 3];
  const subArtFor = (idx) => SUBART[idx % 3];

  // ---------- launch ----------
  const statusText = $derived(
    $launchState === "working"
      ? "WORKING..."
      : $launchState === "running"
        ? "GAME RUNNING"
        : $launchState === "error"
          ? "ERROR — SEE CONSOLE"
          : "READY TO LAUNCH"
  );

  let launching = $state(false);
  async function launch() {
    if (launching || $launchState === "working") return;
    launching = true;
    try {
      await api.launchGame($selectedVersion);
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      launching = false;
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

  // ---------- news + recents ----------
  const newsEntry = $derived($news?.news?.[0] || null);
  const changelog = $derived($news?.changelog || null);
</script>

<section class="hero" class:picking={open} aria-label="Launch">
  <div class="launch" id="launch" role="group" aria-label="Launch">
    <button type="button" class="launch-go" id="launch-go" onclick={launch}>
      <span class="launch-main">
        <strong>LAUNCH {$selectedVersion}</strong>
        <span>
          <Icon name="Play" />
          <em style="font-style:normal">{$launchState === "working" ? "LAUNCHING..." : statusText}</em>
        </span>
      </span>
    </button>
    <span class="launch-sep" aria-hidden="true"></span>
    <button
      type="button"
      class="launch-caret"
      id="launch-caret"
      aria-label="Choose version"
      aria-haspopup="dialog"
      onclick={openPicker}
    >
      <Icon name="Chooseversion" />
    </button>
  </div>

  <!-- ================= Version picker ================= -->
  {#if open}
    <div class="picker" role="dialog" aria-label="Choose a version">
      <div class="p-top">
        {#if view === "majors"}
          <div class="p-pill">
            <button
              class="loader-btn"
              id="lb"
              type="button"
              aria-haspopup="listbox"
              aria-expanded={menu}
              onclick={() => (menu = !menu)}
            >
              <span class="ico"><img src={LOADER_IMG[loader?.id] || LOADER_IMG.crest} alt="" /></span>
              {loader?.name || "Crest"}
              <span class="chev"><Icon name="ChevDown" /></span>
            </button>
            <span class="p-divider"></span>
            <input
              class="p-search"
              id="ps"
              type="search"
              placeholder="Search your versions..."
              autocomplete="off"
              bind:value={query}
              aria-label="Search versions"
            />
            {#if menu}
              <ul class="p-menu" id="pm" role="listbox">
                {#each loaders as l (l.id)}
                  <li
                    role="option"
                    data-l={l.id}
                    aria-selected={l.id === loader?.id}
                    onclick={() => { selectedLoader.set(l.name); menu = false; query = ""; }}
                    onkeydown={(e) => { if (e.key === "Enter") { selectedLoader.set(l.name); menu = false; query = ""; } }}
                  >
                    <span class="ico"><img src={LOADER_IMG[l.id] || LOADER_IMG.crest} alt="" />{l.name}</span>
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
            <Icon name="Newer" style="transform:rotate(180deg)" /> Back
          </button>
        {/if}
      </div>

      <div class="p-body">
        {#if view === "majors"}
          {#if filteredMajors.length}
            <div class="cards">
              {#each filteredMajors as m (m.id)}
                <button
                  class="vcard"
                  style={artFor(m.id) ? `background-image:url('${artFor(m.id)}')` : ""}
                  onclick={() => { pickMajorId = m.id; focus = Math.min(1, m.subs.length - 1); view = "subs"; }}
                >
                  <span class="t">{loader.name} {m.id}</span>
                </button>
              {/each}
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
                    class="vcard sub {i === focus ? "mid" : "side"}"
                    data-focus={i}
                    style={`background-image:url('${subArtFor(i)}')`}
                    onclick={() => (i === focus ? pickSub(major.subs[i].v) : (focus = i))}
                  >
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
              ><Icon name="Newer" /></button>
              <button
                class="arrow r"
                disabled={focus >= major.subs.length - 1}
                aria-label="Next version"
                onclick={() => (focus += 1)}
              ><Icon name="Older" /></button>
            {/if}
          </div>
        {:else if view === "detail"}
          <div class="detail">
            <div class="vcard" style={`background-image:url('${artFor(major?.id || "")}')`}><span class="t" style="font-size:clamp(34px,20cqw,62px)">{sub}</span></div>
            <div class="d-info">
              <p>
                Launch <b>{loader?.name} {sub}</b> with the selected addon. Files are verified
                with SHA-1 on download; missing pieces are fetched automatically on launch.
              </p>
              <div class="d-addons">
                <h3>Addons</h3>
                {#each ADDONS as a (a.id)}
                  <button
                    class="tile"
                    type="button"
                    data-addon={a.id}
                    title={a.name}
                    aria-label={a.name}
                    aria-pressed={addon === a.id}
                    onclick={() => (addon = a.id)}
                  ><img src={a.img} alt="" /></button>
                {/each}
              </div>
              <button class="pick" type="button" onclick={confirmPick}>SELECT VERSION</button>
              <div class="d-note" aria-live="polite">{note}</div>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>

<div class="columns">
  <!-- News -->
  <section class="col">
    <h2>Latest News</h2>
    <div class="panel">
      {#if newsEntry}
        <div class="entry-head">
          <span class="entry-date">{newsEntry.date}</span>
          <div class="pager">
            <button aria-label="Newer" disabled><Icon name="Newer" /></button>
            <button aria-label="Older" disabled><Icon name="Older" /></button>
          </div>
        </div>
        <h3 class="entry-title">{newsEntry.title}</h3>
        <div class="body">
          {#each newsEntry.body as p (p)}<p>{p}</p>{/each}
        </div>
      {:else}
        <div class="body"><p>Loading…</p></div>
      {/if}
    </div>
  </section>

  <!-- Changelog -->
  <section class="col">
    <h2>Changelog</h2>
    <div class="panel changelog">
      {#if changelog}
        <div class="entry-head">
          <span class="entry-date">{changelog.date}</span>
          <div class="pager">
            <button aria-label="Newer" disabled><Icon name="Newer" /></button>
            <button aria-label="Older" disabled><Icon name="Older" /></button>
          </div>
        </div>
        <h3 class="entry-title">{changelog.title}</h3>
        <ul class="changes">
          {#each changelog.body as li (li)}
            {#if li.startsWith("Not an official")}
              <div class="note">{li}</div>
            {:else}
              <li>{li}</li>
            {/if}
          {/each}
        </ul>
      {/if}
    </div>
  </section>

  <!-- Recent servers -->
  <section class="col">
    <h2>Recent Servers</h2>
    <div class="panel">
      <div class="servers">
        {#each $recent as s (s.address)}
          <button class="server">
            <span class="icon"><Icon name="Image" /></span>
            <span class="info">
              <span class="name">{s.name}</span>
              <span class="tags">{s.tags || s.address}</span>
            </span>
            <span class="count">{s.players || "—"}</span>
          </button>
        {:else}
          <div class="body"><p>No servers yet — join one from the Servers page.</p></div>
        {/each}
      </div>
    </div>
  </section>
</div>

<style>
  /* ================= Version picker (from version.html) ================= */
  :global(:root) { --pill: rgba(6, 6, 6, .72); --tile: #282a2e; --on: #39df52; }
  .hero.picking :global(.launch) { display: none; }

  .picker {
    position: absolute; inset: 0; z-index: 4; display: flex; flex-direction: column; gap: 14px;
    padding: 24px 14px 14px; background: rgba(0, 0, 0, .55);
  }
  .p-top { display: flex; align-items: center; gap: 56px; padding-left: 16.5%; min-height: 40px; flex: none; }
  .p-pill {
    position: relative; flex: 1; min-width: 0; height: 40px; display: flex; align-items: center;
    background: var(--pill); border-radius: 10px; padding: 0 8px; color: var(--text);
  }
  .p-pill.title { justify-content: center; font: 700 17px var(--font-display); letter-spacing: .2px; text-transform: uppercase; }
  .p-close { display: flex; align-items: center; gap: 8px; height: 40px; padding: 0 4px; font: 600 22px var(--font-display); color: var(--text); border-radius: 8px; white-space: nowrap; }
  .p-close:hover { color: var(--accent); }
  .p-close :global(svg) { width: 17px; height: 17px; }
  .loader-btn { display: flex; align-items: center; gap: 8px; height: 32px; padding: 0 10px 0 4px; font: 600 19px var(--font-display); border-radius: 6px; }
  .loader-btn:hover { background: rgba(255,255,255,.07); }
  .loader-btn .ico { width: 26px; height: 26px; display: grid; place-items: center; }
  .loader-btn .ico :global(img) { width: 22px; height: 22px; }
  .p-menu .ico :global(img) { width: 20px; height: 20px; }
  .tile :global(img) { width: 20px; height: 20px; }
  .vcard { background-position: center; background-size: cover; }
  .loader-btn .chev { width: 10px; height: 10px; color: #bbb; transition: transform .15s; }
  .loader-btn[aria-expanded="true"] .chev { transform: rotate(180deg); }
  .p-divider { width: 1px; height: 22px; background: #2a2a2a; margin: 0 10px 0 2px; flex: none; }
  .p-search { flex: 1; min-width: 0; height: 32px; background: none; border: 0; outline: 0; font: 500 18px var(--font-display); color: var(--text); }
  .p-search::placeholder { color: #4a4a4a; }
  .p-pill:focus-within { box-shadow: 0 0 0 2px rgba(249, 149, 1, .6); }
  .p-menu {
    position: absolute; left: 6px; top: 44px; z-index: 6; min-width: 112px; padding: 4px; list-style: none;
    background: #0a0a0a; border: 1px solid #1f1f1f; border-radius: 8px; box-shadow: 0 10px 30px rgba(0,0,0,.6);
  }
  .p-menu li { display: flex; align-items: center; gap: 8px; height: 30px; padding: 0 8px 0 4px; border-radius: 5px; font: 600 16px var(--font-display); cursor: pointer; color: #bdbdbd; }
  .p-menu li:hover, .p-menu li[aria-selected="true"] { background: #1b1b1b; color: var(--text); }
  .p-menu .ico { width: 24px; height: 24px; display: grid; place-items: center; }
  .p-body { flex: 1; min-height: 0; }
  .cards { height: 100%; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 14px; }
  .vcard {
    position: relative; container-type: inline-size; display: grid; place-items: center; overflow: hidden;
    border-radius: 12px;
    background: #111 center / cover no-repeat;
    color: #fff; min-height: 0; text-align: center;
    transition: transform .15s, box-shadow .15s, filter .18s, opacity .18s;
  }
  /* card art: themed gradient per major id via inline style below */
  .vcard::before { content: ""; position: absolute; inset: 0; background: linear-gradient(180deg, rgba(0,0,0,.08), rgba(0,0,0,.32)); }
  .vcard:hover { transform: translateY(-2px); box-shadow: 0 8px 24px rgba(0,0,0,.5); }
  .vcard.side { filter: blur(3px) brightness(.75); opacity: .75; }
  .vcard.side:hover { filter: blur(3px) brightness(.85); opacity: .85; }
  .vcard:focus-visible { box-shadow: 0 0 0 3px var(--accent); }
  .vcard .t { position: relative; font: 700 clamp(26px, 14cqw, 52px)/1 var(--font-display); letter-spacing: -.5px; text-transform: uppercase; text-shadow: 0 2px 14px rgba(0,0,0,.45); padding: 0 6px; }
  .vcard.sub .t { font-size: clamp(30px, 19cqw, 62px); }
  .empty-note { height: 100%; display: grid; place-items: center; color: #8a8a8a; font: 500 15px var(--font-display); }
  .car { height: 100%; display: grid; grid-template-columns: minmax(0, .82fr) minmax(0, 1fr) minmax(0, .82fr); gap: clamp(40px, 7%, 76px); position: relative; }
  .car .ghost { visibility: hidden; }
  .car .arrow {
    position: absolute; top: 50%; transform: translate(-50%, -50%); width: 36px; height: 36px; display: grid; place-items: center;
    color: var(--text); border-radius: 50%; z-index: 2;
  }
  .car .arrow:hover { color: var(--accent); }
  .car .arrow:disabled { opacity: 0; pointer-events: none; }
  .car .arrow :global(svg) { width: 22px; height: 22px; }
  .car .arrow.l { left: calc((100% - 2 * clamp(40px, 7%, 76px)) * .82 / 2.64 + clamp(40px, 7%, 76px) / 2); }
  .car .arrow.r { right: auto; left: calc(100% - ((100% - 2 * clamp(40px, 7%, 76px)) * .82 / 2.64) - clamp(40px, 7%, 76px) / 2); }
  .detail { height: 100%; display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1.04fr); gap: 8px 8px; align-items: stretch; padding: 0 0 0 10px; }
  .detail .vcard { cursor: default; }
  .detail .vcard:hover { transform: none; box-shadow: none; }
  .d-info { display: flex; flex-direction: column; min-width: 0; padding: 0 6px 0 0; }
  .d-info p { font: 400 12.5px/1.45 var(--font-display); color: var(--text); }
  .d-addons { display: flex; align-items: center; gap: 8px; margin: 10px 0 12px; }
  .d-addons h3 { font: 600 20px var(--font-display); margin-right: 4px; }
  .tile { position: relative; width: 32px; height: 32px; border-radius: 7px; background: var(--tile); display: grid; place-items: center; font-size: 16px; }
  .tile:hover { background: #34373c; }
  .tile:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .tile[aria-pressed="true"]::after { content: ""; position: absolute; top: -3px; right: -3px; width: 9px; height: 9px; border-radius: 50%; background: var(--on); box-shadow: 0 0 0 2px #0c0c0c; }
  .pick { align-self: flex-start; margin-top: auto; height: 32px; padding: 0 12px; background: var(--accent); color: #fff; border-radius: 6px; font: 700 14px var(--font-display); letter-spacing: .2px; transition: filter .15s; }
  .pick:hover { filter: brightness(1.1); }
  .d-note { margin-top: 6px; min-height: 14px; font: 500 11px var(--font-display); color: #9a9a9a; }
</style>
