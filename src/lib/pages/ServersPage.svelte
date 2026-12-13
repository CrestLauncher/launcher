<script>
  import { scrollbar } from "../scrollbar.js";
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import * as api from "../api.js";
  import { recent, toast } from "../stores.js";

  // ---------- mode menu ----------
  const MODES = ["Cracked", "No Cracked", "All"];
  let mode = $state("Cracked");
  let menuOpen = $state(false);

  function closeMenu() {
    menuOpen = false;
  }
  function pickMode(m) {
    mode = m;
    closeMenu();
    load();
  }

  // ---------- search + pager ----------
  let q = $state("");
  let pageNum = $state(1);

  // ---------- data ----------
  let results = $state([]); // PingResult[]
  let loading = $state(false);

  async function load() {
    pageNum = 1;
    loading = true;
    try {
      const list = await api.browseServers(mode, q);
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

  onMount(() => {
    load();
    // Close the mode menu on outside click.
    const off1 = () => closeMenu();
    window.addEventListener("click", off1);
    return () => {
      window.removeEventListener("click", off1);

    };
  });

  // Client-side paging over the full result list (10 per page). On
  // page 1 the first two entries are the "#1/#2 Played Server" cards.
  const PAGE_SIZE = 10;
  const pageItems = $derived(results.slice((pageNum - 1) * PAGE_SIZE, pageNum * PAGE_SIZE));
  const top = $derived(pageNum === 1 ? pageItems.slice(0, 2) : []);
  const rest = $derived(pageNum === 1 ? pageItems.slice(2) : pageItems);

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

  // Join a server: remember it in recents (with live players/latency info),
  // toast, and let the game connect from there.
  async function join(r) {
    try {
      await api.addRecentServer(
        nameOf(r),
        r.address,
        r.players || "",
        `${r.online ? "Online" : "Offline"}${r.latencyMs ? " • " + r.latencyMs + "ms" : ""}`
      );
      toast(`Joining ${r.address}… launch the game to connect.`, "ok");
      recent.set(await api.recentServers());
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }
</script>

<section class="browser" aria-label="Browse servers">
  <div class="toolbar">
    <button
      class="mode"
      aria-haspopup="true"
      aria-expanded={menuOpen}
      onclick={(e) => { e.stopPropagation(); menuOpen = !menuOpen; }}
    >
      <span>{mode}</span>
      <Icon name="ChevDown" />
    </button>
    {#if menuOpen}
      <div class="menu">
        {#each MODES as m (m)}
          <button aria-pressed={m === mode} onclick={() => pickMode(m)}>{m}</button>
        {/each}
      </div>
    {/if}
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

  {#if showAdd}
    <form class="addform" onsubmit={submitAdd}>
      <input aria-label="Server address" placeholder="play.example.net[:port]" spellcheck="false" autocomplete="off" bind:value={newAddr} />
      <input aria-label="Server name (optional)" placeholder="Name (optional)" spellcheck="false" autocomplete="off" bind:value={newName} />
      <button type="submit">Add</button>
      <button type="button" onclick={() => (showAdd = false)}>Cancel</button>
    </form>
  {/if}

  <div class="pager">
    <button disabled={pageNum === 1} onclick={() => (pageNum = Math.max(1, pageNum - 1))} aria-label="Previous page">
      <Icon name="Previouspage" />
    </button>
    <span>Page {pageNum}</span>
    <button disabled={pageNum * PAGE_SIZE >= results.length} onclick={() => (pageNum += 1)} aria-label="Next page">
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
      <div class="empty">No servers match. Try a different name or filter.</div>
    {:else}
      {#if top.length}
        <div class="top">
          {#each top as r, i (r.address)}
            <button class="server list-in" style={`animation-delay:${i * 45}ms`} onclick={() => join(r)} title={`${r.address} — ${players(r)} · ${latency(r)}`}>
              <div class="rank">{i === 0 ? "#1" : "#2"} Played Server</div>
              <div class="banner">{#if r.favicon}<img src={r.favicon} alt="" />{:else}<Icon name="Image" />{/if}</div>
              <div class="row">
                <span class="logo">{#if r.favicon}<img src={r.favicon} alt="" />{:else}<Icon name="Image" />{/if}</span>
                <span class="meta">
                  <span>{nameOf(r)}</span>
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
            <button class="server list-in" style={`animation-delay:${Math.min((i + 2) * 40, 280)}ms`} onclick={() => join(r)} title={`${r.address} — ${players(r)} · ${latency(r)}`}>
              <div class="rank">{authLabel(r)}</div>
              <div class="banner">{#if r.favicon}<img src={r.favicon} alt="" />{:else}<Icon name="Image" />{/if}</div>
              <div class="row">
                <span class="logo">{#if r.favicon}<img src={r.favicon} alt="" />{:else}<Icon name="Image" />{/if}</span>
                <span class="meta">
                  <span>{nameOf(r)}</span>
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
  :global(:root) { --tile: #636363; --tile-hi: #6e6e6e; --tile-icon: #bababa; --faint: #454545; }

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
  .menu {
    position: absolute; z-index: 5; top: 48px; left: 44px; min-width: 150px; padding: 4px;
    background: var(--card); border: 1px solid #202020; border-radius: var(--r-row); box-shadow: 0 10px 30px rgba(0,0,0,.6);
    animation: menu-in .14s ease-out;
  }
  .menu button { display: block; width: 100%; text-align: left; padding: 7px 10px; border-radius: 5px; font: 500 15px var(--font-ui); color: #a7a7a7; }
  .menu button:hover { background: #202020; color: var(--text); }
  .menu button[aria-pressed="true"] { color: var(--text); }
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
  .server .banner { flex: 1; display: grid; place-items: center; color: var(--tile-icon); }
  .server .banner :global(svg) { width: 76px; height: 76px; }
  .server .banner img { image-rendering: pixelated; max-width: 100%; max-height: 100%; }
  .rest .server { padding-top: 12px; }
  .rest .server .banner :global(svg) { width: 78px; height: 78px; }
  .server .row { display: flex; align-items: center; gap: 8px; }
  .server .logo { width: 38px; height: 38px; border-radius: 7px; background: rgba(255,255,255,.14); color: #d0d0d0; display: grid; place-items: center; flex: none; overflow: hidden; }
  .server .logo :global(svg) { width: 22px; height: 22px; }
  .server .logo img { width: 100%; height: 100%; image-rendering: pixelated; }
  .server .meta { min-width: 0; font: 400 12px/1.5 var(--font-ui); color: var(--text); text-align: left; }
  .server .meta span { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .empty { padding: 40px 0; text-align: center; color: var(--text-mute); font: 500 15px var(--font-ui); }
</style>
