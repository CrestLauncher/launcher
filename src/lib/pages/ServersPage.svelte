<script>
  import { scrollbar } from "../scrollbar.js";
  import Icon from "../components/Icon.svelte";
  import * as api from "../api.js";
  import { recent, toast } from "../stores.js";

  // ---------- gamemode tag filter ----------
  // Slugs double as /sort/<Tag>/ path segments on minecraft-server-list.com.
  const TAGS = ["Survival", "SkyBlock", "LifeSteal", "Cobblemon", "Bedwars", "Anarchy", "Prison", "Factions", "RPG", "Pixelmon", "Vanilla", "Towny", "OneBlock", "PvP", "KitPvP", "PvE", "Creative", "Minigames", "Earth"];
  const tagLabel = (t) => (t === "Bedwars" ? "BedWars" : t);
  // Selected gamemode tags (multi-select; empty = All). Multiple
  // tags mean servers carrying ALL of them.
  let tagSel = $state([]);

  function pickTag(t) {
    tagSel = tagSel.includes(t) ? tagSel.filter((x) => x !== t) : [...tagSel, t];
    load(1);
  }
  function pickAll() {
    tagSel = [];
    load(1);
  }

  // ---------- search + pager ----------
  let q = $state("");
  let pageNum = $state(1);

  // ---------- data ----------
  let results = $state([]); // PingResult[]
  let loading = $state(false);

  async function load(forPage = 1) {
    pageNum = forPage;
    loading = true;
    try {
      const list = await api.browseServers(tagSel, q, forPage);
      results = list;
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      loading = false;
    }
  }

  // Debounced search.
  $effect(() => {
    const query = q;
    const t = setTimeout(() => {
      if (query === q) load();
    }, 350);
    return () => clearTimeout(t);
  });

  // (Initial load comes from the debounced search effect above;
  // calling load() on mount too fetched/pinged everything twice.)

  // Server-side paging: each load fetches one listing page. On
  // page 1 the first two entries are the "#1/#2 Played Server" cards.
  const top = $derived(pageNum === 1 ? results.slice(0, 2) : []);
  const rest = $derived(pageNum === 1 ? results.slice(2) : results);

  const nameOf = (r) => r.name || r.address.split(":")[0];
  const authLabel = (r) =>
    r.auth === "cracked" ? "Cracked" : r.auth === "premium" ? "Premium" : "";

  // Add-server form: stores the address as a recent server so it shows
  // up in this browse list (all-mode) and on the home page.
  let showAdd = $state(false);
  let newName = $state("");
  let newAddr = $state("");
  async function submitAdd(e) {
    e.preventDefault();
    const addr = newAddr.trim();
    if (!addr) return;
    try {
      await api.addRecentServer(newName.trim() || addr.split(":")[0], addr, "", "");
      recent.set(await api.recentServers());
      newName = "";
      newAddr = "";
      showAdd = false;
      toast(`Added ${addr}`, "ok");
      load();
    } catch (err) {
      toast(err?.message || String(err), "error");
    }
  }

  // Card meta: two lines like server.html (name, description). Use the
  // MOTD as the description; fall back to version, then players · latency.
  const descOf = (r) =>
    r.motd || r.version || (r.players ? `${r.players} · ${r.latencyMs ? r.latencyMs + "ms" : ""}` : "");

  // Ping display helpers
  const latency = (r) => (r.latencyMs ? `${r.latencyMs}ms` : "—");
  const players = (r) => r.players || "—";
  const playersOnline = (r) => {
    const n = parseInt((r.players || "").split("/")[0], 10);
    return Number.isFinite(n) ? n : null;
  };
  const playersLabel = (r) => {
    const n = playersOnline(r);
    return n == null ? "" : `${new Intl.NumberFormat().format(n)} playing`;
  };

  // Clicking a server card copies its IP (paste it into Minecraft's
  // multiplayer Add Server screen).
  let copied = $state("");
  async function copyIp(r) {
    try {
      await navigator.clipboard.writeText(r.address);
    } catch {
      const ta = document.createElement("textarea");
      ta.value = r.address;
      document.body.appendChild(ta);
      ta.select();
      try { document.execCommand("copy"); } catch {}
      ta.remove();
    }
    copied = r.address;
    setTimeout(() => (copied = ""), 1200);
    // Record as recently played so it shows in the Play page
    // recents panel (backend dedupes by address, newest first).
    try {
      await api.addRecentServer(nameOf(r), r.address, r.players || "", (r.tags || []).join(", "), faviconOf(r));
      recent.set(await api.recentServers());
    } catch {}
  }

  // Server icon: SLP favicon first, listing-site logo as fallback.
  const faviconOf = (r) => r.favicon || r.iconUrl || "";
  function faviconErr(e, r) {
    const el = e.currentTarget;
    if (!el.dataset.fb && r.favicon && r.iconUrl) {
      el.dataset.fb = "1";
      el.src = r.iconUrl;
      return;
    }
    el.remove(); // reveal the placeholder icon underneath
  }
  // Card banner: listing banner first, then SLP favicon, then logo.
  const bannerOf = (r) => r.bannerUrl || r.favicon || r.iconUrl || "";
  function bannerErr(e, r) {
    const el = e.currentTarget;
    const stages = [r.bannerUrl, r.favicon, r.iconUrl].filter(Boolean);
    const idx = Number(el.dataset.stage || 0);
    if (idx + 1 < stages.length) {
      el.dataset.stage = idx + 1;
      el.src = stages[idx + 1];
      return;
    }
    el.remove();
  }

  // Animated banners: the listing's webm (plus mp4 fallback) plays
  // muted/looped only while visible, like the site itself; the
  // static poster stays when reduced-motion is requested.
  const reducedMotion =
    typeof window !== "undefined" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const bannerSources = (r) =>
    r.bannerVideoUrl
      ? [r.bannerVideoUrl, r.bannerVideoUrl.replace(/\.webm(\?|$)/, ".mp4$1")]
      : [];
  function bannerObserver(node) {
    if (reducedMotion) return {};
    const io = new IntersectionObserver(
      (es) => {
        for (const e of es) {
          if (e.isIntersecting && !document.hidden) node.play().catch(() => {});
          else node.pause();
        }
      },
      { rootMargin: "200px 0px" },
    );
    io.observe(node);
    return {
      destroy() {
        io.disconnect();
        node.pause();
      },
    };
  }
