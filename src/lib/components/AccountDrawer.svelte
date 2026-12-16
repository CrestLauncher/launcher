<script>
  import { posedSkin } from "../posedSkin.js";
  import { scrollbar } from "../scrollbar.js";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import * as api from "../api.js";
  import { accounts, activeAccountId, refreshAccounts, toast } from "../stores.js";

  // The parent (App.svelte) closes the drawer by removing it from the DOM.
  // (A callback prop, not createEventDispatcher: the old build never
  // delivered the event, so the Close button did nothing.)
  let { onclose = () => {} } = $props();

  let nameInput = $state("");
  let formOpen = $state(false);
  let msg = $state("");
  let msgInfo = $state(false);
  let sureTimers = {}; // account id -> timeout
  let sureId = $state(null); // account currently asking "Sure?"
  let editingId = $state(null); // account id being renamed (offline only)
  let editName = $state("");

  // Microsoft device-code login state
  let ms = $state({ handle: null, userCode: "", uri: "", status: "idle", error: "" });
  let pollTimer = null;

  function say(text, info = false) {
    msg = text;
    msgInfo = info;
  }

  async function submitOffline(e) {
    e.preventDefault();
    const n = nameInput.trim();
    if (!/^[A-Za-z0-9_]{3,16}$/.test(n)) return say("Use 3 to 16 letters, numbers or underscores.");
    try {
      const a = await api.addOffline(n);
      nameInput = "";
      formOpen = false;
      say("");
      await refreshAccounts();
      activeAccountId.set(a.id);
      toast(`Offline account ${n} added`, "ok");
    } catch (err) {
      say(err?.message || String(err));
    }
  }

  async function startMicrosoft() {
    try {
      const r = await api.beginMicrosoft();
      ms = { handle: r.handle, userCode: r.userCode, uri: r.verificationUri, status: "pending", error: "" };
      say(`Go to ${r.verificationUri} and enter code ${r.userCode}`, true);
      pollTimer = setInterval(pollMs, 5000);
    } catch (err) {
      say(err?.message || String(err));
    }
  }

  async function pollMs() {
    if (!ms.handle) return;
    try {
      const r = await api.pollMicrosoft(ms.handle);
      if (r.status === "done") {
        clearInterval(pollTimer);
        pollTimer = null;
        await refreshAccounts();
        activeAccountId.set(r.account.id);
        toast(`Welcome, ${r.account.name}!`, "ok");
        close();
      } else if (r.status === "error") {
        clearInterval(pollTimer);
        pollTimer = null;
        ms = { ...ms, status: "error", error: r.error || "failed" };
        say(r.error || "Microsoft sign-in failed");
      }
    } catch (e) {
      /* transient network error: keep polling */
    }
  }

  function cancelMs() {
    if (pollTimer) clearInterval(pollTimer);
    pollTimer = null;
    if (ms.handle) api.cancelMicrosoft(ms.handle).catch(() => {});
    ms = { handle: null, userCode: "", uri: "", status: "idle", error: "" };
    say("");
  }

  async function copyMsCode() {
    try {
      await navigator.clipboard.writeText(ms.userCode);
    } catch {
      const ta = document.createElement("textarea");
      ta.value = ms.userCode;
      document.body.appendChild(ta);
      ta.select();
      try { document.execCommand("copy"); } catch {}
      ta.remove();
    }
    toast("Code copied", "ok");
  }

  function startEdit(a) {
    editingId = a.id;
    editName = a.name;
  }
  async function saveEdit(e, a) {
    e.preventDefault();
    const n = editName.trim();
    if (!/^[A-Za-z0-9_]{3,16}$/.test(n)) return say("Use 3 to 16 letters, numbers or underscores.");
    try {
      await api.renameAccount(a.id, n);
      editingId = null;
      say("");
      await refreshAccounts();
      toast(`Renamed to ${n}`, "ok");
    } catch (err) {
      say(err?.message || String(err));
    }
  }

  async function select(id) {
    try {
      await api.selectAccount(id);
      activeAccountId.set(id);
      await refreshAccounts();
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }

  // Two-step delete: first click asks "Sure?", second click (within 2.5s) deletes.
  // After deleting the active account the chip falls back to Guest
  // (account.html: paintUser shows Guest when nothing is selected).
  function del(id) {
    if (sureId !== id) {
      sureId = id;
      clearTimeout(sureTimers[id]);
      sureTimers[id] = setTimeout(() => (sureId = null), 2500);
      return;
    }
    sureId = null;
    clearTimeout(sureTimers[id]);
    api
      .deleteAccount(id)
      .then(async () => {
        if ($activeAccountId === id) activeAccountId.set(null);
        await refreshAccounts();
        toast("Account deleted", "info");
      })
      .catch((e) => toast(e?.message || String(e), "error"));
  }

  function close() {
    cancelMs();
    onclose();
  }

  // Full-body preview of the account's applied skin: the posed 3D
  // snapshot captured at apply time first, then the frontal render /
  // stored texture, then a local Steve pose. (Snapshot errors fall
  // back to the frontal render, whose errors fall back to Steve.)
  const DEFAULT_BODY = "/assets/avatars/steve.png";
  // Skins applied in-app are raw textures, so render them posed here.
  let posedBodies = $state({});
  $effect(() => {
    for (const { skinUrl } of $accounts) {
      if (!skinUrl?.startsWith("data:")) continue;
      posedSkin(skinUrl, async () => skinUrl)
        .then((url) => (posedBodies[skinUrl] = url))
        .catch(() => {});
    }
  });
  function bodySrcInner(a) {
    if (a.skinUrl?.startsWith("data:")) return posedBodies[a.skinUrl] || DEFAULT_BODY;
    const id = (a.skinSourceUuid || (a.kind !== "Offline" && a.skinUrl ? a.uuid : null))?.replaceAll("-", "");
    return id ? `https://visage.surgeplay.com/full/512/${id}` : a.skinUrl || DEFAULT_BODY;
  }
  function bodySrc(a) {
    // Ignore legacy file:// previews (fbdd-era): the webview cannot
    // load them; the posed render from the stored texture is used.
    const preview = a.skinPreviewUrl?.startsWith("data:") ? a.skinPreviewUrl : null;
    return preview || bodySrcInner(a);
  }
  function bodyFallback(e, a) {
    const el = e.currentTarget;
    if (!el.dataset.fb) {
      el.dataset.fb = "1";
      const inner = bodySrcInner(a);
      if (inner && inner !== el.src) {
        el.src = inner;
      } else {
        el.dataset.fb = "2";
        el.src = DEFAULT_BODY;
      }
    } else if (el.dataset.fb === "1") {
      el.dataset.fb = "2";
      el.src = DEFAULT_BODY;
    }
  }

  // Escape closes the drawer (not keyboard navigation); while a
  // Microsoft sign-in is pending it cancels the sign-in instead.
  onMount(() => {
    const off = (e) => {
      if (e.key !== "Escape") return;
      if (ms.status === "pending") cancelMs();
      else close();
    };
    window.addEventListener("keydown", off);
    return () => {
      window.removeEventListener("keydown", off);
      if (pollTimer) clearInterval(pollTimer);
    };
  });

  // account.html fmt(): d/m/yyyy h:mm<AM|PM> with the meridiem in <small>.
  function fmt(iso) {
    const d = new Date(iso);
    if (isNaN(d)) return iso;
    const p = (n) => String(n).padStart(2, "0");
    let h = d.getHours();
    const ap = h >= 12 ? "PM" : "AM";
    h = h % 12 || 12;
    return `${p(d.getDate())}/${p(d.getMonth() + 1)}/${d.getFullYear()} ${h}:${p(d.getMinutes())}<small>${ap}</small>`;
  }
</script>

<div class="drawer-root">
  <button type="button" class="backdrop" aria-label="Close accounts" onclick={close}></button>
  <div class="drawer" aria-label="Accounts">
    <div class="d-head">
      <h2 id="d-title">Accounts List</h2>
      <button class="d-close" onclick={close}>
        <Icon name="X" />Close
      </button>
    </div>

    <div class="d-list" use:scrollbar>
      {#if !$accounts.length}
        <div class="d-empty">No accounts yet. Add a Microsoft or offline account below.</div>
      {/if}
      {#each $accounts as a, i (a.id)}
        <article class="acct" style={`animation-delay:${Math.min(i * 45, 225)}ms`} data-id={a.id}>
          <div class="skin">
            {#key bodySrc(a)}<img src={bodySrc(a)} alt={a.name} loading="lazy" onerror={(e) => bodyFallback(e, a)} />{/key}
          </div>
          <div class="info">
            {#if editingId === a.id}
              <form class="offline-form edit-form" onsubmit={(e) => saveEdit(e, a)}>
                <input aria-label="Username" maxlength="16" spellcheck="false" bind:value={editName} />
                <button type="submit" class="go">Save</button>
                <button type="button" onclick={() => (editingId = null)}>Cancel</button>
              </form>
            {:else}
              <div class="nm" title={a.name}>{a.name}</div>
            {/if}
            <div class="kind">{a.kind}</div>
            <div class="when">Created: {@html fmt(a.created)}</div>
            <div class="when">Last Used: {@html fmt(a.used)}</div>
            <div class="btns">
              <button
                class="sel"
                aria-pressed={a.id === $activeAccountId}
                onclick={() => select(a.id)}
                >{a.id === $activeAccountId ? "Selected" : "Select"}</button>
              {#if a.kind === "Offline"}
                <button class="edit" onclick={() => startEdit(a)} title="Edit username">Edit</button>
              {/if}
              <button class="del" class:sure={sureId === a.id} onclick={() => del(a.id)}>
                {sureId === a.id ? "Sure?" : "Delete"}
              </button>
            </div>
          </div>
        </article>
      {/each}
    </div>

    <div class="d-add">
      <div class="form-msg" class:info={msgInfo}>{msg}</div>

      {#if formOpen}
        <form class="offline-form" onsubmit={submitOffline}>
          <input
            id="offline-name"
            maxlength="16"
            placeholder="Enter username"
            autocomplete="off"
            spellcheck="false"
            aria-label="Offline username"
            bind:value={nameInput}
          />
          <button type="submit" class="go">Add</button>
          <button type="button" onclick={() => { formOpen = false; say(""); }}>Cancel</button>
        </form>
      {/if}

      {#if ms.status === "pending"}
        <button id="add-ms" disabled>Waiting for Microsoft sign-in…</button>
      {:else}
        <button id="add-ms" onclick={startMicrosoft}><Icon name="Plus" />Add Microsoft Account</button>
      {/if}
      <button
        id="add-offline"
        onclick={() => (formOpen = true)}>Add Offline Account</button>
    </div>
  </div>
</div>

{#if ms.status === "pending"}
  <div class="ms-root" role="dialog" aria-modal="true" aria-label="Sign in with Microsoft">
    <button type="button" class="ms-backdrop" aria-label="Cancel sign-in" onclick={cancelMs}></button>
    <div class="ms-panel">
      <div class="ms-head">
        <h3>Sign in with Microsoft</h3>
        <button type="button" class="ms-x" aria-label="Cancel sign-in" onclick={cancelMs}>
          <Icon name="X" />
        </button>
      </div>
      <ol class="ms-steps">
        <li>Open the Microsoft sign-in page.</li>
        <li>Enter this code when asked.</li>
        <li>Finish signing in — this window closes on its own.</li>
      </ol>
      <div class="ms-bigcode">{ms.userCode}</div>
      <div class="ms-actions">
        <button type="button" class="ms-copy" onclick={copyMsCode}>Copy code</button>
        <a class="ms-open" href={ms.uri} target="_blank" rel="noreferrer">Open Microsoft sign-in</a>
      </div>
      <p class="ms-note">Microsoft requires the sign-in itself to happen in your browser — your password never touches the launcher.</p>
      <div class="ms-wait"><span class="ms-spin" aria-hidden="true"></span>Waiting for sign-in…</div>
      <div class="ms-btns">
        <button type="button" class="ms-cancel" onclick={cancelMs}>Cancel sign-in</button>
      </div>
    </div>
  </div>
{/if}

<style>
  :global(:root) { --card2: #111111; --btn: #202020; --ok-dim: #1c1c1c; }

  .drawer-root {
    position: fixed; inset: 0; z-index: 60;
  }
  .backdrop { position: absolute; inset: 0; background: rgba(0, 0, 0, .45); cursor: default; }
  .drawer {
    position: absolute; top: 10px; right: 10px; bottom: 10px; width: min(405px, calc(100vw - 10px));
    display: flex; flex-direction: column; gap: 10px; padding: 8px 10px 12px 14px;
    background: #060606; border-radius: 10px; overflow: hidden; box-shadow: -14px 0 40px rgba(0,0,0,.6);
    animation: slide-in .16s ease-out backwards;
  }
  @keyframes slide-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) { .drawer { animation: none; } }
  .drawer:focus { outline: 0; }
  .d-head { display: flex; align-items: center; justify-content: space-between; min-height: 52px; }
  .d-head h2 { font: 600 27px var(--font-ui); letter-spacing: -.2px; }
  .d-close { display: flex; align-items: center; gap: 8px; height: 38px; padding: 0 14px; background: var(--card2); border-radius: 8px; font: 600 19px var(--font-ui); transition: background .15s, transform .15s; }
  .d-close:hover { background: #1a1a1a; }
  .d-close :global(svg) { width: 16px; height: 16px; }

  .d-list { flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 12px; padding-right: 8px; }
  .acct {
    flex: none; display: grid; grid-template-columns: 96px minmax(0, 1fr); gap: 8px;
    background: var(--card2); border-radius: 8px; padding: 6px 8px 8px 6px; min-height: 142px;
    animation: acct-in .16s ease-out backwards;
    transition: background .15s, transform .15s;
  }
  .acct:hover { background: #151515; }
  @keyframes acct-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .acct .skin { align-self: stretch; display: grid; place-items: center; overflow: hidden; }
  .acct .skin img { height: 100%; max-height: 134px; width: auto; max-width: 100%; object-fit: contain; }
  .acct .info { min-width: 0; display: flex; flex-direction: column; }
  .acct .nm { font: 600 20px/1.25 var(--font-ui); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; margin-top: 2px; }
  .acct .kind { font: 500 14px/1.45 var(--font-ui); }
  .acct .when { font: 500 13px/1.5 var(--font-ui); color: var(--text); }
  .acct .when :global(small) { font-size: 9px; }
  .acct .btns { margin-top: auto; display: flex; justify-content: space-between; align-items: center; padding-top: 6px; }
  .acct .btns button { height: 22px; padding: 0 9px; border-radius: 4px; font: 600 12px var(--font-ui); color: var(--text); background: var(--btn); transition: background .15s, filter .15s, transform .15s; }
  .acct .btns .sel:hover { background: #2a2a2a; }
  .acct .btns .sel[aria-pressed="true"] { font-weight: 500; background: var(--ok-dim); color: #d9d9d9; cursor: default; }
  .acct .btns .del { background: var(--danger); padding: 0 14px; font-size: 13px; }
  .acct .btns .del:hover { filter: brightness(1.12); }
  .acct .btns .del.sure { background: #8f2d2a; box-shadow: 0 0 0 2px var(--danger); animation: sure-pulse .7s ease-in-out infinite alternate; }
  @keyframes sure-pulse {
    from { transform: scale(1); }
    to   { transform: scale(1.05); }
  }
  .d-empty { padding: 30px 8px; text-align: center; color: var(--text-mute); font: 500 14px var(--font-ui); }

  .d-add { display: flex; flex-direction: column; gap: 8px; }
  .d-add > button { display: flex; align-items: center; justify-content: center; gap: 10px; height: 46px; background: var(--card2); border-radius: 10px; font: 600 22px var(--font-ui); transition: background .15s, transform .15s; }
  .d-add > button:hover { background: #1a1a1a; }
  .d-add :global(svg) { width: 28px; height: 28px; }
  .offline-form { display: flex; gap: 6px; padding: 6px; background: var(--card2); border-radius: 10px; animation: form-in .14s ease-out backwards; }
  @keyframes form-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .offline-form input { flex: 1; min-width: 0; height: 36px; padding: 0 12px; background: var(--btn); border: 0; border-radius: 6px; outline: 0; font: 500 16px var(--font-ui); color: var(--text); }
  .offline-form button { height: 36px; padding: 0 14px; border-radius: 6px; font: 600 15px var(--font-ui); background: var(--btn); }
  .offline-form button.go { background: var(--accent); color: #fff; }
  .edit-form { margin: 2px 0 4px; padding: 4px; }
  .edit-form input { height: 30px; font-size: 14px; }
  .edit-form button { height: 30px; padding: 0 10px; font-size: 13px; }

  .form-msg { min-height: 16px; padding: 0 6px; font: 500 12px var(--font-ui); color: var(--danger); }
  .form-msg.info { color: var(--text-dim); }

  /* Microsoft sign-in modal (Option A): launcher-styled shell around
     the device-code flow; the actual credential entry happens in the
     system browser (Microsoft forbids embedded webviews for auth). */
  .ms-root { position: fixed; inset: 0; z-index: 70; display: grid; place-items: center; }
  .ms-backdrop { position: absolute; inset: 0; width: 100%; height: 100%; background: rgba(0, 0, 0, .55); border: 0; cursor: default; }
  .ms-panel {
    position: relative; width: min(460px, 92vw); max-height: 82vh;
    display: flex; flex-direction: column; gap: 12px;
    background: #0a0a0a; border: 1px solid #262626; border-radius: 12px;
    box-shadow: 0 18px 50px rgba(0, 0, 0, .6); padding: 18px 20px 16px;
  }
  .ms-head { display: flex; align-items: center; justify-content: space-between; }
  .ms-head h3 { font: 600 20px var(--font-ui); color: var(--text); margin: 0; }
  .ms-x { width: 30px; height: 30px; display: grid; place-items: center; color: var(--text-dim); background: none; border: 0; cursor: pointer; }
  .ms-x :global(svg) { width: 16px; height: 16px; }
  .ms-steps { margin: 0; padding-left: 20px; font: 500 13px/1.6 var(--font-ui); color: var(--text-dim); }
  .ms-bigcode {
    background: var(--card2); border: 1px solid #262626; border-radius: 10px; padding: 16px 10px;
    text-align: center; font: 700 34px var(--font-mono); letter-spacing: 6px; color: var(--accent);
    animation: ms-pulse 1.6s ease-in-out infinite;
  }
  @keyframes ms-pulse {
    0%, 100% { opacity: 1; }
    50% { opacity: .62; }
  }
  .ms-actions { display: flex; gap: 10px; }
  .ms-copy, .ms-open {
    flex: 1; height: 40px; border-radius: 8px; display: inline-flex; align-items: center; justify-content: center;
    font: 600 14px var(--font-ui); cursor: pointer; text-decoration: none;
  }
  .ms-copy { background: #171717; border: 1px solid #2a2a2a; color: var(--text); }
  .ms-copy:hover { background: #202020; }
  .ms-open { background: var(--accent); border: 1px solid var(--accent); color: #fff; }
  .ms-open:hover { filter: brightness(1.1); }
  .ms-note { margin: 0; font: 500 12px/1.5 var(--font-ui); color: var(--text-dim); }
  .ms-wait { display: flex; align-items: center; justify-content: center; gap: 8px; font: 600 13px var(--font-ui); color: var(--text); }
  .ms-spin {
    width: 14px; height: 14px; border-radius: 50%; flex: none;
    border: 2px solid #2a2a2a; border-top-color: var(--accent);
    animation: ms-rotate .8s linear infinite;
  }
  @keyframes ms-rotate { to { transform: rotate(360deg); } }
  .ms-btns { display: flex; justify-content: flex-end; }
  .ms-cancel { height: 34px; padding: 0 16px; border-radius: 8px; border: 1px solid #2a2a2a; background: #171717; color: var(--text); font: 600 13px var(--font-ui); cursor: pointer; }
  .ms-cancel:hover { background: #202020; }
  @media (prefers-reduced-motion: reduce) { .ms-bigcode, .ms-spin { animation: none; } }
</style>
