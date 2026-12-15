<script>
  import { onMount } from 'svelte';
  import * as api from '../lib/api.js';

  let routines = $state([]);
  let agents = $state([]);
  let runs = $state({});
  let error = $state('');
  let editingId = $state(null);
  let form = $state({ agent_id: '', name: '', prompt: '', cron_expr: '0 9 * * 1-5', enabled: false });
  let saving = $state(false);

  onMount(async () => {
    try {
      agents = await api.listAgents();
      if (agents.length) form.agent_id = String(agents[0].id);
    } catch {}
    await load();
  });

  async function load() {
    try {
      routines = await api.listRoutines();
    } catch (e) {
      error = e.message;
    }
  }

  function resetForm() {
    editingId = null;
    form = { agent_id: agents[0] ? String(agents[0].id) : '', name: '', prompt: '', cron_expr: '0 9 * * 1-5', enabled: false };
  }

  function edit(r) {
    editingId = r.id;
    form = { agent_id: String(r.agent_id), name: r.name, prompt: r.prompt, cron_expr: r.cron_expr, enabled: r.enabled };
  }

  async function save() {
    if (!form.name.trim() || !form.prompt.trim() || !form.agent_id) return;
    saving = true;
    error = '';
    try {
      if (editingId) {
        await api.updateRoutine(editingId, {
          name: form.name.trim(),
          prompt: form.prompt.trim(),
          cron_expr: form.cron_expr.trim(),
          enabled: form.enabled,
        });
      } else {
        await api.createRoutine({
          agent_id: Number(form.agent_id),
          name: form.name.trim(),
          prompt: form.prompt.trim(),
          cron_expr: form.cron_expr.trim(),
          enabled: form.enabled,
        });
      }
      resetForm();
      await load();
    } catch (e) {
      error = e.message;
    } finally {
      saving = false;
    }
  }

  async function toggle(r) {
    try {
      await api.updateRoutine(r.id, { enabled: !r.enabled });
      await load();
    } catch (e) {
      error = e.message;
    }
  }

  async function runNow(r) {
    try {
      await api.runRoutine(r.id);
      alert(`Started "${r.name}". Open a new "Routine: ${r.name}" conversation in Chat to see the answer.`);
    } catch (e) {
      error = e.message;
    }
  }

  async function loadRuns(r) {
    try {
      const list = await api.routineRuns(r.id);
      runs = { ...runs, [r.id]: list };
    } catch (e) {
      error = e.message;
    }
  }

  async function remove(r) {
    if (!confirm(`Delete routine "${r.name}"?`)) return;
    try {
      await api.deleteRoutine(r.id);
      await load();
    } catch (e) {
      error = e.message;
    }
  }

  function agentName(id) {
    return agents.find((a) => a.id === id)?.name || `Agent ${id}`;
  }
</script>

<div class="page">
  <h2>Routines</h2>
  <p class="muted">Scheduled runs in a fresh conversation, without tools. A 5-field cron: <code>0 9 * * 1-5</code> is weekdays at 09:00.</p>
  {#if error}<div class="error">{error}</div>{/if}

  {#if routines.length === 0}<p class="muted" style="margin-top: 12px;">No routines yet.</p>{/if}
  {#each routines as r (r.id)}
    <div class="card">
      <div class="row">
        <strong class="grow">{r.name}</strong>
        <span class="badge" class:ok={r.enabled} class:warn={!r.enabled}>{r.enabled ? 'enabled' : 'paused'}</span>
      </div>
      <div class="muted">{agentName(r.agent_id)} · <code>{r.cron_expr}</code>{#if r.next_run_at} · next: {r.next_run_at}{/if}</div>
      <div style="white-space: pre-wrap; margin: 6px 0;">{r.prompt}</div>
      <div class="row">
        <button onclick={() => toggle(r)}>{r.enabled ? 'Pause' : 'Enable'}</button>
        <button onclick={() => runNow(r)}>Run now</button>
        <button onclick={() => edit(r)}>Edit</button>
        <button onclick={() => loadRuns(r)}>Runs</button>
        <button class="danger" onclick={() => remove(r)}>Delete</button>
      </div>
      {#if runs[r.id]}
        <div style="margin-top: 8px;">
          {#if runs[r.id].length === 0}<span class="muted">No runs yet.</span>{/if}
          {#each runs[r.id] as run (run.id)}
            <div class="card" style="margin: 6px 0;">
              <div class="row"><span class="badge" class:ok={run.status === 'done'}>{run.status}</span><span class="muted">{run.started_at}</span></div>
              <pre class="code">{run.output || '(no output)'}</pre>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/each}

  <div class="card stack" style="margin-top: 16px;">
    <h3 style="margin: 0;">{editingId ? 'Edit routine' : 'New routine'}</h3>
    <label class="field">
      <span>Agent</span>
      <select bind:value={form.agent_id} disabled={Boolean(editingId)}>
        {#each agents as a}
          <option value={String(a.id)}>{a.name}</option>
        {/each}
      </select>
    </label>
    <label class="field"><span>Name</span><input bind:value={form.name} placeholder="Morning brief" /></label>
    <label class="field"><span>Prompt</span><textarea bind:value={form.prompt} rows="4" placeholder="Write a short morning brief based on my notes."></textarea></label>
    <label class="field"><span>Cron expression</span><input bind:value={form.cron_expr} placeholder="0 9 * * 1-5" /></label>
    <label class="row"><input type="checkbox" bind:checked={form.enabled} style="width: auto;" /> <span>Enable right away</span></label>
    <div class="row">
      <button class="primary" onclick={save} disabled={saving || !form.name.trim() || !form.prompt.trim()} >{editingId ? 'Save routine' : 'Create routine'}</button>
      {#if editingId}<button onclick={resetForm}>Cancel</button>{/if}
    </div>
  </div>
</div>
