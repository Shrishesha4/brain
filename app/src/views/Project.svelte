<script lang="ts">
  import { api, message, type Doc, type Kind, type Project } from "../lib/api";
  import DocList from "../lib/DocList.svelte";
  import Icon from "../lib/Icon.svelte";
  import { nav } from "../lib/nav.svelte";
  let { project: p, tab = "" }: { project: Project; tab?: Kind | "" } = $props();

  /** The newest few of each kind, for the overview. */
  let recent = $state.raw<Doc[]>();
  /** The open tab's documents, a page at a time: a project can have thousands. */
  let docs = $state.raw<Doc[]>();
  let all = $state(false);
  let dirty = $state<number>();
  let error = $state("");
  let filter = $state("");
  const tabs = $derived(
    ([["", "Overview"], ["handoff", "Handoffs"], ["note", "Notes"], ["memory", "Memories"], ["session", "Sessions"], ["doc", "Docs"]] as [Kind | "", string][])
      .map(([kind, name]) => ({ kind, name, n: kind ? (p.counts[kind] ?? 0) : undefined }))
      .filter((t) => t.n !== 0 || t.kind === "handoff" || t.kind === "note"),
  );
  $effect(() => {
    void p;
    api.recent(p.area, p.name).then((d) => (recent = d), (e) => (error = message(e)));
    api.uncommitted(p.area, p.name).then((n) => (dirty = n), () => {});
  });
  const page = 200;
  let turn = 0;
  $effect(() => {
    void p;
    const like = filter.trim();
    const mine = ++turn;
    if (!tab) return;
    const wait = setTimeout(() => fetch(tab, like, 0, mine), like ? 110 : 0);
    return () => clearTimeout(wait);
  });
  async function fetch(kind: Kind, like: string, skip: number, mine: number) {
    try {
      const found = await api.docs(p.area, p.name, kind, like, skip);
      // A slow earlier answer must not replace a newer one.
      if (mine !== turn) return;
      docs = skip ? [...(docs ?? []), ...found] : found;
      all = found.length < page;
    } catch (e) {
      if (mine === turn) error = message(e);
    }
  }
  const of = (k: Kind) => (recent ?? []).filter((d) => d.kind === k);
  const git = $derived([...of("commit"), ...of("todo")]);
  const open = (kind: Kind | "") => {
    filter = "";
    docs = undefined;
    nav.go({ at: "project", area: p.area, name: p.name, tab: kind }, true);
  };
  const add = (kind: Kind) => nav.go({ at: "new", area: p.area, project: p.name, kind });
</script>

<div class="page">
  <div class="head">
    <div>
      <h1 class="title">{p.name}</h1>
      <p class="muted">{p.stack.join(", ") || "No code yet"}</p>
    </div>
    <button class="btn" onclick={() => api.openFolder(p.area, p.name).catch((e) => (error = message(e)))}><Icon name="folder" />Open folder</button>
  </div>

  <div class="tabs" role="tablist">
    {#each tabs as t (t.kind)}
      <button role="tab" aria-selected={tab === t.kind} class={{ on: tab === t.kind }} onclick={() => open(t.kind)}>{t.name}{#if t.n}<span class="num">{t.n}</span>{/if}</button>
    {/each}
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if recent && !tab}
    {#if p.branch}
      <dl>
        <dt>Branch</dt><dd>{p.branch}{#if dirty !== undefined}<span class="muted">{` · ${dirty ? `${dirty} uncommitted ${dirty === 1 ? "file" : "files"}` : "nothing uncommitted"}`}</span>{/if}</dd>
        {#if p.last_commit}<dt>Last commit</dt><dd class="one">{p.last_commit}</dd><dt></dt><dd class="muted num">{p.last_commit_date}</dd>{/if}
      </dl>
    {/if}
    <section>
      <div class="bar"><h2>Handoffs</h2><button class="btn" onclick={() => add("handoff")}><Icon name="plus" />New handoff</button></div>
      {#if of("handoff").length}<DocList docs={of("handoff")} />{:else}<p class="muted">None yet. Agents leave one here when they finish or stop partway.</p>{/if}
    </section>
    <section>
      <div class="bar"><h2>Notes</h2><button class="btn" onclick={() => add("note")}><Icon name="plus" />New note</button></div>
      {#if of("note").length}<DocList docs={of("note")} />{:else}<p class="muted">No notes yet.</p>{/if}
    </section>
    {#if of("session").length}
      <section><div class="bar"><h2>Recent sessions</h2></div><DocList docs={of("session")} /></section>
    {/if}
    {#if git.length}<section><div class="bar"><h2>From git</h2></div><DocList docs={git} /></section>{/if}
  {:else if tab}
    <div class="bar tools">
      {#if (p.counts[tab] ?? 0) > 8}<input class="field" placeholder="Filter by title" aria-label="Filter by title" bind:value={filter} />{/if}
      {#if tab === "note" || tab === "handoff"}<button class="btn" onclick={() => add(tab)}><Icon name="plus" />New {tab}</button>{/if}
    </div>
    {#if docs?.length}
      <DocList {docs} />
      {#if !all}<div class="next"><button class="btn" onclick={() => fetch(tab, filter.trim(), docs?.length ?? 0, turn)}>Show more</button></div>{/if}
    {:else if docs}<p class="empty">{filter ? "No titles match." : "Nothing here yet."}</p>{/if}
  {/if}
</div>

<style>
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .tabs { display: flex; flex-wrap: wrap; gap: 2px 18px; margin: 18px 0 22px; border-bottom: 1px solid var(--line); }
  .tabs button { padding: 6px 0 8px; margin-bottom: -1px; border-bottom: 2px solid transparent; color: var(--soft); }
  .tabs button:hover { color: var(--text); }
  .tabs .on { color: var(--text); font-weight: 550; border-color: var(--accent); }
  .tabs span { margin-left: 5px; font-size: 12px; font-weight: 400; color: var(--faint); }
  dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 3px 18px; margin: 0 0 8px; user-select: text; }
  dt { color: var(--faint); } dd { margin: 0; }
  .one { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  section { margin-top: 26px; }
  .bar { display: flex; justify-content: space-between; align-items: center; gap: 12px; min-height: 28px; margin-bottom: 4px; }
  .tools { margin-bottom: 8px; justify-content: flex-end; }
  .next { display: flex; justify-content: center; padding: 16px 0; }
  h2 { font-size: 14px; font-weight: 620; }
</style>
