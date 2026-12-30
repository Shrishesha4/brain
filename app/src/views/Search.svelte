<script lang="ts">
  import { api, message, type Area, type Hit } from "../lib/api";
  import DocList from "../lib/DocList.svelte";
  import { nav } from "../lib/nav.svelte";

  let hits = $state.raw<Hit[]>();
  let error = $state("");
  let turn = 0;
  const areas: [Area | null, string][] = [[null, "Everything"], ["work", "Work"], ["personal", "Personal"]];
  $effect(() => {
    const [q, area] = [nav.query.trim(), nav.searchArea];
    const mine = ++turn;
    if (!q) {
      hits = undefined;
      return;
    }
    const wait = setTimeout(async () => {
      try {
        const found = await api.find(q, area, null, null);
        // A slow earlier search must not replace a newer one.
        if (mine === turn) [hits, error] = [found, ""];
      } catch (e) {
        if (mine === turn) error = message(e);
      }
    }, 110);
    return () => clearTimeout(wait);
  });
</script>

<div class="page">
  <!-- svelte-ignore a11y_autofocus -->
  <input id="q" class="field big" type="text" placeholder="Search notes, handoffs, docs, commits and old sessions" aria-label="Search" autocomplete="off" spellcheck="false" bind:value={nav.query} autofocus />
  <div class="areas" role="group" aria-label="Where to search">
    {#each areas as [a, name] (name)}<button class={{ on: nav.searchArea === a }} aria-pressed={nav.searchArea === a} onclick={() => (nav.searchArea = a)}>{name}</button>{/each}
  </div>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if hits?.length}<DocList docs={hits} kinds places />{:else if hits}<p class="empty">Nothing matches “{nav.query.trim()}”.</p>{/if}
</div>

<style>
  .big { height: 42px; font-size: 15px; padding: 0 14px; border-radius: 9px; }
  .areas { display: flex; gap: 4px; margin: 10px 0 14px; }
  .areas button { height: 26px; padding: 0 10px; border-radius: 6px; color: var(--soft); }
  .areas button:hover { background: var(--hover); }
  .areas .on { background: var(--active); color: var(--text); font-weight: 550; }
</style>
