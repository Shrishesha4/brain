<script lang="ts">
  import { untrack } from "svelte";
  import { api, message, type Area, type Doc, type Kind } from "../lib/api";
  import { nav } from "../lib/nav.svelte";
  type Props = { changed: () => void; body?: string; doc?: Doc; area?: Area; project?: string; kind?: Kind; title?: string };
  let { changed, body = "", doc, area = "personal", project = "", kind = "note", title = "" }: Props = $props();

  const start = untrack(() => body);
  let text = $state(start);
  let name = $state(untrack(() => title));
  let error = $state("");
  let busy = $state(false);
  let tagging = $state(false);
  let sure = $state(false);
  const where = $derived(doc?.area ?? area);
  const dirty = $derived(text !== start || (!doc && !!start));

  async function save() {
    if (busy) return;
    busy = true;
    error = "";
    try {
      const s = doc ? await api.save(doc.id, text) : await api.create(area, project, kind, name, text);
      changed();
      if (s.masked) {
        const p = await api.read(s.id);
        text = p.text;
        error = `Saved. ${s.masked === 1 ? "Something that looked like a key or password was" : `${s.masked} things that looked like keys or passwords were`} masked.`;
      } else if (doc) nav.back();
      else nav.go({ at: "doc", id: s.id }, true);
    } catch (e) {
      error = message(e);
    }
    busy = false;
  }
  async function tag() {
    tagging = true;
    error = "";
    try {
      const t = await api.tags(where, text);
      text = `${text.replace(/\n+Tags: .*\s*$/, "").trimEnd()}\n\nTags: ${t.join(", ")}\n`;
    } catch (e) {
      error = message(e);
    }
    tagging = false;
  }
  function keys(e: KeyboardEvent) {
    if (e.metaKey && (e.key === "s" || e.key === "Enter")) {
      e.preventDefault();
      save();
    }
  }
</script>

<svelte:window onkeydown={keys} />

<div class="page">
  {#if doc}<h1 class="title">{doc.title}</h1>{:else}
    <h1 class="title">New {kind} for {project}</h1>
    <!-- svelte-ignore a11y_autofocus -->
    <input class="field name" placeholder="Title" aria-label="Title" bind:value={name} autofocus={!title} />
  {/if}
  <textarea class="field" aria-label="Text" placeholder="Markdown" spellcheck="true" bind:value={text}></textarea>
  {#if error}<p class="error" role="status">{error}</p>{/if}
  <div class="tools">
    <button class="btn main" disabled={busy || !text.trim() || (!doc && !name.trim())} onclick={save}>{busy ? "Saving…" : "Save"}</button>
    {#if sure}<button class="btn bad" onclick={() => nav.back()}>Discard changes?</button><button class="btn" onclick={() => (sure = false)}>Keep editing</button>
    {:else}<button class="btn" onclick={() => (dirty ? (sure = true) : nav.back())}>Cancel</button>{/if}
    <button class="btn end" disabled={tagging || !text.trim()} onclick={tag}>{tagging ? "Thinking…" : "Suggest tags"}</button>
  </div>
</div>

<style>
  .name { margin-top: 14px; }
  textarea { display: block; height: calc(100vh - 230px); min-height: 220px; margin: 12px 0; padding: 12px 14px; font: 13px/1.6 var(--mono); resize: none; }
  .tools { display: flex; gap: 6px; margin-top: 12px; }
  .end { margin-left: auto; }
</style>
