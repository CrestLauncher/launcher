<script>
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";

  // Reusable confirm dialog for mod preflight results (updates,
  // missing dependencies, conflicts). Buttons: [{label, value, primary}].
  let { title, lines = [], buttons = [], onchoose = () => {} } = $props();

  function choose(v) {
    onchoose(v);
  }
  function onKey(e) {
    if (e.key !== "Escape") return;
    const cancel = buttons.find((b) => b.value === "cancel");
    if (cancel) choose(cancel.value);
  }
  onMount(() => {
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

<div class="mi-root" role="dialog" aria-modal="true" aria-label={title}>
  <button
    type="button"
    class="mi-backdrop"
    aria-label="Cancel"
    onclick={() => choose(buttons.find((b) => b.value === "cancel")?.value ?? "cancel")}
  ></button>
  <div class="mi-panel">
    <div class="mi-head">
      <h3>{title}</h3>
      <button
        type="button"
        class="mi-x"
        aria-label="Cancel"
        onclick={() => choose(buttons.find((b) => b.value === "cancel")?.value ?? "cancel")}
      >
        <Icon name="X" />
      </button>
    </div>
    <div class="mi-lines">
      {#each lines as line (line)}
        <p>{line}</p>
      {:else}
        <p>No details.</p>
      {/each}
    </div>
    <div class="mi-btns">
      {#each buttons as b (b.value)}
        <button
          type="button"
          class="mi-btn"
          class:primary={b.primary}
          onclick={() => choose(b.value)}
        >
          {b.label}
        </button>
      {/each}
    </div>
  </div>
</div>

<style>
  .mi-root {
    position: fixed; inset: 0; z-index: 90;
    display: grid; place-items: center;
  }
  .mi-backdrop {
    position: absolute; inset: 0; width: 100%; height: 100%;
    background: rgba(0, 0, 0, .55); border: 0; cursor: default;
  }
  .mi-panel {
    position: relative; width: min(540px, 92vw); max-height: 82vh;
    display: flex; flex-direction: column;
    background: #0a0a0a; border: 1px solid #262626; border-radius: 12px;
    box-shadow: 0 18px 50px rgba(0, 0, 0, .6); padding: 18px 20px 16px;
  }
  .mi-head { display: flex; align-items: center; justify-content: space-between; }
  .mi-head h3 { font: 600 20px var(--font-ui); color: var(--text); margin: 0; }
  .mi-x { width: 30px; height: 30px; display: grid; place-items: center; color: var(--text-dim); background: none; border: 0; cursor: pointer; }
  .mi-x :global(svg) { width: 16px; height: 16px; }
  .mi-lines { overflow-y: auto; min-height: 0; margin: 12px 0 4px; display: flex; flex-direction: column; gap: 8px; }
  .mi-lines p { margin: 0; font: 500 13px/1.45 var(--font-ui); color: var(--text-dim); overflow-wrap: anywhere; }
  .mi-btns { display: flex; flex-wrap: wrap; gap: 10px; justify-content: flex-end; margin-top: 16px; }
  .mi-btn {
    height: 38px; padding: 0 18px; border-radius: 8px; border: 1px solid #2a2a2a;
    background: #171717; color: var(--text); font: 600 14px var(--font-ui); cursor: pointer;
  }
  .mi-btn:hover { background: #202020; }
  .mi-btn.primary { background: var(--accent); border-color: var(--accent); color: #fff; }
  .mi-btn.primary:hover { filter: brightness(1.1); }
</style>
