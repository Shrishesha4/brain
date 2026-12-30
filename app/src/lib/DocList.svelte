<script lang="ts">
  import { kindName, type Doc } from "./api";
  import { nav } from "./nav.svelte";
  import { snippet } from "./md";
  let { docs, kinds = false, places = false }: { docs: (Doc & { snippet?: string })[]; kinds?: boolean; places?: boolean } = $props();
</script>

<ul>
  {#each docs as d (d.id)}
    <li>
      <button onclick={() => nav.go({ at: "doc", id: d.id })}>
        <span class="top">
          <span class="name">{d.title}</span>
          <span class="meta num">{[places && (d.project || "Shared"), kinds && kindName[d.kind], d.date.slice(0, 10)].filter(Boolean).join(" · ")}</span>
        </span>
        {#if d.snippet}<span class="snip">{@html snippet(d.snippet)}</span>{/if}
      </button>
    </li>
  {/each}
</ul>

<style>
  ul { list-style: none; margin: 0 -10px; padding: 0; }
  li { content-visibility: auto; contain-intrinsic-size: auto 36px; }
  button { display: block; width: 100%; padding: 8px 10px; border-radius: 7px; }
  button:hover { background: var(--hover); }
  .top { display: flex; gap: 16px; align-items: baseline; }
  .name { flex: 1; min-width: 0; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { color: var(--faint); font-size: 12px; white-space: nowrap; }
  .snip { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; margin-top: 2px; color: var(--soft); font-size: 13px; overflow-wrap: anywhere; }
</style>
