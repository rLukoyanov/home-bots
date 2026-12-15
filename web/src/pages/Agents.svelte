<script>
  import { onMount } from 'svelte';
  import * as api from '../lib/api.js';

  let agents = $state([]);
  let error = $state('');
  let editingId = $state(null);
  let form = $state({ name: '', title: '', instructions: '', model: 'opencode-go/deepseek-v4.1-flash', workspace_dir: '', approval_mode: 'ask' });
  let saving = $state(false);

  onMount(load);

  async function load() {
    try {
      agents = await api.listAgents();
    } catch (e) {
      error = e.message;
    }
  }

  function resetForm() {
    editingId = null;
    form = { name: '', title: '', instructions: '', model: 'opencode-go/deepseek-v4.1-flash', workspace_dir: '', approval_mode: 'ask' };
  }

  function edit(a) {
    editingId = a.id;
    form = { name: a.name, title: a.title, instructions: a.instructions, model: a.model, workspace_dir: a.workspace_dir, approval_mode: a.approval_mode };
  }

  async function save() {
    if (!form.name.trim()) return;
    saving = true;
    error = '';
    try {
      if (editingId) {
        await api.updateAgent(editingId, { ...form });
      } else {
        await api.createAgent({ ...form });
      }
      resetForm();
      await load();
    } catch (e) {
      error = e.message;
    } finally {
      saving = false;
    }
  }

  async function remove(id) {
    if (!confirm('Delete this agent and its conversations?')) return;
    try {
      await api.deleteAgent(id);
      if (editingId === id) resetForm();
      await load();
    } catch (e) {
      error = e.message;
    }
  }
</script>

<div class="page">
  <h2>Agents</h2>
  {#if error}<div class="error">{error}</div>{/if}

  {#each agents as a (a.id)}
    <div class="card row">
      <div class="grow">
        <strong>{a.name}</strong>
        {#if a.title}<span class="muted"> · {a.title}</span>{/if}
        <div class="muted">{a.model} · {a.approval_mode === 'plan' ? 'plan only (no tools)' : 'ask first'}{#if a.workspace_dir} · {a.workspace_dir}{/if}</div>
      </div>
      <button onclick={() => edit(a)}>Edit</button>
      <button class="danger" onclick={() => remove(a.id)}>Delete</button>
    </div>
  {/each}

  <div class="card stack" style="margin-top: 16px;">
    <h3 style="margin: 0;">{editingId ? 'Edit agent' : 'New agent'}</h3>
    <label class="field"><span>Name</span><input bind:value={form.name} placeholder="Ops assistant" /></label>
    <label class="field"><span>Title</span><input bind:value={form.title} placeholder="Briefing helper" /></label>
    <label class="field"><span>Instructions</span><textarea bind:value={form.instructions} rows="5" placeholder="What should this agent do?"></textarea></label>
    <label class="field"><span>Model</span><input bind:value={form.model} /></label>
    <label class="field"><span>Workspace folder (empty = agentd's own folder)</span><input bind:value={form.workspace_dir} placeholder="/Users/you/Documents/project" /></label>
    <label class="field">
      <span>Approval mode</span>
      <select bind:value={form.approval_mode}>
        <option value="ask">Ask before edits and commands</option>
        <option value="plan">Plan only (no tools)</option>
      </select>
    </label>
    <div class="row">
      <button class="primary" onclick={save} disabled={saving || !form.name.trim()}>{editingId ? 'Save' : 'Create agent'}</button>
      {#if editingId}<button onclick={resetForm}>Cancel</button>{/if}
    </div>
  </div>
</div>
