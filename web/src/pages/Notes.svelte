<script>
  import { onMount } from 'svelte';
  import * as api from '../lib/api.js';

  let notes = $state([]);
  let agents = $state([]);
  let q = $state('');
  let error = $state('');
  let editingId = $state(null);
  let form = $state({ title: '', body: '', agent_id: '' });
  let saving = $state(false);

  onMount(async () => {
    try {
      agents = await api.listAgents();
    } catch {}
    await load();
  });

  async function load() {
    error = '';
    try {
      notes = await api.listNotes(null, q.trim());
    } catch (e) {
      error = e.message;
    }
  }

  function resetForm() {
    editingId = null;
    form = { title: '', body: '', agent_id: '' };
  }

  function edit(n) {
    editingId = n.id;
    form = { title: n.title, body: n.body, agent_id: n.agent_id ? String(n.agent_id) : '' };
  }

  async function save() {
    if (!form.title.trim() || !form.body.trim()) return;
    saving = true;
    error = '';
    const payload = {
      title: form.title.trim(),
      body: form.body.trim(),
      agent_id: form.agent_id ? Number(form.agent_id) : null,
    };
    try {
      if (editingId) {
        await api.updateNote(editingId, payload);
      } else {
        await api.createNote(payload);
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
    if (!confirm('Delete this note?')) return;
    try {
      await api.deleteNote(id);
      if (editingId === id) resetForm();
      await load();
    } catch (e) {
      error = e.message;
    }
  }

  function agentName(id) {
    if (!id) return 'All agents';
    return agents.find((a) => a.id === id)?.name || `Agent ${id}`;
  }
</script>

<div class="page">
  <h2>Memory notes</h2>
  {#if error}<div class="error">{error}</div>{/if}

  <div class="row" style="margin-bottom: 12px;">
    <input class="grow" bind:value={q} placeholder="Search notes…" onkeydown={(e) => e.key === 'Enter' && load()} />
    <button onclick={load}>Search</button>
  </div>

  {#if notes.length === 0}<p class="muted">No notes yet. Notes are added to every agent's prompt as memory.</p>{/if}
  {#each notes as n (n.id)}
    <div class="card">
      <div class="row">
        <strong class="grow">{n.title}</strong>
        <span class="badge">{agentName(n.agent_id)}</span>
      </div>
      <div style="white-space: pre-wrap; margin: 6px 0;">{n.body}</div>
      <div class="row">
        <button onclick={() => edit(n)}>Edit</button>
        <button class="danger" onclick={() => remove(n.id)}>Delete</button>
      </div>
    </div>
  {/each}

  <div class="card stack" style="margin-top: 16px;">
    <h3 style="margin: 0;">{editingId ? 'Edit note' : 'New note'}</h3>
    <label class="field"><span>Title</span><input bind:value={form.title} /></label>
    <label class="field"><span>Body</span><textarea bind:value={form.body} rows="4"></textarea></label>
    <label class="field">
      <span>Visible to</span>
      <select bind:value={form.agent_id}>
        <option value="">All agents</option>
        {#each agents as a}
          <option value={String(a.id)}>{a.name} only</option>
        {/each}
      </select>
    </label>
    <div class="row">
      <button class="primary" onclick={save} disabled={saving || !form.title.trim() || !form.body.trim()}>{editingId ? 'Save note' : 'Add note'}</button>
      {#if editingId}<button onclick={resetForm}>Cancel</button>{/if}
    </div>
  </div>
</div>