</script>

<section class="browser" aria-label="Browse servers">
  <div class="toolbar">
    <label class="search">
      <Icon name="Search" />
      <input
        type="search"
        placeholder="Enter server name..."
        autocomplete="off"
        bind:value={q}
      />
    </label>
    <button type="button" class="mode addbtn" aria-expanded={showAdd} onclick={() => (showAdd = !showAdd)}>
      <Icon name="Plus" /><span>Add Server</span>
    </button>
  </div>

  <div class="tagrow" aria-label="Gamemode tags">
    <button aria-pressed={tagSel.length === 0} onclick={pickAll}>All</button>
    {#each TAGS as t (t)}
      <button aria-pressed={tagSel.includes(t)} onclick={() => pickTag(t)}>{tagLabel(t)}</button>
    {/each}
  </div>

  {#if showAdd}
    <form class="addform" onsubmit={submitAdd}>
      <input aria-label="Server address" placeholder="play.example.net[:port]" spellcheck="false" autocomplete="off" bind:value={newAddr} />
      <input aria-label="Server name (optional)" placeholder="Name (optional)" spellcheck="false" autocomplete="off" bind:value={newName} />
      <button type="submit">Add</button>
      <button type="button" onclick={() => (showAdd = false)}>Cancel</button>
    </form>
  {/if}

  <div class="pager">
    <button disabled={pageNum === 1 || loading} onclick={() => load(pageNum - 1)} aria-label="Previous page">
      <Icon name="Previouspage" />
    </button>
    <span>Page {pageNum}</span>
    <button disabled={loading || !results.length} onclick={() => load(pageNum + 1)} aria-label="Next page">
      <Icon name="Nextpage" />
    </button>
  </div>

  <div class="scroll" class:loading={loading && results.length} use:scrollbar>
    {#if loading && !results.length}
      <div class="top" aria-hidden="true">
        {#each [1, 2] as n (n)}
          <div class="sk sk-server">
            <span class="sk-line" style="width: 46%"></span>
            <span class="sk sk-server-banner"></span>
            <span class="sk-line" style="width: 68%"></span>
            <span class="sk-line" style="width: 52%"></span>
          </div>
        {/each}
      </div>
      <div class="rest" aria-hidden="true">
        {#each [1, 2, 3, 4] as n (n)}
          <div class="sk sk-server">
            <span class="sk-line" style="width: 34%"></span>
            <span class="sk sk-server-banner"></span>
            <span class="sk-line" style="width: 70%"></span>
            <span class="sk-line" style="width: 54%"></span>
          </div>
        {/each}
      </div>
      <span class="sr-only" role="status">Fetching server statuses…</span>
    {:else if !results.length}
      <div class="empty">{q.trim() ? "Sorry, no server could be found matching this search criteria." : "No servers match. Try a different name or filter."}</div>
    {:else}
      {#if top.length}
        <div class="top">
          {#each top as r, i (r.address)}
            <button class="server list-in" style={`animation-delay:${i * 45}ms`} onclick={() => copyIp(r)} title={`${r.address} — ${players(r)} · ${latency(r)}`}>
              <div class="rank">{i === 0 ? "#1" : "#2"} Played Server</div>
              <div class="banner">{#if r.bannerVideoUrl}<video class="banner-img" muted loop playsinline preload="metadata" poster={bannerOf(r) || undefined} use:bannerObserver aria-hidden="true">{#each bannerSources(r) as s (s)}<source src={s} type={s.endsWith(".mp4") ? "video/mp4" : "video/webm"} />{/each}</video>{:else if bannerOf(r)}<img class="banner-img" src={bannerOf(r)} alt="" loading="lazy" onerror={(e) => bannerErr(e, r)} />{:else}<Icon name="Image" />{/if}{#if playersLabel(r)}<span class="players">{playersLabel(r)}</span>{/if}</div>
              {#if r.tags?.length}<div class="tags" title={r.tags.join(", ")}>{r.tags.join(" · ")}</div>{/if}
              <div class="row">
                <span class="logo"><Icon name="Image" />{#if faviconOf(r)}<img src={faviconOf(r)} alt="" loading="lazy" onerror={(e) => faviconErr(e, r)} />{/if}</span>
                <span class="meta">
                  <span>{nameOf(r)}</span>
                  <span class="ip">{copied === r.address ? "Copied" : r.address}</span>
                  <span>{descOf(r)}</span>
                </span>
              </div>
            </button>
          {/each}
        </div>
      {/if}
      {#if rest.length}
        <div class="rest">
          {#each rest as r, i (r.address)}
            <button class="server list-in" style={`animation-delay:${Math.min((i + 2) * 40, 280)}ms`} onclick={() => copyIp(r)} title={`${r.address} — ${players(r)} · ${latency(r)}`}>
              <div class="rank">{authLabel(r)}</div>
              <div class="banner">{#if r.bannerVideoUrl}<video class="banner-img" muted loop playsinline preload="metadata" poster={bannerOf(r) || undefined} use:bannerObserver aria-hidden="true">{#each bannerSources(r) as s (s)}<source src={s} type={s.endsWith(".mp4") ? "video/mp4" : "video/webm"} />{/each}</video>{:else if bannerOf(r)}<img class="banner-img" src={bannerOf(r)} alt="" loading="lazy" onerror={(e) => bannerErr(e, r)} />{:else}<Icon name="Image" />{/if}{#if playersLabel(r)}<span class="players">{playersLabel(r)}</span>{/if}</div>
              {#if r.tags?.length}<div class="tags" title={r.tags.join(", ")}>{r.tags.join(" · ")}</div>{/if}
              <div class="row">
                <span class="logo"><Icon name="Image" />{#if faviconOf(r)}<img src={faviconOf(r)} alt="" loading="lazy" onerror={(e) => faviconErr(e, r)} />{/if}</span>
                <span class="meta">
                  <span>{nameOf(r)}</span>
                  <span class="ip">{copied === r.address ? "Copied" : r.address}</span>
                  <span>{descOf(r)}</span>
                </span>
              </div>
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</section>

<style>
  :global(:root) { --tile: #000000; --tile-hi: #141414; --tile-icon: #bababa; --faint: #454545; }

  .browser {
    flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column;
    background: var(--panel); border-radius: var(--r-panel); padding: 20px 14px 12px 24px;
  }
  .toolbar { display: flex; gap: 10px; padding: 0 40px 0 44px; position: relative; }
  .mode {
    position: relative; display: flex; align-items: center; gap: 12px; height: 42px; padding: 0 14px;
    background: var(--card); border-radius: var(--r-row); font: 600 18px var(--font-ui); color: #a7a7a7; white-space: nowrap;
    transition: background .15s, transform .15s;
  }
  .mode:hover { background: #1a1a1a; }
  .mode :global(svg) { width: 14px; height: 14px; transition: transform .18s ease-out; }
  .mode[aria-expanded="true"] :global(svg) { transform: rotate(180deg); }
  .tagrow { display: flex; flex-wrap: wrap; flex: none; gap: 8px; padding: 12px 40px 0 44px; }
  .tagrow button { flex: none; padding: 5px 12px; border-radius: 999px; background: var(--card); font: 500 13px var(--font-ui); color: var(--text-mute); transition: background .15s, color .15s; }
  .tagrow button:hover { background: #1a1a1a; color: var(--text); }
  .tagrow button[aria-pressed="true"] { background: #2a2a2a; color: var(--text); }
  .search {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px;
    background: var(--card); border-radius: var(--r-row); padding: 0 14px; height: 42px; color: var(--text-mute);
  }
  .search :global(svg) { width: 18px; height: 18px; flex: none; }
  .search input { flex: 1; min-width: 0; background: none; border: 0; outline: 0; font: 500 16px var(--font-ui); color: var(--text); }
  .search input::placeholder { color: var(--text-mute); }
  .addbtn { flex: none; }
  .addbtn :global(svg) { width: 16px; height: 16px; }
  .addform { display: flex; gap: 8px; padding: 12px 40px 0 44px; }
  .addform input { flex: 1; min-width: 0; height: 38px; padding: 0 12px; background: var(--card); border: 0; border-radius: var(--r-row); outline: 0; font: 500 15px var(--font-ui); color: var(--text); }
  .addform input::placeholder { color: var(--text-mute); }
  .addform button { height: 38px; padding: 0 16px; border-radius: var(--r-row); background: var(--card); font: 600 15px var(--font-ui); color: #a7a7a7; flex: none; transition: background .15s, color .15s; }
  .addform button:hover { background: #1a1a1a; color: var(--text); }
  .addform button[type="submit"] { background: var(--accent); color: #fff; }
  .pager { align-self: center; display: flex; align-items: center; gap: 8px; margin: 16px 0 14px; padding: 6px 12px; background: var(--card); border-radius: var(--r-row); }
  .pager span { font: 600 17px var(--font-ui); min-width: 66px; text-align: center; }
  .pager button { width: 18px; height: 18px; color: #909090; display: grid; place-items: center; }
  .pager button:hover { color: var(--text); }
  .pager button:disabled { color: var(--faint); cursor: default; }
  .pager :global(svg) { width: 14px; height: 14px; }
  .scroll {
    flex: 1; min-height: 0; overflow-y: auto; padding: 0 14px 4px 0; display: flex; flex-direction: column; gap: 16px;
  }
  .scroll.loading { opacity: .55; pointer-events: none; transition: opacity .18s; }
  .sk-server { display: flex; flex-direction: column; gap: 12px; padding: 14px; min-height: 100%; }
  .sk-server-banner { height: 74px; flex: 1; }
  .top, .rest { display: grid; gap: 24px; flex: none; }
  .top  { grid-template-columns: repeat(2, minmax(0, 1fr)); grid-auto-rows: 232px; }
  .rest { grid-template-columns: repeat(4, minmax(0, 1fr)); grid-auto-rows: 218px; }
  .server {
    position: relative; display: flex; flex-direction: column; text-align: left; width: 100%;
    background: var(--tile); border-radius: 8px; padding: 10px 14px 12px; overflow: hidden;
    transition: background .15s, box-shadow .15s, transform .18s ease-out;
  }
  .server:hover { background: var(--tile-hi); }
  .server .rank { font: 600 16px var(--font-ui); color: var(--text); line-height: 1.2; min-height: 19px; }
  .server .banner { flex: 1; display: grid; place-items: center; color: var(--tile-icon); position: relative; }
  .server .banner :global(svg) { width: 76px; height: 76px; }
  .server .banner .banner-img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: contain; image-rendering: pixelated; padding: 6px; }
  .server .players { position: absolute; top: 8px; right: 8px; z-index: 1; padding: 3px 8px; border-radius: 999px; border: 1px solid rgba(255, 255, 255, .14); background: rgba(0, 0, 0, .65); color: #f0ede8; font: 600 11px var(--font-ui); white-space: nowrap; }
  .rest .server { padding-top: 12px; }
  .rest .server .banner :global(svg) { width: 78px; height: 78px; }
  .server .tags { padding-top: 6px; font: 500 11px var(--font-ui); color: rgba(240, 237, 232, .55); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .server .row { display: flex; align-items: center; gap: 8px; padding-top: 6px; }
  .server .logo { position: relative; width: 38px; height: 38px; border-radius: 7px; background: rgba(255,255,255,.14); color: #d0d0d0; display: grid; place-items: center; flex: none; overflow: hidden; }
  .server .logo :global(svg) { width: 22px; height: 22px; }
  .server .logo img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; image-rendering: pixelated; }
  .server .meta .ip { color: var(--text-mute); font-family: var(--font-mono); font-size: 11px; }
  .server .meta { min-width: 0; font: 400 12px/1.5 var(--font-ui); color: var(--text); text-align: left; }
  .server .meta span { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { padding: 40px 0; text-align: center; color: var(--text-mute); font: 500 15px var(--font-ui); }
</style>
