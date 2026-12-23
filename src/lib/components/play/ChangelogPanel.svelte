<script>
  import { scrollbar } from "../../scrollbar.js";
  import Icon from "../Icon.svelte";

  let { changelogs = [], linkifyText } = $props();

  let changelogIdx = $state(0);
  const changelogIndexSafe = $derived(
    changelogs.length ? Math.min(Math.max(changelogIdx, 0), changelogs.length - 1) : 0
  );
  const changelog = $derived(changelogs[changelogIndexSafe] || null);
  const changelogNote = $derived(changelog?.body?.find((b) => b.startsWith("Not an official")) || "");
  const changelogItems = $derived((changelog?.body || []).filter((b) => !b.startsWith("Not an official")));
</script>

<section class="col">
  <h2>Changelog</h2>
  <div class="panel changelog">
    {#if changelog}
      <div class="changelog-head">
        <div class="entry-head">
          <span class="entry-date">{changelog.date}</span>
          <div class="pager">
            <button aria-label="Newer" disabled={changelogIndexSafe <= 0} onclick={() => (changelogIdx = Math.max(0, changelogIndexSafe - 1))}><Icon name="Newer" /></button>
            <button aria-label="Older" disabled={changelogIndexSafe >= changelogs.length - 1} onclick={() => (changelogIdx = Math.min(changelogs.length - 1, changelogIndexSafe + 1))}><Icon name="Older" /></button>
          </div>
        </div>
        <h3 class="entry-title">{changelog.title}</h3>
      </div>
      <div class="changelog-body" use:scrollbar>
        {#if changelogNote}<div class="note">{@html linkifyText(changelogNote)}</div>{/if}
        <ul class="changes">
          {#each changelogItems as li (li)}
            <li>{@html li}</li>
          {/each}
        </ul>
      </div>
    {:else}
      <div class="sk-lines" aria-hidden="true">
        <span class="sk-line" style="width: 38%"></span>
        <span class="sk-line" style="width: 90%"></span>
        <span class="sk-line" style="width: 82%"></span>
        <span class="sk-line" style="width: 86%"></span>
      </div>
      <span class="sr-only" role="status">Loading changelog…</span>
    {/if}
  </div>
</section>

<style>
  .col { display: flex; flex-direction: column; min-height: 0; }
  .col > h2 {
    font-size: 24px; font-weight: 700; line-height: 1; letter-spacing: .3px;
    margin-bottom: 14px; text-transform: uppercase;
  }
  .panel.changelog {
    flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: hidden;
    background: var(--panel); border-radius: var(--r-panel); padding: 14px;
  }
  .changelog-head { flex: none; }
  .changelog-body { flex: 1; min-height: 0; overflow: auto; }
  .entry-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px; }
  .entry-date { font-size: 13px; font-weight: 600; color: var(--text-dim); letter-spacing: .3px; }
  .pager { display: flex; gap: 12px; }
  .pager button { width: 22px; height: 22px; color: var(--text); }
  .pager button:disabled { color: #444; cursor: default; }
  .pager :global(svg) { width: 22px; height: 22px; }
  .entry-title { font-size: 20px; font-weight: 500; line-height: 1.1; margin: 4px 0 8px 0; }
  .note {
    margin: 8px 0 14px; padding: 8px 12px;
    background: var(--accent-soft); border-left: 3px solid var(--accent);
    font-size: 12px; line-height: 1.4; font-style: italic; color: #cfc6b6;
    border-radius: 0 6px 6px 0;
  }
  .changes { list-style: none; }
  .changes li {
    position: relative; padding-left: 16px; margin-bottom: 12px;
    font-size: 12px; line-height: 1.4; font-weight: 500;
  }
  .changes li::before {
    content: ""; position: absolute; left: 3px; top: .55em;
    width: 3px; height: 3px; border-radius: 50%; background: var(--text);
  }
  .sk-lines { display: flex; flex-direction: column; gap: 12px; padding: 6px 2px; }
</style>
