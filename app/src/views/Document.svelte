<script lang="ts">
  import { api, kindName, message, type Page } from "../lib/api";
  import { markdown, messages, type Said } from "../lib/md";
  import { nav } from "../lib/nav.svelte";
  import Editor from "./Editor.svelte";
  let { id, edit = false, changed }: { id: number; edit?: boolean; changed: () => void } = $props();

  let page = $state.raw<Page>();
  let error = $state("");
  let busy = $state(false);
  let summing = $state(false);
  let sure = $state(false);
  let count = $state(30);
  let said = $state.raw<Said[]>([]);
  $effect(() => {
    api.read(id).then((p) => {
      page = p;
      said = p.doc.kind === "session" ? messages(p.text) : [];
    }, (e) => (error = message(e)));
  });
  const d = $derived(page?.doc);
  const session = $derived(d?.kind === "session");

  /** Shows more of a session, fetching its next part when the window has shown all it was given. */
  async function more() {
    count += 60;
    if (count < said.length || !page?.next || busy) return;
    busy = true;
    try {
      const p = await api.read(id, page.next);
      [page, said] = [{ ...page, next: p.next }, messages(p.text, said)];
    } catch (e) {
      error = message(e);
    }
    busy = false;
  }
  const inVault = $derived(page?.editable || !!d?.path.includes("/.brain/"));

  async function summarize() {
    if (!d) return;
    busy = summing = true;
    error = "";
    try {
      const a = await api.summarize(d.id);
      nav.go({ at: "new", area: d.area, project: d.project, kind: "handoff", title: d.title, body: a.text });
    } catch (e) {
      error = message(e);
    }
    busy = summing = false;
  }
  async function remove() {
    try {
      await api.remove(id);
      changed();
      nav.back();
    } catch (e) {
      error = message(e);
    }
  }
</script>

{#if page && d && edit && page.editable}
  <Editor doc={d} body={page.text} {changed} />
{:else}
  <div class="page">
    {#if page && d}
      <p class="muted meta num">{[d.project || "Shared", kindName[d.kind], d.date].filter(Boolean).join(" · ")}</p>
      {#if session || !page.editable}<h1 class="title">{d.title}</h1>{/if}
      <div class="tools">
        {#if page.editable}<button class="btn" onclick={() => nav.go({ at: "doc", id, edit: true })}>Edit</button>{/if}
        {#if session}<button class="btn" disabled={busy} onclick={summarize}>{summing ? "Summarizing…" : "Turn into a handoff"}</button>{/if}
        {#if d.path.startsWith("/")}<button class="btn" onclick={() => api.reveal(id).catch((e) => (error = message(e)))}>Show in Finder</button>{/if}
        {#if inVault && d.kind !== "rules"}
          {#if sure}<button class="btn bad" title="A copy stays in the .history folder" onclick={remove}>Yes, delete</button><button class="btn" onclick={() => (sure = false)}>Keep</button>
          {:else}<button class="btn" onclick={() => (sure = true)}>Delete</button>{/if}
        {/if}
      </div>
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if session}
      {#each said.slice(0, count) as m, i (i)}
        <article class={m.who}><h2>{m.who === "user" ? "You" : "Agent"}</h2><div class="prose">{@html markdown(m.text)}</div></article>
      {:else}<p class="empty">No messages were kept from this session.</p>{/each}
      {#if count < said.length || page?.next}
        <div class="more"><button class="btn" disabled={busy} onclick={more}>Show more</button>{#if !page?.next}<button class="btn" onclick={() => (count = said.length)}>Show all {said.length}</button>{/if}</div>
      {/if}
    {:else if page}
      <div class="prose">{@html markdown(page.text)}</div>
    {/if}
  </div>
{/if}

<style>
  .meta { font-size: 12.5px; margin-bottom: 4px; }
  .tools { display: flex; flex-wrap: wrap; gap: 6px; margin: 14px 0 22px; }
  /* Messages out of sight cost nothing to draw. */
  article { padding: 14px 0; border-top: 1px solid var(--line); content-visibility: auto; contain-intrinsic-size: auto 160px; }
  article h2 { font-size: 12px; font-weight: 600; color: var(--faint); margin-bottom: 4px; }
  .user h2 { color: var(--accent); }
  .more { display: flex; gap: 6px; justify-content: center; padding: 16px 0; }
</style>
