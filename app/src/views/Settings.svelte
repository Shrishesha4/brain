<script lang="ts">
  import { api, message, type AiState } from "../lib/api";
  let ai = $state<AiState>();
  let key = $state("");
  let error = $state("");
  let saved = $state(false);
  const get = () => api.aiState().then((s) => (ai = s), (e) => (error = message(e)));
  get();

  async function run(f: () => Promise<AiState>) {
    error = "";
    saved = false;
    try {
      ai = await f();
      saved = true;
    } catch (e) {
      const why = message(e);
      await get();
      error = why;
    }
  }
  const save = () => ai && run(() => api.aiSettings($state.snapshot(ai!.settings)));
  const setKey = (v: string | null) => run(() => api.aiKey(v)).then(() => (key = ""));
</script>

<div class="page">
  <h1 class="title">Settings</h1>
  {#if ai}
    <section>
      <h2>OpenRouter key</h2>
      <p class="muted">Used for Ask, handoff summaries and tags. Search works without it. The key is kept in your Mac's Keychain.</p>
      {#if ai.has_key}
        <div class="line"><span>A key is saved.</span><button class="btn bad" onclick={() => setKey(null)}>Remove key</button></div>
      {:else}
        <form class="line" onsubmit={(e) => (e.preventDefault(), setKey(key))}>
          <input class="field" type="password" placeholder="Paste your key" aria-label="OpenRouter key" autocomplete="off" bind:value={key} />
          <button class="btn main" disabled={!key.trim()}>Save key</button>
        </form>
      {/if}
    </section>
    <section>
      <h2>What AI may read</h2>
      <label><input type="checkbox" bind:checked={ai.settings.ai_personal} onchange={save} /><span>Personal projects</span></label>
      <label><input type="checkbox" bind:checked={ai.settings.ai_work} onchange={save} /><span>Work projects and shared notes<small>Matching passages are sent to OpenRouter. Check that your employer allows it.</small></span></label>
    </section>
    <section>
      <h2>Monthly limit</h2>
      <div class="line"><label class="cap">$<input class="field num" type="number" min="0" max="500" step="1" aria-label="Monthly limit in US dollars" bind:value={ai.settings.monthly_cap_usd} onchange={save} /></label><span class="muted num">${ai.spent.toFixed(ai.spent < 0.1 && ai.spent > 0 ? 4 : 2)} used this month. AI stops at the limit.</span></div>
    </section>
    <section>
      <h2>Models</h2>
      <div class="models">
        <label for="m1">First choice</label><input id="m1" class="field" spellcheck="false" bind:value={ai.settings.model} onchange={save} />
        <label for="m2">If that fails</label><input id="m2" class="field" spellcheck="false" bind:value={ai.settings.fallback} onchange={save} />
      </div>
    </section>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{:else if saved}<p class="muted" role="status">Saved.</p>{/if}
</div>

<style>
  section { padding: 20px 0; border-bottom: 1px solid var(--line); margin-bottom: 0; }
  section:last-of-type { border: 0; }
  h2 { font-size: 14px; font-weight: 620; margin-bottom: 4px; }
  .line { display: flex; align-items: center; gap: 10px; margin-top: 10px; }
  .line > .field { max-width: 380px; }
  label { display: flex; align-items: flex-start; gap: 9px; padding: 5px 0; }
  input[type="checkbox"] { width: 15px; height: 15px; margin: 2px 0 0; accent-color: var(--accent); }
  small { display: block; font-size: 12.5px; color: var(--soft); }
  .cap { align-items: center; gap: 5px; } .cap .field { width: 84px; }
  .models { display: grid; grid-template-columns: max-content minmax(0, 380px); gap: 8px 16px; align-items: center; margin-top: 8px; }
</style>
