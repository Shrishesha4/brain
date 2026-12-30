<script module lang="ts">
  import type { Answer } from "../lib/api";
  // Kept while looking at a source, so coming back shows the same answer.
  const kept = $state<{ q: string; where: string; answer?: Answer }>({ q: "", where: "" });
</script>

<script lang="ts">
  import { api, message, type AiState, type Area, type Project } from "../lib/api";
  import DocList from "../lib/DocList.svelte";
  import { markdown } from "../lib/md";
  import { nav } from "../lib/nav.svelte";
  let { projects }: { projects: Project[] } = $props();

  let ai = $state.raw<AiState>();
  let error = $state("");
  let busy = $state(false);
  api.aiState().then((s) => (ai = s), (e) => (error = message(e)));
  const allowed = $derived(projects.filter((p) => (p.area === "work" ? ai?.settings.ai_work : ai?.settings.ai_personal)));

  async function ask() {
    if (busy || !kept.q.trim()) return;
    busy = true;
    error = "";
    const [area, name] = kept.where.split("/") as [Area | "", string | undefined];
    try {
      kept.answer = await api.ask(kept.q, area || null, name || null);
    } catch (e) {
      error = message(e);
    }
    busy = false;
  }
</script>

<div class="page">
  <h1 class="title">Ask your notes</h1>
  {#if ai && !ai.has_key}
    <p class="lead muted">Answers come from your own notes and old sessions, through OpenRouter. Add your key to turn this on.</p>
    <button class="btn main" onclick={() => nav.go({ at: "settings" })}>Add a key</button>
  {:else if ai}
    <p class="lead muted">{ai.settings.ai_work ? "The passages that match your question are sent to OpenRouter." : "Only personal notes are sent to OpenRouter. Work notes stay on this Mac."}</p>
    <form onsubmit={(e) => (e.preventDefault(), ask())}>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="field" placeholder="Why did we choose ClickHouse?" aria-label="Question" bind:value={kept.q} autofocus />
      <select class="field" aria-label="Which notes" bind:value={kept.where}>
        <option value="">All allowed notes</option>
        {#each allowed as p (p.area + p.name)}<option value="{p.area}/{p.name}">{p.name}</option>{/each}
      </select>
      <button class="btn main" disabled={busy || !kept.q.trim()}>{busy ? "Thinking…" : "Ask"}</button>
    </form>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if kept.answer && !busy}
    <div class="prose answer">{@html markdown(kept.answer.text)}</div>
    {#if kept.answer.sources.length}
      <h2>Sources</h2>
      <DocList docs={kept.answer.sources.map((s) => ({ ...s, title: `[${s.n}] ${s.title}`, path: "", size: 0 }))} kinds places />
    {/if}
  {/if}
</div>

<style>
  .lead { margin: 4px 0 16px; }
  form { display: grid; grid-template-columns: minmax(0, 1fr) 170px auto; gap: 8px; margin-bottom: 18px; }
  form .btn { height: 32px; }
  .answer { margin: 22px 0; }
  h2 { font-size: 14px; font-weight: 620; margin-bottom: 4px; }
</style>
