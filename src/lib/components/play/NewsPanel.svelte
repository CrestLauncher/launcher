<script>
  import { scrollbar } from "../../scrollbar.js";
  import Icon from "../Icon.svelte";

  let { newsEntries = [], newVersionNotice = null, linkifyText } = $props();

  let newsIdx = $state(0);
  const newsIndexSafe = $derived(
    newsEntries.length ? Math.min(Math.max(newsIdx, 0), newsEntries.length - 1) : 0
  );
  const newsEntry = $derived(newsEntries[newsIndexSafe] || null);
</script>

<section class="col">
  <h2>Latest News</h2>
  <div class="panel news">
    <div class="news-head">
      {#if newVersionNotice}
        <div class="release-note" role="status">
          <Icon name="Play" />
          <span>{newVersionNotice}</span>
        </div>
      {/if}
      {#if newsEntry}
        <div class="entry-head">
          <span class="entry-date">{newsEntry.date}</span>
          <div class="pager">
            <button aria-label="Newer" disabled={newsIndexSafe <= 0} onclick={() => (newsIdx = Math.max(0, newsIndexSafe - 1))}><Icon name="Newer" /></button>
            <button aria-label="Older" disabled={newsIndexSafe >= newsEntries.length - 1} onclick={() => (newsIdx = Math.min(newsEntries.length - 1, newsIndexSafe + 1))}><Icon name="Older" /></button>
          </div>
        </div>
        <h3 class="entry-title">{newsEntry.title}</h3>
      {/if}
    </div>
    {#if newsEntry}
      <div class="news-body" use:scrollbar>
        <div class="body">
          {#each newsEntry.body as p (p)}<p>{@html linkifyText(p)}</p>{/each}
        </div>
      </div>
    {:else}
      <div class="sk-lines" aria-hidden="true">
        <span class="sk-line" style="width: 34%"></span>
        <span class="sk-line" style="width: 76%"></span>
        <span class="sk-line" style="width: 92%"></span>
        <span class="sk-line" style="width: 88%"></span>
        <span class="sk-line" style="width: 54%"></span>
      </div>
      <span class="sr-only" role="status">Loading news…</span>
    {/if}
  </div>
</section>

<style>
  .col { display: flex; flex-direction: column; min-height: 0; }
  .col > h2 {
    font-size: 24px; font-weight: 700; line-height: 1; letter-spacing: .3px;
    margin-bottom: 14px; text-transform: uppercase;
  }
  .panel.news {
    flex: 1; min-height: 0; display: flex; flex-direction: column; overflow: hidden;
    background: var(--panel); border-radius: var(--r-panel); padding: 14px;
  }
  .news-head { flex: none; }
  .news-body { flex: 1; min-height: 0; overflow: auto; }
  .entry-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px; }
  .entry-date { font-size: 13px; font-weight: 600; color: var(--text-dim); letter-spacing: .3px; }
  .pager { display: flex; gap: 12px; }
  .pager button { width: 22px; height: 22px; color: var(--text); }
  .pager button:disabled { color: #444; cursor: default; }
  .pager :global(svg) { width: 22px; height: 22px; }
  .entry-title { font-size: 22px; font-weight: 600; line-height: 1.1; margin: 4px 0 8px 12px; }
  .body p { font-size: 13px; line-height: 1.4; font-weight: 500; margin-bottom: 14px; }
  .sk-lines { display: flex; flex-direction: column; gap: 12px; padding: 6px 2px; }
  .release-note {
    display: flex; align-items: center; gap: 8px; margin-bottom: 10px; padding: 8px 10px;
    background: var(--accent-soft); border-left: 3px solid var(--accent); border-radius: 0 6px 6px 0;
    font: 500 12.5px/1.4 var(--font-ui); color: var(--text);
  }
  .release-note :global(svg) { width: 14px; height: 14px; color: var(--accent); flex: none; }
</style>
