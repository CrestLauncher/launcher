<script>
  import { scrollbar } from "../../scrollbar.js";
  import Icon from "../Icon.svelte";
  import * as api from "../../api.js";
  import { recent } from "../../stores.js";

  let recentInfo = $state({}); // address -> {icon, players}
  const iconOf = (s) => s.icon || recentInfo[s.address]?.icon || "";
  const playersOf = (s) => recentInfo[s.address]?.players || s.players || "";
  let lastPingKey = "";
  let copied = $state("");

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
    copied = s.address;
    setTimeout(() => (copied = ""), 1200);
    try {
      await api.addRecentServer(s.name, s.address, s.players || "", s.tags || "", iconOf(s));
      recent.set(await api.recentServers());
    } catch {}
  }
</script>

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
          <span class="count">{copied === s.address ? "Copied" : playersOf(s) || "—"}</span>
        </button>
      {:else}
        <div class="body"><p>No servers yet. Join one in-game and it will show up here.</p></div>
      {/each}
    </div>
  </div>
</section>

<style>
  .col { display: flex; flex-direction: column; min-height: 0; }
  .col > h2 {
    font-size: 24px; font-weight: 700; line-height: 1; letter-spacing: .3px;
    margin-bottom: 14px; text-transform: uppercase;
  }
  .panel {
    flex: 1; min-height: 0; overflow: auto;
    background: var(--panel); border-radius: var(--r-panel); padding: 14px;
  }
  .body p { font-size: 13px; line-height: 1.4; font-weight: 500; margin-bottom: 14px; }
</style>
