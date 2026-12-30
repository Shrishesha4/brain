<script lang="ts">
  import { api, bytes, message, type Area, type Overview } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import { nav } from "./lib/nav.svelte";
  import Ask from "./views/Ask.svelte";
  import Document from "./views/Document.svelte";
  import Editor from "./views/Editor.svelte";
  import Project from "./views/Project.svelte";
  import Search from "./views/Search.svelte";
  import Settings from "./views/Settings.svelte";
  import Storage from "./views/Storage.svelte";

  let data = $state.raw<Overview>({ projects: [], shared: [], folders: [] });
  let error = $state("");
  let ready = $state(false);
  let grown = $state(0);
  let main = $state<HTMLElement>();
  const groups: { area: Area; name: string }[] = [{ area: "work", name: "Work" }, { area: "personal", name: "Personal" }];

  async function load() {
    try {
      data = await api.overview();
      error = "";
      const first = data.projects[0];
      if (nav.route.at === "home" && first) nav.go({ at: "project", area: first.area, name: first.name }, true);
    } catch (e) {
      error = message(e);
    }
    ready = true;
    api.storage().then((s) => (grown = s.grown?.used ?? 0), () => {});
  }
  load();

  $effect(() => {
    void nav.route;
    main?.scrollTo(0, 0);
  });

  function keys(e: KeyboardEvent) {
    if (!e.metaKey) return;
    if (e.key === "k" || e.key === "f") nav.route.at === "search" ? document.querySelector<HTMLInputElement>("#q")?.select() : nav.go({ at: "search" });
    else if (e.key === "[") nav.back();
    else if (e.key === ",") nav.go({ at: "settings" });
    else return;
    e.preventDefault();
  }
  /** Links never navigate the window itself. */
  function links(e: MouseEvent) {
    const a = (e.target as Element).closest?.("a");
    if (!a) return;
    e.preventDefault();
    const url = a.getAttribute("href") ?? "";
    if (/^https?:\/\//.test(url)) api.openLink(url);
  }
  const r = $derived(nav.route);
  const current = $derived(r.at === "project" ? data.projects.find((x) => x.area === r.area && x.name === r.name) : undefined);
</script>

<svelte:window onkeydown={keys} onfocus={load} onclick={links} onauxclick={links} />

<div class="app">
  <nav aria-label="Projects">
    <div class="drag" data-tauri-drag-region></div>
    <button class={["row", { on: r.at === "search" }]} onclick={() => nav.go({ at: "search" })}><Icon name="search" />Search<kbd>⌘K</kbd></button>
    <button class={["row", { on: r.at === "ask" }]} onclick={() => nav.go({ at: "ask" })}><Icon name="ask" />Ask</button>
    <button class={["row", { on: r.at === "storage" }]} onclick={() => nav.go({ at: "storage" })}><Icon name="storage" />Storage{#if grown >= 2e9}<kbd class="num" title="More used than a week ago">+{bytes(grown)}</kbd>{/if}</button>
    <div class="lists">
      {#each groups as g (g.area)}
        <h2>{g.name}</h2>
        {#each data.projects.filter((p) => p.area === g.area) as p (p.name)}
          <button class={["row", { on: r.at === "project" && r.area === p.area && r.name === p.name }]} onclick={() => nav.go({ at: "project", area: p.area, name: p.name })}><span class="clip">{p.name}</span></button>
        {:else}
          {#if ready}<p class="none">No projects yet</p>{/if}
        {/each}
      {/each}
      <h2>Shared</h2>
      {#each data.shared as d (d.id)}
        <button class={["row", { on: r.at === "doc" && r.id === d.id }]} onclick={() => nav.go({ at: "doc", id: d.id })}><span class="clip">{d.title}</span></button>
      {/each}
    </div>
    <button class={["row last", { on: r.at === "settings" }]} onclick={() => nav.go({ at: "settings" })}><Icon name="settings" />Settings</button>
  </nav>

  <main bind:this={main}>
    <header data-tauri-drag-region>
      <button class="back" aria-label="Back" disabled={!nav.past.length} onclick={() => nav.back()}><Icon name="back" /></button>
    </header>
    {#if error}<div class="page"><p class="error" role="alert">{error}</p></div>{/if}
    {#if r.at === "project"}
      {#if current}{#key `${current.area}/${current.name}`}<Project project={current} tab={r.tab} />{/key}{/if}
    {:else if r.at === "doc"}
      {#key r.id}<Document id={r.id} edit={r.edit} changed={load} />{/key}
    {:else if r.at === "new"}
      <Editor area={r.area} project={r.project} kind={r.kind} title={r.title} body={r.body} changed={load} />
    {:else if r.at === "search"}
      <Search />
    {:else if r.at === "ask"}
      <Ask projects={data.projects} />
    {:else if r.at === "storage"}
      <Storage />
    {:else if r.at === "settings"}
      <Settings />
    {:else if ready && !error}
      <p class="empty">Clone or create a project in <b>{data.folders[0]}</b> or <b>{data.folders[1]}</b> and it appears here.</p>
    {/if}
  </main>
</div>

<style>
  .app { display: grid; grid-template-columns: 220px minmax(0, 1fr); height: 100%; }
  nav { display: flex; flex-direction: column; min-height: 0; padding: 0 10px 10px; background: var(--side); border-right: 1px solid var(--line); }
  .drag { height: 48px; flex: none; }
  .lists { flex: 1; min-height: 0; overflow-y: auto; margin: 0 -10px; padding: 0 10px 12px; }
  h2 { margin: 18px 8px 4px; font-size: 11.5px; font-weight: 600; color: var(--faint); }
  .row { display: flex; align-items: center; gap: 8px; width: 100%; height: 29px; flex: none; padding: 0 8px; border-radius: 6px; }
  .row:hover { background: var(--hover); }
  .row.on { background: var(--active); font-weight: 550; }
  .last { margin-top: 8px; }
  .clip { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .none { padding: 3px 8px; color: var(--faint); }
  kbd { margin-left: auto; font: 11px var(--sans); color: var(--faint); }
  main { overflow-y: auto; }
  header { position: sticky; top: 0; z-index: 2; height: 48px; display: flex; align-items: center; padding: 0 14px; background: var(--bg); }
  .back { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 6px; }
  .back:hover:not(:disabled) { background: var(--hover); }
  .back:disabled { opacity: 0.3; }
</style>
