<script lang="ts">
  import { api, bytes, message, type Apps, type Cleanable, type Done, type Item, type MacApp, type StorageOverview } from "../lib/api";

  const kinds = [["apps", "Apps and their data"], ["projects", "Projects"], ["caches", "Downloads and builds"], ["docker", "Docker"], ["tools", "Command-line tools"], ["temp", "Temporary files"]] as const;
  const groups: [Item["group"], string][] = [["temp", "Temporary files"], ["agents", "Coding agents"], ["downloads", "Downloads kept by your tools"], ["builds", "Project build files"], ["docker", "Docker"], ["apps", "Caches of apps and tools"]];
  const tabs = [["clean", "Clean up"], ["apps", "Apps"], ["left", "Leftovers"]] as const;

  let info = $state.raw<StorageOverview>();
  let list = $state.raw<Cleanable>();
  let mac = $state.raw<Apps>();
  let tab = $state<"clean" | "apps" | "left">("clean");
  let picked = $state<Record<string, boolean>>({});
  let open = $state("");
  let withData = $state(true);
  let sure = $state(false);
  let busy = $state(false);
  let measuring = $state(false);
  let error = $state("");
  let done = $state.raw<{ text: string; failed: string[]; trash: boolean }>();
  const fail = (e: unknown) => (error = message(e));

  async function measure() {
    measuring = true;
    sure = false;
    await Promise.all([
      api.storageMeasure().then((s) => (info = s)),
      api.storageItems().then((c) => {
        list = c;
        picked = Object.fromEntries(c.items.map((i) => [i.id, i.pick]));
      }),
      api.storageApps().then((a) => (mac = a)),
    ]).catch(fail);
    measuring = false;
  }
  api.storage().then((s) => (info ??= s), () => {});
  measure();

  const now = $derived(info?.now);
  const used = $derived(now ? now.total - now.free : 0);
  const parts = $derived.by(() => {
    if (!now) return [];
    const rows = kinds.map(([id, name], i) => ({ id: id as string, name: name as string, size: now.kinds[id] ?? 0, grew: info?.grown?.kinds[id], color: `var(--c${i + 1})` }));
    const rest = Math.max(0, used - rows.reduce((n, r) => n + r.size, 0));
    return [...rows, { id: "rest", name: "macOS and everything else", size: rest, grew: undefined, color: "var(--rest)" }];
  });
  const sections = $derived(groups.map(([id, name]) => ({ id, name, rows: (list?.items ?? []).filter((i) => i.group === id).sort((a, b) => +!!a.blocked - +!!b.blocked) })));
  const chosen = $derived((list?.items ?? []).filter((i) => picked[i.id] && !i.blocked));
  const total = $derived(chosen.reduce((n, i) => n + i.bytes, 0));
  const chosenLeft = $derived((mac?.leftovers ?? []).filter((l) => picked[l.id]));
  const date = (t: number) => new Date(t * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short" });
  const signed = (n: number) => `${n < 0 ? "−" : "+"}${bytes(n)}`;
  const short = (p: string) => p.replace(/^\/Users\/[^/]+/, "~");

  async function act(f: () => Promise<Done>, trash: boolean) {
    if (busy) return;
    busy = true;
    [error, done] = ["", undefined];
    try {
      const d = await f();
      done = { text: trash ? `Moved ${bytes(d.freed)} to the Trash. Empty it to get the space back.` : d.freed ? `Freed ${bytes(d.freed)}.` : "Nothing was freed.", failed: d.failed, trash };
      open = "";
      await measure();
    } catch (e) {
      fail(e);
    }
    [busy, sure] = [false, false];
  }
  const go = (t: typeof tab) => ([tab, sure, open, done, error] = [t, false, "", undefined, ""]);
  const expand = (a: MacApp) => ([open, withData] = [open === a.id ? "" : a.id, true]);
</script>

<div class="page">
  <div class="head">
    <div>
      <h1 class="title">Storage</h1>
      {#if now}<p class="muted num">{bytes(used)} used, {bytes(now.free)} free</p>{/if}
    </div>
    <button class="btn" disabled={measuring || busy} onclick={measure}>{measuring ? "Measuring…" : "Measure again"}</button>
  </div>

  {#if now}
    <div class="bar" role="img" aria-label={parts.map((p) => `${p.name} ${bytes(p.size)}`).join(", ")}>
      {#each parts.filter((p) => p.size > 0) as p (p.id)}<span style:flex-grow={p.size} style:background={p.color} title="{p.name}: {bytes(p.size)}, {Math.round((p.size / used) * 100)}% of used space"></span>{/each}
    </div>
    <table>
      <thead><tr><th>What</th><th class="n">Size</th><th class="n">{info?.grown ? `Since ${date(info.grown.since)}` : ""}</th></tr></thead>
      <tbody>
        {#each parts as p (p.id)}
          <tr><td><i style:background={p.color}></i>{p.name}</td><td class="n num">{bytes(p.size)}</td><td class="n num faint">{p.grew !== undefined && Math.abs(p.grew) >= 5e7 ? signed(p.grew) : ""}</td></tr>
        {/each}
      </tbody>
    </table>
    {#if info?.grown?.places.length}
      <h2>What grew most</h2>
      <ul class="grew">{#each info.grown.places as [name, n] (name)}<li><span>{name}</span><b class="num">{signed(n)}</b></li>{/each}</ul>
    {:else if info && !info.grown}
      <p class="muted note">Brain now measures this once a day. What grew shows up here from tomorrow.</p>
    {/if}
  {/if}

  <div class="tabs" role="tablist">
    {#each tabs as [id, name] (id)}<button role="tab" aria-selected={tab === id} class={{ on: tab === id }} onclick={() => go(id)}>{name}{#if id === "left" && mac?.leftovers.length}<span class="num">{mac.leftovers.length}</span>{/if}</button>{/each}
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if done}
    <div class="done" role="status">
      <p>{done.text}{#if done.trash}<button class="btn" onclick={() => api.storageOpen("trash").catch(fail)}>Open Trash</button>{/if}</p>
      {#each done.failed as f (f)}<p class="muted">Not done. {f}</p>{/each}
    </div>
  {/if}

  {#if tab === "clean"}
    {#if !list}<p class="empty">{measuring ? "Looking for things to clean…" : ""}</p>
    {:else if !list.items.length}<p class="empty">Nothing worth cleaning.</p>
    {:else}
      <p class="muted">Everything here can be downloaded or built again, or was only temporary. Your code, databases, documents and old chats are never on this list.</p>
      {#each sections as g (g.id)}
        {#if g.rows.length}
          <h2>{g.name}</h2>
          {#each g.rows as i (i.id)}
            <label class={{ off: !!i.blocked }}>
              <input type="checkbox" disabled={!!i.blocked || busy} bind:checked={picked[i.id]} onchange={() => (sure = false)} />
              <span class="what">{i.name}<small>{i.blocked ?? i.detail}</small></span>
              <span class="num">{bytes(i.bytes)}</span>
            </label>
          {/each}
        {/if}
      {/each}
      {#if list.volumes > 1e6}<p class="muted note">Docker volumes hold another <span class="num">{bytes(list.volumes)}</span>. They can contain databases, so Brain never removes them.</p>{/if}
      {#if !list.docker}<p class="muted note">Docker isn't running, so its images aren't listed.</p>{/if}
      <div class="foot">
        {#if sure}
          <button class="btn bad" disabled={busy} onclick={() => act(() => api.storageClean(chosen.map((i) => i.id)), false)}>{busy ? "Cleaning…" : `Delete ${bytes(total)}`}</button>
          <button class="btn" disabled={busy} onclick={() => (sure = false)}>Cancel</button>
          <span class="muted">This skips the Trash.</span>
        {:else}
          <button class="btn main" disabled={!chosen.length || busy || measuring} onclick={() => (sure = true)}>{chosen.length ? `Clean up ${bytes(total)}` : "Clean up"}</button>
          <span class="muted">{chosen.length} selected</span>
        {/if}
      </div>
    {/if}
  {:else if !mac}<p class="empty">{measuring ? "Looking at your apps…" : ""}</p>
  {:else if tab === "apps"}
    {#each mac.apps as a (a.id + a.path)}
      <div class="app">
        <button class="line" aria-expanded={open === a.id} onclick={() => expand(a)}>
          <span class="what">{a.name}<small>{a.used ? `Last used ${a.used}` : "Last use unknown"}</small></span>
          <span class="num">{bytes(a.bytes + a.data_bytes)}</span>
        </button>
        {#if open === a.id}
          <div class="more">
            <p class="part"><span>{short(a.path)}</span><span class="num">{bytes(a.bytes)}</span></p>
            {#each a.data as p (p.path)}<p class="part"><span>{short(p.path)}</span><span class="num">{bytes(p.bytes)}</span></p>{/each}
            {#if a.note}<p class="muted">{a.note}</p>{/if}
            {#if a.removable}
              {#if a.data.length}<label class="plain"><input type="checkbox" bind:checked={withData} />Also remove its data and settings</label>{/if}
              <div class="acts">
                <button class="btn bad" disabled={a.running || busy} onclick={() => act(() => api.storageUninstall(a.id, withData), true)}>{busy ? "Moving…" : "Move to Trash"}</button>
                {#if a.running}<span class="muted">Quit {a.name} first.</span>{/if}
              </div>
            {/if}
          </div>
        {/if}
      </div>
    {/each}
    {#if !mac.full_access}
      <p class="muted note">macOS hides some apps' data. To count and remove it too, turn on Full Disk Access for Brain. <button class="btn" onclick={() => api.storageOpen("access").catch(fail)}>Open System Settings</button></p>
    {/if}
  {:else if !mac.leftovers.length}<p class="empty">No leftovers found.</p>
  {:else}
    <p class="muted">No installed app seems to own these. Check the names first. They go to the Trash.</p>
    {#each mac.leftovers as l (l.id)}
      <label>
        <input type="checkbox" disabled={busy} bind:checked={picked[l.id]} />
        <span class="what">{l.id.replace(/^(cask|folder|startup):/, "")}<small>{l.detail}</small>{#each l.parts as p (p.path)}<small>{short(p.path)}</small>{/each}</span>
        <span class="num">{bytes(l.bytes)}</span>
      </label>
    {/each}
    <div class="foot">
      <button class="btn main" disabled={!chosenLeft.length || busy} onclick={() => act(() => api.storageLeftovers(chosenLeft.map((l) => l.id)), true)}>{busy ? "Removing…" : "Remove selected"}</button>
      <span class="muted">{chosenLeft.length} selected</span>
    </div>
  {/if}
</div>

<style>
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 16px; }
  .bar { display: flex; gap: 2px; height: 8px; margin: 20px 0 12px; border-radius: 4px; overflow: hidden; }
  .bar span { flex: 0 1 0; min-width: 2px; }
  table { width: 100%; border-collapse: collapse; }
  th { font-weight: 400; font-size: 12px; color: var(--faint); text-align: left; padding: 2px 0; }
  td { padding: 4px 0; border-top: 1px solid var(--line); }
  .n { text-align: right; width: 110px; }
  i { display: inline-block; width: 9px; height: 9px; margin-right: 9px; border-radius: 3px; }
  h2 { margin: 24px 0 4px; font-size: 14px; font-weight: 620; }
  .grew { list-style: none; margin: 0; padding: 0; }
  .grew li { display: flex; justify-content: space-between; padding: 3px 0; }
  .grew b { font-weight: 550; }
  .note { margin-top: 14px; }
  .note .btn { display: flex; width: fit-content; margin-top: 8px; }
  .tabs { display: flex; gap: 18px; margin: 28px 0 14px; border-bottom: 1px solid var(--line); }
  .tabs button { padding: 6px 0 8px; margin-bottom: -1px; border-bottom: 2px solid transparent; color: var(--soft); }
  .tabs button:hover { color: var(--text); }
  .tabs .on { color: var(--text); font-weight: 550; border-color: var(--accent); }
  .tabs span { margin-left: 5px; font-size: 12px; font-weight: 400; color: var(--faint); }
  label, .line { display: flex; align-items: flex-start; gap: 11px; width: calc(100% + 20px); margin: 0 -10px; padding: 7px 10px; border-radius: 7px; }
  label:hover, .line:hover { background: var(--hover); }
  .off { color: var(--faint); }
  .plain { padding: 4px 0; margin: 6px 0 0; width: auto; gap: 8px; }
  .plain:hover { background: none; }
  input[type="checkbox"] { flex: none; width: 15px; height: 15px; margin: 2px 0 0; accent-color: var(--accent); }
  .what { flex: 1; min-width: 0; font-weight: 500; overflow-wrap: anywhere; }
  small { display: block; font-size: 12.5px; font-weight: 400; color: var(--soft); }
  .more { margin: 2px 0 12px; padding: 8px 0 4px 14px; border-left: 2px solid var(--line); }
  .part { display: flex; justify-content: space-between; gap: 16px; padding: 2px 0; font-size: 12.5px; color: var(--soft); overflow-wrap: anywhere; user-select: text; }
  .part .num { white-space: nowrap; }
  .acts { display: flex; align-items: center; gap: 10px; margin-top: 10px; }
  .foot { position: sticky; bottom: 0; display: flex; align-items: center; gap: 10px; margin-top: 16px; padding: 12px 0; background: var(--bg); border-top: 1px solid var(--line); }
  .done { margin-bottom: 14px; padding: 9px 12px; border: 1px solid var(--line); border-left: 3px solid var(--accent); border-radius: 7px; background: var(--raised); user-select: text; }
  .done .btn { margin-left: 10px; }
</style>
