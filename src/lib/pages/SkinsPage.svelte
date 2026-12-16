<script>
  import { scrollbar } from "../scrollbar.js";
  import { onMount, onDestroy } from "svelte";
  import Icon from "../components/Icon.svelte";
  import * as api from "../api.js";
  import { posedSkin } from "../posedSkin.js";
  import { get } from "svelte/store";
  import { toast, refreshAccounts, activeAccountId } from "../stores.js";

  const TABS = ["Trending", "Tagged", "New", "Random"];
  // SkinMC catalog tags (backend validates against the same list).
  const TAGS = ["animal", "black", "black-hair", "blue", "boy", "cat", "cat-ears", "christmas", "cool", "creeper", "cute", "dog", "dream-smp", "duck", "food", "fox", "furry", "girl", "green", "hoodie", "king", "long-hair", "maid", "mask", "onesie", "penguin", "pink", "pokemon", "purple", "red", "scarf", "snowman", "steve", "suit", "sunglasses", "youtuber"];
  let tab = $state("Trending");
  let tagSel = $state("cool");
  let q = $state("");
  let pageNum = $state(1);
  let skins = $state([]);
  let loading = $state(false);

  // 3D full-body preview rendered from the player's UUID (Mojang gives
  // us only the flat texture; Visage renders it back into a model).
  // Falls back to the flat Mojang texture if the render service fails.
  const renderUrl = (s) => s.previewUrl || `https://visage.surgeplay.com/full/512/${s.uuid}`;
  function imgFallback(e, s) {
    const el = e.currentTarget;
    if (!el.dataset.fb) {
      el.dataset.fb = "1";
      if (s.skinUrl) el.src = s.skinUrl;
      else el.style.display = "none";
    } else {
      el.style.display = "none";
    }
  }

  let chosen = $state(null); // index into skins
  let selected = $state(false);

  // Posed grid images, filled in one by one. Until a card's render is
  // ready it shows a skeleton; if rendering fails it uses the flat image.
  let posed = $state({});
  $effect(() => {
    for (const s of skins) {
      if (!s.skinUrl) {
        posed[s.uuid] = renderUrl(s);
        continue;
      }
      // Mojang entries are keyed by texture URL, so a changed skin re-renders.
      posedSkin(s.skinUrl, () => api.skinTexture(s.skinUrl))
        .then((url) => (posed[s.uuid] = url))
        .catch(() => (posed[s.uuid] = renderUrl(s)));
    }
  });

  // Draggable 3D preview (skinview3d, lazily imported so three.js only
  // loads when someone actually opens the preview). Falls back to the
  // static render <img> underneath if WebGL/texture loading fails.
  let stageWrap = $state(null);
  let show3d = $state(false);
  let viewer3d = null;
  let viewerCanvas = null;
  // Fixed logical viewer size. The canvas element is CSS-stretched
  // to fill the pane (object-fit: contain), so window resizes never
  // touch the GL buffers — refitting on resize broke the preview.
  const VIEW_W = 360;
  const VIEW_H = 500;
  // Key of the entry the 3D canvas currently shows (snapshot gating).
  let loadedKey = $state(null);
  function skinKey(e) {
    return `${e?.uuid ?? ""}|${e?.skinUrl ?? ""}|${e?.name ?? ""}`;
  }
  $effect(() => {
    const entry = chosen != null ? skins[chosen] : null;
    show3d = false;
    loadedKey = null;
    if (!entry || !stageWrap) return;
    let cancelled = false;
    (async () => {
      try {
        // Preload the texture as a data URL for Mojang entries: the
        // backend download avoids CORS/texture-generation stalls that
        // left the model blurry until the texture finally arrived.
        // Catalog entries keep their exact SkinMC skin file URL.
        let tex = entry.skinUrl;
        if (!entry.previewUrl && entry.name) {
          try {
            const data = await api.skinFace(entry.name);
            if (data) tex = data;
          } catch {}
        }
        if (tex && !tex.startsWith("data:")) tex = await api.skinTexture(tex);
        if (!tex || cancelled) return;
        const { SkinViewer } = await import("skinview3d");
        if (cancelled || !stageWrap) return;
        if (!viewer3d) {
          viewerCanvas = document.createElement("canvas");
          stageWrap.prepend(viewerCanvas);
          viewer3d = new SkinViewer({ canvas: viewerCanvas, width: VIEW_W, height: VIEW_H, preserveDrawingBuffer: true });
          viewer3d.controls.enablePan = false;
          viewer3d.playerWrapper.rotation.y = -0.45; // angled like the mockup shot
        } else if (viewerCanvas && viewerCanvas.parentElement !== stageWrap) {
          // The preview block is rebuilt when the selection changes; move
          // the existing canvas into the new stage so the model stays visible.
          stageWrap.prepend(viewerCanvas);
        }
        await viewer3d.loadSkin(tex);
        if (cancelled) return;
        // Floating nametag above the head, like in game. Wait for the
        // Minecraft font so the one-shot render uses it (not a fallback).
        try { await document.fonts.load("48px Minecraft", entry.name); } catch {}
        if (cancelled) return;
        viewer3d.nameTag = entry.name;
        // Force full-resolution redraw (composer size can go stale
        // when the viewer was created before the texture arrived).
        viewer3d.pixelRatio = window.devicePixelRatio || 1;
        viewer3d.setSize(VIEW_W, VIEW_H);
        viewer3d.render();
        show3d = true;
        loadedKey = skinKey(entry);
      } catch {
        show3d = false; // static render below stays visible
      }
    })();
    return () => {
      cancelled = true;
    };
  });
  onDestroy(() => {
    viewer3d?.dispose();
    viewer3d = null;
    viewerCanvas = null;
  });

  async function load(forPage = 1) {
    pageNum = forPage;
    loading = true;
    chosen = null;
    selected = false;
    try {
      skins = await api.searchSkins(tab === "Tagged" ? `tagged:${tagSel}` : tab.toLowerCase(), q, forPage);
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

  function pickTag(t) {
    tagSel = t;
    load();
  }

  function pick(i) {
    chosen = i;
    selected = false;
    selectBtnLabel = "Select";
  }

  // Snapshot the posed 3D preview (cropped PNG) so the account drawer
  // shows this pose instead of the flat frontal render.
  function capturePosedPreview() {
    if (!viewerCanvas) return null;
    // Snapshots go to the account drawer (which shows the name as
    // text) — hide the nametag for the capture, then put it back.
    const savedTag = viewer3d?.nameTag ?? null;
    if (viewer3d) {
      viewer3d.nameTag = null;
      viewer3d.render();
    }
    try {
      const tmp = document.createElement("canvas");
      tmp.width = viewerCanvas.width;
      tmp.height = viewerCanvas.height;
      const ctx = tmp.getContext("2d");
      ctx.drawImage(viewerCanvas, 0, 0);
      const img = ctx.getImageData(0, 0, tmp.width, tmp.height).data;
      let minX = tmp.width, minY = tmp.height, maxX = -1, maxY = -1;
      for (let y = 0; y < tmp.height; y++) {
        for (let x = 0; x < tmp.width; x++) {
          if (img[(y * tmp.width + x) * 4 + 3] > 0) {
            if (x < minX) minX = x;
            if (x > maxX) maxX = x;
            if (y < minY) minY = y;
            if (y > maxY) maxY = y;
          }
        }
      }
      if (maxX < 0) {
        if (viewer3d) { viewer3d.nameTag = savedTag; viewer3d.render(); }
        return null;
      }
      const out = document.createElement("canvas");
      out.width = maxX - minX + 1;
      out.height = maxY - minY + 1;
      out.getContext("2d").drawImage(tmp, minX, minY, out.width, out.height, 0, 0, out.width, out.height);
      const url = out.toDataURL("image/png");
      if (viewer3d) { viewer3d.nameTag = savedTag; viewer3d.render(); }
      return url;
    } catch {
      if (viewer3d) { viewer3d.nameTag = savedTag; viewer3d.render(); }
      return null;
    }
  }

  // Select button: "Select" -> click applies -> "Selected" + .done (skins.html)
  let selectBtnLabel = $state("Select");
  let applying = $state(false);
  async function confirm() {
    if (chosen == null || applying) return;
    const s = skins[chosen];
    applying = true;
    try {
      if (!s.skinUrl) throw new Error("This player has no custom skin to apply");
      const targetId = get(activeAccountId);
      // Snapshot BEFORE the (slow) apply, and only when the canvas
      // provably shows this entry — otherwise the drawer would keep
      // a stale/wrong-skin snapshot over the correct posed render.
      const shot = show3d && loadedKey === skinKey(s) ? capturePosedPreview() : null;
      const res = await api.applySkin(s.name, s.skinUrl, targetId);
      if (shot && targetId != null) {
        try { await api.saveSkinPreview(shot, targetId); } catch {}
      }
      await refreshAccounts(); // topbar chip + drawer pick up the new skin
      if (res?.remote === "applied") {
        toast(`Skin applied: ${s.name} — profile updated`, "ok");
      } else if (typeof res?.remote === "string" && res.remote.startsWith("expired")) {
        toast(`Skin saved locally. Profile update failed — sign in again and re-apply. (${res.remote})`, "error");
      } else if (typeof res?.remote === "string" && res.remote !== "offline") {
        toast(`Skin saved locally. Profile update failed. (${res.remote})`, "error");
      } else {
        toast(`Skin applied: ${s.name}`, "ok");
      }
      const appliedOk =
        res?.remote === "applied" || res?.remote === "offline" || res?.remote == null;
      selected = appliedOk;
      selectBtnLabel = appliedOk ? "Selected" : "Select";
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      applying = false;
    }
  }
</script>

<section class="browser" aria-label="Browse skins">
  <div class="toolbar">
    <button class="tagbtn" title="Browse skins by tag" aria-pressed={tab === "Tagged"} onclick={() => setTab("Tagged")}>Filter by Tags...</button>
    <label class="search">
      <Icon name="Search" />
      <input type="search" placeholder="Search by username..." autocomplete="off" bind:value={q} />
    </label>
  </div>

  <div class="tabs">
    {#each TABS as t (t)}
      <button aria-pressed={t === tab} onclick={() => setTab(t)}>{t}</button>
    {/each}
  </div>

  {#if tab === "Tagged"}
    <div class="tagrow" aria-label="Skin tags">
      {#each TAGS as t (t)}
        <button aria-pressed={t === tagSel} onclick={() => pickTag(t)}>{t}</button>
      {/each}
    </div>
  {/if}

  <div class="pager">
    <button disabled={pageNum === 1 || loading} onclick={() => load(Math.max(1, pageNum - 1))} aria-label="Previous page">
      <Icon name="Previouspage" />
    </button>
    <span>Page {pageNum}</span>
    <button disabled={loading} onclick={() => load(pageNum + 1)} aria-label="Next page">
      <Icon name="Nextpage" />
    </button>
  </div>

  <div class="grid" class:loading={loading && skins.length} use:scrollbar>
    {#if loading && !skins.length}
      {#each [1, 2, 3, 4, 5, 6] as n (n)}
        <div class="sk sk-skin" aria-hidden="true">
          <span class="sk-line sk-skin-bar"></span>
          <img class="sk-model sk-skin-model" src="/assets/skin-skeleton.svg" alt="" />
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
          {#if posed[s.uuid]}
            <img class="face" src={posed[s.uuid]} alt={s.name} onerror={(e) => imgFallback(e, s)} />
          {:else}
            <img class="sk-model" src="/assets/skin-skeleton.svg" alt="" aria-hidden="true" />
          {/if}
        </div>
        <div class="foot">
          <span>{i + 1}<Icon name="Heart" /></span>
          <span>{s.meta || tab}<Icon name="Star" /></span>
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
            <div class="stage3d" bind:this={stageWrap} class:on={show3d} aria-label="3D skin preview — drag to rotate">
              <img class="bigface" src={renderUrl(skins[chosen])} alt={skins[chosen].name} onerror={(e) => imgFallback(e, skins[chosen])} />
            </div>
            {#if show3d}<span class="drag-hint">drag to rotate · scroll to zoom</span>{/if}
            <small>{skins[chosen].name}</small>
          {:else}
            Select a skin
          {/if}
        </div>
      {/key}
    </div>
    <button class="select-btn" disabled={chosen == null || applying} class:done={selected} onclick={confirm}>
      {applying ? "Applying…" : selected ? "Selected" : "Select"}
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
  .tagbtn:hover { background: #1a1a1a; }
  .tagbtn[aria-pressed="true"] { color: var(--text); background: var(--row, #202020); }
  .tagrow { display: flex; flex-wrap: wrap; gap: 6px; justify-content: center; padding: 0 30px 12px 30px; }
  .tagrow button { padding: 4px 11px; border-radius: 999px; background: var(--card); font: 500 13px var(--font-ui); color: var(--text-mute); transition: background .15s, color .15s; }
  .tagrow button:hover { background: #1a1a1a; color: var(--text); }
  .tagrow button[aria-pressed="true"] { background: var(--accent); color: #fff; }
  .search {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px;
    background: var(--card); border-radius: var(--r-row); padding: 0 14px; height: 42px; color: var(--text-mute);
  }
  .search :global(svg) { width: 18px; height: 18px; flex: none; }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: 0; font: 500 16px var(--font-ui); color: var(--text); }
  .search input::placeholder { color: var(--text-mute); }
  .tabs { display: flex; justify-content: center; gap: 44px; margin: 22px 0 14px; padding-right: 26px; }
  .tabs button {
    position: relative; padding: 2px 4px 6px; font: 600 18px var(--font-ui); color: var(--faint);
    transition: color .15s;
  }
  .tabs button:hover { color: #8a8a8a; }
  .tabs button[aria-pressed="true"] { color: var(--text); }
  .tabs button[aria-pressed="true"]::after {
    content: ""; position: absolute; left: 8px; right: 8px; bottom: 0; height: 3px; border-radius: 2px; background: #f0ede8;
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
    display: grid; grid-template-columns: repeat(6, minmax(0, 1fr)); grid-auto-rows: max-content;
    gap: 22px 22px; align-content: start; align-items: start; container-type: inline-size;
  }
  .empty { grid-column: 1 / -1; text-align: center; padding: 40px 0; color: var(--text-mute); font: 500 15px var(--font-ui); }
  .grid.loading { opacity: .55; pointer-events: none; transition: opacity .18s; }
  .sk-skin { display: flex; flex-direction: column; padding: 10px; gap: 10px; aspect-ratio: 31 / 60; height: calc(((100cqw - 110px) / 6) * 60 / 31); }
  .sk-skin-bar { width: 72%; }
  .sk-skin-model { flex: 1; }
  .sk-model { height: 100%; width: 100%; min-height: 0; object-fit: contain; animation: sk-pulse 1.3s ease-in-out infinite; }
  @keyframes sk-pulse { 0%, 100% { opacity: .55; } 50% { opacity: 1; } }
  .sk-skin-foot { width: 48%; margin-top: auto; }
  .skin {
    position: relative; display: flex; flex-direction: column; text-align: center;
    /* Fixed portrait shape from the mockup at every window size. */
    aspect-ratio: 31 / 60;
    height: calc(((100cqw - 110px) / 6) * 60 / 31);
    background: var(--card); border-radius: 8px 8px 0 0; overflow: hidden; width: 100%;
    transition: background .15s, box-shadow .15s, transform .18s ease-out;
  }
  .skin:hover { background: #151515; }
  .skin[aria-pressed="true"] { box-shadow: inset 0 0 0 1px rgba(240, 237, 232, .35); background: #151515; }
  .skin .name { background: var(--bar); font: 500 15px var(--font-ui); line-height: 27px; height: 27px; color: var(--text); padding: 0 4px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .skin .rank { text-align: left; font: 400 11px var(--font-ui); color: var(--muted); padding: 3px 5px 0; }
  .skin .art { flex: 1; min-height: 0; display: grid; place-items: center; font: 500 15px var(--font-ui); color: var(--text); padding: 0 4px; }
  .skin .art img.face { height: 100%; width: auto; max-width: 100%; object-fit: contain; }
  .skin .foot { display: flex; justify-content: space-between; padding: 0 5px 4px; font: 400 9px var(--font-ui); color: var(--muted); }
  .skin .foot span { display: inline-flex; align-items: center; gap: 2px; }
  .skin .foot :global(svg) { width: 9px; height: 9px; }

  .preview {
    flex: 1; min-height: 0; overflow: hidden; display: flex; flex-direction: column; align-items: center; justify-content: space-between;
    background: var(--panel); border-radius: var(--r-panel); padding: 0 20px 22px;
  }
  .preview .stage { flex: 1; min-height: 0; overflow: hidden; width: 100%; display: grid; place-items: center; text-align: center; font: 600 28px/1.2 var(--font-ui); }
  .preview .stage .stage-pop { width: 100%; height: 100%; min-height: 0; display: grid; grid-template-rows: minmax(0, 1fr) auto auto; justify-items: center; text-align: center; animation: preview-in .22s ease-out both; }
  @keyframes preview-in {
    from { opacity: 0; transform: translateY(6px) scale(.985); }
    to   { opacity: 1; transform: none; }
  }
  .preview .stage .bigface { height: 100%; width: 100%; object-fit: contain; }
  .stage3d { position: relative; width: 100%; height: 100%; min-height: 0; min-width: 0; }
  .stage3d :global(canvas) { display: block; width: 100% !important; height: 100% !important; max-width: 100%; max-height: 100%; object-fit: contain; cursor: grab; }
  .stage3d :global(canvas:active) { cursor: grabbing; }
  .stage3d:not(.on) :global(canvas) { display: none; }
  .stage3d.on .bigface { display: none; }
  .drag-hint { font: 400 11px var(--font-ui); color: var(--text-mute); }
  .preview .stage small { display: block; margin-top: 8px; font: 500 14px var(--font-ui); color: var(--text-mute); }
  .select-btn {
    min-width: 164px; height: 44px; padding: 0 28px; border-radius: var(--r-row); background: var(--bar);
    font: 600 26px var(--font-ui); color: var(--text); transition: background .18s, color .15s, transform .15s;
  }
  .select-btn:not(:disabled):hover { background: #222; }
  .select-btn:disabled { color: var(--faint); cursor: default; background: var(--card); }
  .select-btn.done { background: var(--accent); color: #fff; animation: pop-in .2s ease-out backwards; }
</style>
