<script>
  import { onMount } from "svelte";
  import Icon from "../components/Icon.svelte";
  import * as api from "../api.js";
  import { scrollbar } from "../scrollbar.js";
  import ModIssuesDialog from "../components/ModIssuesDialog.svelte";
  import { toast, selectedVersion, selectedLoader, selectedAddon, addonDisplay } from "../stores.js";

  const SORTS = ["Relevance", "Downloads", "Follows", "Recently updated", "Newest"];
  const PTYPES = [
    { id: "mod", label: "Mods" },
    { id: "modpack", label: "Modpacks" },
    { id: "datapack", label: "Datapacks" },
    { id: "resourcepack", label: "Resource Packs" },
    { id: "shader", label: "Shaders" },
  ];
  let projType = $state("mod");
  const VIEWS = [5, 10, 20, 50, 100];

  let q = $state("");
  let sort = $state("Relevance");
  let viewCount = $state(20);
  let mods = $state([]);
  let modsEl = $state(null); // scrollable results list (pager scrolls it to top)
  let loading = $state(false);

  // Dropdown menus (styled like the server.html mode menu).
  let sortMenu = $state(false);
  let viewMenu = $state(false);

  // ---------- filter state ----------
  // groups: gameVersions (single), loaders (multi include/exclude),
  // per-type tag groups (multi include/exclude, AND across groups),
  // environments (single, mods only)
  let facets = $state({
    gameVersions: [],
    loaders: [],
    loadersByType: {},
    categories: [],
    tagGroups: {},
    modpackCategories: [],
    resourcePackCategories: [],
    resourcePackFeatures: [],
    resourcePackResolutions: [],
    shaderCategories: [],
    shaderFeatures: [],
    shaderPerformance: [],
    environments: [],
  });
  let gvSel = $state(null); // single
  let loadersOn = $state([]); // included
  let loadersOff = $state([]); // excluded
  let tagOn = $state({}); // groupId -> included values
  let tagOff = $state({}); // groupId -> excluded values
  let envSel = $state("Client");
  let closed = $state({}); // group id -> bool

  let pageNum = $state(1);
  async function load(forPage = 1) {
    pageNum = forPage;
    if (modsEl) modsEl.scrollTop = 0;
    loading = true;
    try {
      mods = await api.searchMods(q, {
        projectType: projType,
        gameVersion: gvSel,
        loaders: showLoaders ? loadersOn : [],
        excludeLoaders: showLoaders ? loadersOff : [],
        // Per-group facets (AND across groups, OR within);
        // exclusions flatten into the backend post-filter.
        facetGroups: Object.values(tagOn).filter((a) => Array.isArray(a) && a.length),
        excludeCategories: Object.values(tagOff).flat(),
        environment: projType === "mod" ? envSel : null,
        sort,
        offset: (forPage - 1) * viewCount,
        limit: viewCount,
      });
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
    }, 350);
    return () => clearTimeout(t);
  });

  // Facet options are {value: slug, label} objects fetched from
  // Modrinth tags; tolerate plain strings from older backends.
  const opt = (x) => (typeof x === "string" ? { value: x, label: x } : x);
  // Each project type has its own loader list (resource packs only
  // have the trivial "minecraft" loader, so their group is hidden).
  const loaderOpts = $derived.by(() => {
    const by = facets.loadersByType?.[projType];
    if (Array.isArray(by)) return by.map(opt);
    return projType === "mod" ? (facets.loaders || []).map(opt) : [];
  });
  const showLoaders = $derived(loaderOpts.length >= 2);
  // Per-type tag filter groups from the backend, with a fallback to
  // the flat legacy fields for older backends.
  const tagGroups = $derived.by(() => {
    const tg = facets.tagGroups?.[projType];
    if (Array.isArray(tg) && tg.length) {
      return tg.map((g) => ({ ...g, options: (g.options || []).map(opt) }));
    }
    const grp = (id, label, opts) => ({ id, label, options: (opts || []).map(opt) });
    const all =
      projType === "resourcepack"
        ? [
            grp("categories", "Categories", facets.resourcePackCategories),
            grp("features", "Features", facets.resourcePackFeatures),
            grp("resolutions", "Resolutions", facets.resourcePackResolutions),
          ]
        : projType === "shader"
          ? [
              grp("categories", "Categories", facets.shaderCategories),
              grp("features", "Features", facets.shaderFeatures),
              grp("performance", "Performance Impact", facets.shaderPerformance),
            ]
          : projType === "modpack"
            ? [grp("categories", "Categories", facets.modpackCategories)]
            : [grp("categories", "Categories", facets.categories)];
    return all.filter((g) => g.options.length);
  });

  onMount(async () => {
    try {
      const f = await api.getFacets();
      facets = f;
      // Default the version filter to the instance the user selected on
      // the Play page when Modrinth offers it, else the newest release.
      if (f.gameVersions?.length) {
        gvSel = f.gameVersions.includes($selectedVersion) ? $selectedVersion : f.gameVersions[0];
      }
    } catch (e) {
      /* offline: keep empty groups */
    }
    load();
    // Close dropdowns on outside click.
    const off1 = () => { sortMenu = false; viewMenu = false; };
    window.addEventListener("click", off1);
    // Re-scan installed mods when the window regains focus or becomes
    // visible again (throttled): catches jars deleted/added manually
    // in the file explorer while staying on this page.
    const onFocus = () => refreshInstalled(false);
    const onVis = () => { if (!document.hidden) refreshInstalled(false); };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.removeEventListener("click", off1);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  function toggleGroup(id) {
    closed[id] = !closed[id];
    closed = closed;
  }

  function pickGv(v) {
    gvSel = v === gvSel ? null : v;
    load();
  }
  function pickEnv(v) {
    envSel = v === envSel ? null : v;
    load();
  }
  function toggleLoader(l, exclude = false) {
    if (exclude) {
      loadersOn = loadersOn.filter((x) => x !== l);
      loadersOff = loadersOff.includes(l) ? loadersOff.filter((x) => x !== l) : [...loadersOff, l];
    } else {
      loadersOff = loadersOff.filter((x) => x !== l);
      loadersOn = loadersOn.includes(l) ? loadersOn.filter((x) => x !== l) : [...loadersOn, l];
    }
    load();
  }
  function toggleTag(gid, c, exclude = false) {
    const on = tagOn[gid] || [];
    const off = tagOff[gid] || [];
    if (exclude) {
      tagOn = { ...tagOn, [gid]: on.filter((x) => x !== c) };
      tagOff = { ...tagOff, [gid]: off.includes(c) ? off.filter((x) => x !== c) : [...off, c] };
    } else {
      tagOff = { ...tagOff, [gid]: off.filter((x) => x !== c) };
      tagOn = { ...tagOn, [gid]: on.includes(c) ? on.filter((x) => x !== c) : [...on, c] };
    }
    load();
  }
  const isTagOn = (t) => Object.values(tagOn).some((a) => Array.isArray(a) && a.includes(t));

  function pickType(t) {
    projType = t;
    tagOn = {};
    tagOff = {};
    loadersOn = [];
    loadersOff = [];
    load();
  }

  function setSort(s) {
    sort = s;
    sortMenu = false;
    load();
  }
  function setView(v) {
    viewCount = v;
    viewMenu = false;
    load();
  }

  // Clicking a tag on a result card toggles it in whichever filter
  // group owns it (categories/features/resolutions/performance…).
  function filterByTag(t) {
    const g = tagGroups.find((g) => g.options.some((o) => o.value === t));
    toggleTag(g ? g.id : "categories", t);
  }

  // Mods already installed in the selected version (backend
  // identifies jars by SHA-1): their cards show "Installed".
  let installedIds = $state(new Set());
  let installedFiles = $state({}); // projectId -> [jar filenames on disk]
  let sessionInstalled = $state(new Set()); // type:id installed this session
  let lastInstalledRefresh = 0;
  async function refreshInstalled(force = true) {
    const now = Date.now();
    if (!force && now - lastInstalledRefresh < 3000) return;
    lastInstalledRefresh = now;
    if (!$selectedVersion) {
      installedIds = new Set();
      installedFiles = {};
      return;
    }
    try {
      const list = await api.listInstalledMods($selectedVersion);
      installedIds = new Set(list.filter((m) => m.projectId).map((m) => m.projectId));
      const byId = {};
      for (const m of list) {
        if (m.projectId) (byId[m.projectId] ??= []).push(m.file);
      }
      installedFiles = byId;
      // Prune session-installed entries the backend no longer sees
      // (e.g. the jar was deleted in the file explorer). Keep them
      // only when identification found nothing despite jars existing
      // (Modrinth unreachable), to avoid false "not installed".
      const unverifiable = installedIds.size === 0 && list.length > 0;
      if (!unverifiable) {
        sessionInstalled = new Set(
          [...sessionInstalled].filter((k) => installedIds.has(k.split(":").slice(1).join(":"))),
        );
      }
    } catch {
      installedIds = new Set();
      installedFiles = {};
    }
  }
  const isInstalled = (m) =>
    installedIds.has(m.id) || sessionInstalled.has(`${projType}:${m.id}`);
  // Vanilla/base selections have no modloader: mod/modpack/shader
  // installs are blocked (resource packs and datapacks work —
  // vanilla supports those natively).
  const vanillaOff = $derived(
    ($selectedAddon === "vanilla" || $selectedAddon === "base") &&
      projType !== "resourcepack" &&
      projType !== "datapack",
  );
  let vanillaDialog = $state(false);
  // The modloader of the selected profile (null = no modloader).
  const profileLoader = $derived(
    ["fabric", "forge", "neoforge"].includes($selectedAddon) ? $selectedAddon : null,
  );
  let deletePick = $state(null); // mod awaiting delete confirmation
  // One-click performance bundle per loader (Modrinth slugs).
  // Items without a build for the selected version are skipped —
  // the preset quietly fills itself in as mod authors ship builds.
  const PRESETS = {
    fabric: ["fabric-api", "sodium", "iris", "sodium-extra", "entity-culling", "ferrite-core", "lithium", "immediatelyfast", "modernfix"],
    neoforge: ["sodium", "sodium-extra", "entity-culling", "ferrite-core", "lithium", "immediatelyfast", "modernfix"],
    forge: ["embeddium", "oculus", "entity-culling", "ferrite-core", "modernfix"],
  };
  let presetConfirm = $state(false);
  let presetApplying = $state(false);
  // Essentials bundle: the popular QoL mods players keep asking for.
  // Availability varies by version (AppleSkin has no 26.4 build
  // yet; Jade/Xaero do) — missing items are skipped, not fatal.
  const ESSENTIALS = {
    fabric: ["appleskin", "jade", "xaeros-minimap", "xaeros-world-map"],
    neoforge: ["appleskin", "jade", "xaeros-minimap", "xaeros-world-map"],
    forge: ["appleskin", "jade", "xaeros-minimap", "xaeros-world-map"],
  };
  let essentialsConfirm = $state(false);
  $effect(() => {
    $selectedVersion;
    refreshInstalled();
  });

  // Install into the currently selected version's mods folder.
  let installing = $state({});
  async function install(m) {
    if (!$selectedVersion) {
      toast("Pick a version first (Play page).", "error");
      return;
    }
    if (installing[m.id]) return;
    if (vanillaOff) {
      vanillaDialog = true;
      return;
    }
    if (isInstalled(m)) return;
    if (projType === "mod") {
      // Auto-select the selected profile's modloader (no prompt).
      // If the mod has no build for it, the backend refuses and the
      // error toast lists the loaders that do have a build.
      const wanted = profileLoader
        ? [profileLoader]
        : [...new Set((m.loaders || []).map((l) => String(l).toLowerCase()))].filter(Boolean);
      await doInstall(m, wanted);
      return;
    }
    await doInstall(m, []);
  }

  async function doInstall(m, wanted) {
    installing[m.id] = true;
    installing = installing;
    try {
      if (projType === "modpack") {
        const res = await api.installModpack(m.slug, $selectedVersion);
        if (res?.failed?.length) {
          toast(
            `Installed ${res.installed} with ${res.failed.length} failed files: ${res.failed.slice(0, 3).join(", ")}`,
            "error",
          );
        } else {
          toast(
            `Installed modpack ${res.installed} for ${res.for} (${res.files} files, ${res.overrides} overrides)`,
            "ok",
          );
        }
      } else if (projType === "resourcepack" || projType === "shader" || projType === "datapack") {
        const subdir =
          projType === "resourcepack"
            ? "resourcepacks"
            : projType === "shader"
              ? "shaderpacks"
              : "datapacks";
        const res = await api.installProjectFile(m.slug, $selectedVersion, subdir);
        toast(
          subdir === "datapacks"
            ? `Installed ${res.installed} to datapacks — move it into saves/<world>/datapacks to use it in-game`
            : `Installed ${res.installed} to ${subdir}`,
          "ok",
        );
      } else {
        // The chosen/profile loader build only — the backend refuses
        // (listing the loaders that do have a build) rather than
        // silently installing another loader's jar.
        const res = await api.installMod(m.slug, $selectedVersion, wanted);
        if (res?.unmet?.length) {
          toast(
            `Installed ${m.name}, but could not install: ${res.unmet.join(", ")}`,
            "error",
          );
        } else {
          const extra = res?.dependencies?.length ? ` (+ ${res.dependencies.join(", ")})` : "";
          toast(`Installed ${m.name}${extra} for ${$selectedVersion}`, "ok");
        }
      }
      sessionInstalled = new Set([...sessionInstalled, `${projType}:${m.id}`]);
      await refreshInstalled();
    } catch (e) {
      toast(e?.message || String(e), "error");
    } finally {
      installing[m.id] = false;
      installing = installing;
    }
  }

  // Delete an installed mod's jar(s) from the selected version.
  async function doDelete(m) {
    const files = installedFiles[m.id] || [];
    if (!files.length || !$selectedVersion) return;
    try {
      for (const f of files) await api.uninstallMod($selectedVersion, f);
      sessionInstalled = new Set(
        [...sessionInstalled].filter((x) => x !== `${projType}:${m.id}`),
      );
      toast(`Deleted ${m.name} (${files.join(", ")})`, "ok");
      await refreshInstalled();
    } catch (e) {
      toast(e?.message || String(e), "error");
    }
  }

  // Performance preset: install the whole bundle for the selected
  // profile's loader in one go, tolerating per-mod failures (a mod
  // with no build for this exact version shouldn't sink the batch).
  function openPreset() {
    if (!$selectedVersion) {
      toast("Pick a version first (Play page).", "error");
      return;
    }
    if (vanillaOff) {
      vanillaDialog = true;
      return;
    }
    if (!profileLoader) return;
    presetConfirm = true;
  }
  async function runBundle(slugs, label) {
    const loader = profileLoader;
    if (!loader || !$selectedVersion || presetApplying) return;
    presetApplying = true;
    const done = [];
    const skipped = [];
    for (const slug of slugs) {
      try {
        await api.installMod(slug, $selectedVersion, [loader]);
        done.push(slug);
      } catch {
        skipped.push(slug);
      }
    }
    presetApplying = false;
    await refreshInstalled();
    toast(
      `${label}: installed ${done.length ? done.join(", ") : "nothing"}` +
        (skipped.length
          ? ` — skipped (no ${loader} build for Minecraft ${$selectedVersion}): ${skipped.join(", ")}`
          : ""),
      skipped.length && done.length ? "info" : skipped.length ? "error" : "ok",
    );
  }
  async function runPreset() {
    presetConfirm = false;
    await runBundle(PRESETS[profileLoader] || [], "Performance preset");
  }
  function openEssentials() {
    if (!$selectedVersion) {
      toast("Pick a version first (Play page).", "error");
      return;
    }
    if (vanillaOff) {
      vanillaDialog = true;
      return;
    }
    if (!profileLoader) return;
    essentialsConfirm = true;
  }
  async function runEssentials() {
    essentialsConfirm = false;
    await runBundle(ESSENTIALS[profileLoader] || [], "Essentials preset");
  }
</script>

<section class="browser" aria-label="Discover mods">
  <div class="ptypes" role="group" aria-label="Project type">
    {#each PTYPES as p (p.id)}
      <button type="button" aria-pressed={projType === p.id} onclick={() => pickType(p.id)}>{p.label}</button>
    {/each}
  </div>
  <div class="toolbar">
    <label class="search">
      <Icon name="Search" />
      <input type="search" placeholder="Search Mods..." autocomplete="off" bind:value={q} />
    </label>
    <div class="ddwrap">
      <button class="select" onclick={(e) => { e.stopPropagation(); viewMenu = false; sortMenu = !sortMenu; }} aria-expanded={sortMenu}>
        Sort by: {sort} <Icon name="ChevDown" />
      </button>
      {#if sortMenu}
        <div class="menu">
          {#each SORTS as s (s)}
            <button aria-pressed={s === sort} onclick={() => setSort(s)}>{s}</button>
          {/each}
        </div>
      {/if}
    </div>
    <div class="ddwrap">
      <button class="select" onclick={(e) => { e.stopPropagation(); sortMenu = false; viewMenu = !viewMenu; }} aria-expanded={viewMenu}>
        <b>View:</b> {viewCount} <Icon name="ChevDown" />
      </button>
      {#if viewMenu}
        <div class="menu">
          {#each VIEWS as v (v)}
            <button aria-pressed={v === viewCount} onclick={() => setView(v)}>{v}</button>
          {/each}
        </div>
      {/if}
    </div>
    {#if projType === "mod"}
    <div class="ddwrap">
      <button type="button" class="select preset-btn" onclick={openPreset} aria-disabled={vanillaOff || presetApplying} title="Install the performance mod preset for your profile's modloader">
        {presetApplying ? "Installing preset…" : "Performance preset"}
      </button>
    </div>
    <div class="ddwrap">
      <button type="button" class="select preset-btn" onclick={openEssentials} aria-disabled={vanillaOff || presetApplying} title="Install the essentials mod preset (AppleSkin, Jade, Xaero's Minimap + World Map)">
        Essentials preset
      </button>
    </div>
    {/if}
  </div>

  {#if vanillaOff}
    <div class="vanilla-hint" role="status">
      <strong>No modloader selected.</strong>
      You're using the {$selectedLoader} profile ({$selectedAddon === "base" ? "Crest base" : "Vanilla"}), so mods, modpacks and shaders
      can't be installed. Pick Fabric, Forge or NeoForge in the Play page version picker — resource packs and datapacks still work.
    </div>
  {/if}

  <div class="mods" bind:this={modsEl} class:loading={loading && mods.length} use:scrollbar>
    {#if loading && !mods.length}
      {#each [1, 2, 3, 4, 5] as n (n)}
        <div class="sk mod-skeleton" aria-hidden="true">
          <span class="sk sk-mod-icon"></span>
          <span class="sk-mod-lines">
            <span class="sk-line" style="width: 42%"></span>
            <span class="sk-line" style="width: 88%"></span>
            <span class="sk-line" style="width: 66%"></span>
          </span>
          <span class="sk-mod-lines sk-mod-meta">
            <span class="sk-line" style="width: 72px"></span>
            <span class="sk-line" style="width: 56px"></span>
          </span>
        </div>
      {/each}
      <span class="sr-only" role="status">Searching Modrinth…</span>
    {:else if !mods.length}
      <div class="empty">No mods match. Adjust the filters or search.</div>
    {/if}
    {#each mods as m, i (m.id || m.slug || i)}
      <article class="mod list-in" style={`animation-delay:${Math.min(i * 30, 240)}ms`}>
        <div class="icon">
          {#if m.iconUrl}
            <img src={m.iconUrl} alt="" onerror={(e) => (e.target.style.display = 'none')} />
          {:else}
            <Icon name="Image" />
          {/if}
        </div>
        <div>
          <div class="title">{m.name} <span>by {m.author}</span></div>
          <p class="desc">{m.description}</p>
          <div class="tags">{#each m.tags as t (t)}<button type="button" class="tag" title={`Filter by ${t}`} aria-pressed={isTagOn(t)} onclick={() => filterByTag(t)}>{t}</button>{/each}</div>
        </div>
        <div class="meta">
          <div>
            <span><Icon name="Download" />{m.downloads}</span>
            <span><Icon name="Heart" />{m.likes}</span>
          </div>
          <div><span><Icon name="Clock" />{m.updated}</span></div>
          <span class="tip-wrap">
            {#if installedFiles[m.id]?.length}
              <button class="install delete" onclick={() => (deletePick = m)} title={`Installed for ${$selectedVersion}: ${installedFiles[m.id].join(", ")} — click to delete`}>
                Delete
              </button>
            {:else}
              <button class="install" class:off={vanillaOff} aria-disabled={vanillaOff || isInstalled(m)} onclick={() => install(m)} title={vanillaOff ? undefined : isInstalled(m) ? `Installed for ${$selectedVersion}` : `Install into ${$selectedVersion}`}>
                <Icon name="Download" />
                {installing[m.id] ? "Installing…" : isInstalled(m) ? "Installed" : "Install"}
              </button>
              {#if vanillaOff}<span class="tip" role="tooltip">Vanilla selected — choose a modloader (Fabric, Forge or NeoForge) to install</span>{/if}
            {/if}
          </span>
        </div>
      </article>
    {/each}

    <!-- Pager lives at the end of the scrollable list: you reach it
         by scrolling down; paging scrolls back to the top. -->
    <div class="pager">
      <button disabled={pageNum === 1 || loading} onclick={() => load(pageNum - 1)} aria-label="Previous page">
        <Icon name="Previouspage" />
      </button>
      <span>Page {pageNum}</span>
      <button disabled={loading || mods.length < viewCount} onclick={() => load(pageNum + 1)} aria-label="Next page">
        <Icon name="Nextpage" />
      </button>
    </div>
  </div>
</section>

{#if vanillaDialog}
  <ModIssuesDialog
    title="Vanilla selected"
    lines={["You're using a vanilla profile with no modloader, so mods can't be installed for this version. Pick Fabric, Forge or NeoForge (or a Crest/Fabric profile) in the Play page version picker, then install."]}
    buttons={[{ label: "Got it", value: "cancel", primary: true }]}
    onchoose={() => (vanillaDialog = false)}
  />
{/if}

{#if essentialsConfirm}
  <ModIssuesDialog
    title="Install essentials preset"
    lines={[`Installs the essential QoL mods for ${addonDisplay(profileLoader)} on Minecraft ${$selectedVersion}: ${(ESSENTIALS[profileLoader] || []).join(", ")}. Mods without a build for this version are skipped.`]}
    buttons={[
      { label: "Install preset", value: "install", primary: true },
      { label: "Cancel", value: "cancel" },
    ]}
    onchoose={(v) => {
      if (v === "install") runEssentials();
      else essentialsConfirm = false;
    }}
  />
{/if}

{#if presetConfirm}
  <ModIssuesDialog
    title="Install performance preset"
    lines={[`Installs the performance mods for ${addonDisplay(profileLoader)} on Minecraft ${$selectedVersion}: ${(PRESETS[profileLoader] || []).join(", ")}. Mods without a build for this version are skipped.`]}
    buttons={[
      { label: "Install preset", value: "install", primary: true },
      { label: "Cancel", value: "cancel" },
    ]}
    onchoose={(v) => {
      if (v === "install") runPreset();
      else presetConfirm = false;
    }}
  />
{/if}

{#if deletePick}
  <ModIssuesDialog
    title="Delete mod?"
    lines={[`Delete ${deletePick.name} from Minecraft ${$selectedVersion}? This removes ${(installedFiles[deletePick.id] || []).join(", ")}.`]}
    buttons={[
      { label: "Cancel", value: "cancel", primary: true },
      { label: "Delete", value: "delete" },
    ]}
    onchoose={(v) => {
      const p = deletePick;
      deletePick = null;
      if (p && v === "delete") doDelete(p);
    }}
  />
{/if}

<aside class="side">
  <h2>Filters</h2>
  <div class="filters">
    <!-- Game Version: single-select -->
    <section class="group" class:closed={closed.gv}>
      <button class="head" onclick={() => toggleGroup("gv")}>Game Version <Icon name="ChevDown" /></button>
      <div class="items">
        {#each facets.gameVersions || [] as v (v)}
          <div class="item" class:on={v === gvSel} role="button" tabindex="0" aria-pressed={v === gvSel} onclick={() => pickGv(v)} onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); pickGv(v); } }}>
            <span>{v}</span>
            <span class="marks"><span class="inc"><Icon name="Check" /></span></span>
          </div>
        {/each}
      </div>
    </section>

    {#if showLoaders}
    <!-- Loader: include / exclude (per project type) -->
    <section class="group" class:closed={closed.ld}>
      <button class="head" onclick={() => toggleGroup("ld")}>Loader <Icon name="ChevDown" /></button>
      <div class="items">
        {#each loaderOpts as l (l.value)}
          <div
            class="item"
            class:on={loadersOn.includes(l.value)}
            class:off={loadersOff.includes(l.value)} role="button" tabindex="0" aria-pressed={loadersOn.includes(l.value)} onclick={() => toggleLoader(l.value)} onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggleLoader(l.value); } }} >
            <span>{l.label}</span>
            <span class="marks">
              <span class="inc"><Icon name="Check" /></span>
              <span class="exc" title="Exclude" role="button" tabindex="0" aria-label={`Exclude ${l.label}`} onclick={(e) => { e.stopPropagation(); toggleLoader(l.value, true); }} onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.stopPropagation(); toggleLoader(l.value, true); } }}>
                <Icon name="Ban" />
              </span>
            </span>
          </div>
        {/each}
      </div>
    </section>

    {/if}
    <!-- Per-type tag groups: Categories everywhere; Features +
         Resolutions (resource packs); Features + Performance
         Impact (shaders). Include/exclude marks on every group. -->
    {#each tagGroups as g (g.id)}
    <section class="group" class:closed={closed[`tag-${g.id}`]}>
      <button class="head" onclick={() => toggleGroup(`tag-${g.id}`)}>{g.label} <Icon name="ChevDown" /></button>
      <div class="items">
        {#each g.options as c (c.value)}
          <div
            class="item"
            class:on={(tagOn[g.id] || []).includes(c.value)}
            class:off={(tagOff[g.id] || []).includes(c.value)} role="button" tabindex="0" aria-pressed={(tagOn[g.id] || []).includes(c.value)} onclick={() => toggleTag(g.id, c.value)} onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggleTag(g.id, c.value); } }} >
            <span>{c.label}</span>
            <span class="marks">
              <span class="inc"><Icon name="Check" /></span>
              <span class="exc" title="Exclude" role="button" tabindex="0" aria-label={`Exclude ${c.label}`} onclick={(e) => { e.stopPropagation(); toggleTag(g.id, c.value, true); }} onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.stopPropagation(); toggleTag(g.id, c.value, true); } }}>
                <Icon name="Ban" />
              </span>
            </span>
          </div>
        {/each}
      </div>
    </section>
    {/each}
    {#if projType === "mod"}
    <!-- Environment: single -->
    <section class="group" class:closed={closed.env}>
      <button class="head" onclick={() => toggleGroup("env")}>Environment <Icon name="ChevDown" /></button>
      <div class="items">
        {#each facets.environments || [] as e (e)}
          <div class="item" class:on={e === envSel} role="button" tabindex="0" aria-pressed={e === envSel} onclick={() => pickEnv(e)} onkeydown={(ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); pickEnv(e); } }} >
            <span>{e}</span>
            <span class="marks"><span class="inc"><Icon name="Check" /></span></span>
          </div>
        {/each}
      </div>
    </section>
    {/if}
  </div>
</aside>

<style>
  :global(:root) { --row: #202020; --ok: #20ae5d; --icon-dim: #454545; --text-soft: #868686; --tag: #797979; }

  .browser {
    flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; gap: 18px;
    background: var(--panel); border-radius: var(--r-panel); padding: 18px 20px 12px 22px;
  }
  .toolbar { display: flex; gap: 8px; }
  .ptypes { display: flex; gap: 8px; flex-wrap: wrap; }
  .ptypes button {
    padding: 6px 14px; border-radius: 999px; background: var(--card); border: 1px solid #222;
    font: 500 13px var(--font-ui); color: var(--text-mute); cursor: pointer;
  }
  .ptypes button:hover { background: #1a1a1a; color: var(--text); }
  .ptypes button[aria-pressed="true"] { background: var(--accent); border-color: var(--accent); color: #fff; }
  .search {
    flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px;
    background: var(--card); border-radius: var(--r-row); padding: 0 14px; height: 42px; color: var(--text-mute);
  }
  .search :global(svg) { width: 18px; height: 18px; flex: none; }
  .search input {
    flex: 1; min-width: 0; background: none; border: 0; outline: 0;
    font: 500 16px var(--font-ui); color: var(--text);
  }
  .search input::placeholder { color: var(--text-mute); }
  .select {
    display: flex; align-items: center; gap: 6px; height: 42px; padding: 0 12px;
    background: var(--card); border-radius: var(--r-row);
    font: 600 16px var(--font-ui); color: #a7a7a7; white-space: nowrap;
    transition: background .15s, transform .15s;
  }
  .select:hover { background: #1a1a1a; }
  .select b { color: var(--text-soft); font-weight: 600; }
  .select :global(svg) { width: 14px; height: 14px; color: var(--text-soft); transition: transform .18s ease-out; }
  .select[aria-expanded="true"] :global(svg) { transform: rotate(180deg); }
  .preset-btn { color: var(--accent); font-weight: 600; }
  .preset-btn[aria-disabled="true"] { color: #777; cursor: default; }

  /* dropdown wrappers for Sort/View */
  .ddwrap { position: relative; }
  .menu {
    position: absolute; z-index: 5; top: 48px; right: 0; min-width: 150px; padding: 4px;
    background: var(--card); border: 1px solid #202020; border-radius: var(--r-row); box-shadow: 0 10px 30px rgba(0,0,0,.6);
    animation: menu-in .14s ease-out;
  }
  .menu button { display: block; width: 100%; text-align: left; padding: 7px 10px; border-radius: 5px; font: 500 15px var(--font-ui); color: #a7a7a7; }
  .menu button:hover { background: #202020; color: var(--text); }
  .menu button[aria-pressed="true"] { color: var(--text); }

  .mods {
    flex: 1; min-height: 0; overflow-y: auto; padding-right: 14px;
    display: flex; flex-direction: column; gap: 18px;
  }
  .empty { text-align: center; padding: 40px 0; color: var(--text-mute); font: 500 15px var(--font-ui); }
  .mods.loading { opacity: .55; pointer-events: none; transition: opacity .18s; }
  .mod-skeleton {
    display: grid; grid-template-columns: 76px minmax(0, 1fr) auto; gap: 16px; align-items: start;
    padding: 10px 12px; flex: none;
  }
  .sk-mod-icon { width: 76px; height: 76px; }
  .sk-mod-lines { display: flex; flex-direction: column; gap: 9px; min-width: 0; padding-top: 6px; }
  .sk-mod-meta { align-items: flex-end; padding-top: 8px; }
  .mod {
    display: grid; grid-template-columns: 76px minmax(0, 1fr) auto; gap: 16px; align-items: start;
    background: var(--card); border-radius: var(--r-row); padding: 10px 12px; flex: none;
    transition: background .15s, transform .18s ease-out;
  }
  .mod:hover { background: #151515; }
  .mod .icon {
    width: 76px; height: 76px; border-radius: 6px; background: #d9d9d9;
    display: grid; place-items: center; color: #a3a3a3; overflow: hidden;
  }
  .mod .icon :global(svg) { width: 52px; height: 52px; }
  .mod .icon img { width: 100%; height: 100%; object-fit: cover; }
  .mod .title { font-size: 17px; font-weight: 600; line-height: 1.3; color: var(--text); }
  .mod .title span { font-size: 14px; font-weight: 400; color: #a7a7a7; }
  .mod .desc { font-size: 10px; line-height: 1.5; color: var(--text); margin: 0 0 3px; }
  .mod .tags { display: flex; flex-wrap: wrap; gap: 4px 14px; font-size: 13px; color: var(--tag); }
  .mod .tags .tag { font: inherit; color: inherit; background: none; border: 0; padding: 0; cursor: pointer; transition: color .15s; }
  .mod .tags .tag:hover { color: var(--text); text-decoration: underline; }
  .mod .tags .tag[aria-pressed="true"] { color: var(--accent); }
  .mod .meta { display: flex; flex-direction: column; align-items: flex-end; align-self: stretch; gap: 4px; padding-top: 2px; font-size: 13px; color: var(--text-soft); }
  .mod .meta div { display: flex; align-items: center; gap: 14px; }
  .mod .meta span { display: inline-flex; align-items: center; gap: 6px; }
  .mod .meta :global(svg) { width: 16px; height: 16px; }
  .mod > div { min-width: 0; }
  /* Install sits under the stats, pinned to the card's bottom-right. */
  .mod .install {
    display: inline-flex; align-items: center; justify-content: center; gap: 6px;
    margin-top: auto; min-width: 108px; height: 28px; padding: 0 14px; border-radius: var(--r-btn);
    background: var(--accent); color: #fff; font: 600 13px var(--font-ui);
    transition: filter .15s, transform .15s, background .15s;
  }
  .mod .install :global(svg) { width: 15px; height: 15px; }
  .mod .install:not(:disabled):hover { filter: brightness(1.1); }
  .mod .install:disabled { background: #444; color: #999; cursor: default; }
  .mod .install.off { background: #444; color: #999; cursor: not-allowed; }
  .mod .install.delete { background: #8c2b23; color: #fff; }
  .mod .install.delete:hover { filter: brightness(1.15); }
  .mod .install[aria-disabled="true"]:not(.off) { background: #444; color: #999; cursor: default; }
  .tip-wrap { position: relative; display: inline-flex; margin-top: auto; }
  .tip-wrap .install { margin-top: 0; }
  .tip {
    position: absolute; bottom: calc(100% + 9px); left: 50%; z-index: 40;
    transform: translateX(-50%) translateY(3px);
    background: #0a0a0a; border: 1px solid #2e2e2e; border-radius: 8px;
    padding: 8px 11px; box-shadow: 0 12px 30px rgba(0, 0, 0, .55);
    font: 500 12px/1.45 var(--font-ui); color: var(--text); white-space: nowrap;
    opacity: 0; pointer-events: none; transition: opacity .15s ease, transform .15s ease;
  }
  .tip::after {
    content: ""; position: absolute; left: 50%; top: 100%;
    width: 8px; height: 8px; margin-left: -4px; margin-top: -5px;
    background: #0a0a0a; border-right: 1px solid #2e2e2e; border-bottom: 1px solid #2e2e2e;
    transform: rotate(45deg);
  }
  .tip-wrap:hover .tip, .tip-wrap:focus-within .tip { opacity: 1; transform: translateX(-50%) translateY(0); }
  .vanilla-hint {
    background: var(--card); border: 1px solid #2e2e2e; border-left: 3px solid var(--accent);
    border-radius: var(--r-row); padding: 10px 14px;
    font: 500 13px/1.5 var(--font-ui); color: var(--text-soft);
  }
  .vanilla-hint strong { color: var(--text); }
  .pager { align-self: center; display: flex; align-items: center; gap: 8px; margin-bottom: 10px; padding: 6px 12px; background: var(--card); border-radius: var(--r-row); }
  .pager span { font: 600 15px var(--font-ui); min-width: 62px; text-align: center; }
  .pager button { width: 18px; height: 18px; color: #909090; display: grid; place-items: center; background: none; border: 0; cursor: pointer; }
  .pager button:hover { color: var(--text); }
  .pager button:disabled { color: var(--faint); cursor: default; }
  .pager :global(svg) { width: 14px; height: 14px; }

  .side { grid-area: side; display: flex; flex-direction: column; min-height: 0; }
  .side > h2 {
    font-family: var(--font-display); font-weight: 600; font-size: 28px;
    text-align: center; line-height: 1; margin: 0 0 10px;
  }
  .filters {
    flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 10px;
    background: var(--panel); border-radius: var(--r-panel); padding: 14px;
    scrollbar-width: none;
  }
  .group { background: var(--card); border-radius: var(--r-row); padding: 8px 8px 10px; flex: none; }
  .group > button.head {
    width: 100%; display: flex; align-items: center; justify-content: space-between;
    padding: 2px 6px 4px; font-size: 21px; font-weight: 600; line-height: 1.4;
  }
  .group > button.head :global(svg) { width: 16px; height: 16px; transition: transform .18s ease-out; }
  .group > button.head:hover { color: var(--text); }
  .group.closed > button.head :global(svg) { transform: rotate(-90deg); }
  .items {
    display: flex; flex-direction: column; max-height: 130px; overflow-y: auto;
    scrollbar-width: none;
    transition: max-height .24s ease-out, opacity .18s ease-out;
  }
  .group.closed .items { max-height: 0; opacity: 0; overflow: hidden; }
  .item {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 0 8px 0 8px; height: 25px; flex: none; border-radius: 4px;
    font-size: 14px; font-weight: 500; color: var(--text-soft); cursor: pointer; user-select: none;
    transition: background .15s, color .15s, transform .12s;
  }
  .item:hover { background: #1a1a1a; }
  .item.on { background: var(--row); color: var(--text); }
  .item .marks { display: flex; gap: 8px; align-items: center; }
  .item .marks :global(svg) { width: 14px; height: 14px; }
  .item .inc { color: var(--ok); display: none; }
  .item.on .inc { display: block; animation: pop-in .16s ease-out both; }
  .item .exc { color: var(--icon-dim); }
  .item.off { color: var(--text-soft); }
  .item.off .exc { color: var(--danger); }
  .item .exc:hover { color: var(--danger); }
</style>
