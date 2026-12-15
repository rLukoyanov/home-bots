<script>
  import { onMount, onDestroy } from 'svelte';
  import * as api from '../lib/api.js';

  let { onNavigate } = $props();

  let threads = $state([]);
  let agents = $state([]);
  let currentId = $state(null);
  let messages = $state([]);
  let approvals = $state([]);
  let streaming = $state('');
  let thoughts = $state('');
  let tools = $state([]);
  let running = $state(false);
  let error = $state('');
  let input = $state('');
  let newAgentId = $state('');
  let showThoughts = $state(false);
  let alive = true;
  let abort = null;

  onMount(() => {
    refreshLists();
    return () => {
      alive = false;
      if (abort) abort.abort();
    };
  });

  async function refreshLists() {
    try {
      const [t, a] = await Promise.all([api.listThreads(), api.listAgents()]);
      threads = t;
      agents = a;
      if (agents.length && !newAgentId) newAgentId = String(agents[0].id);
      if (!currentId && threads.length) openThread(threads[0].id);
    } catch (e) {
      error = e.message;
    }
  }

  async function openThread(id) {
    if (abort) abort.abort();
    currentId = id;
    error = '';
    streaming = '';
    thoughts = '';
    tools = [];
    running = false;
    try {
      const d = await api.getThread(id);
      if (currentId !== id) return;
      messages = d.messages;
      approvals = d.pending_approvals;
    } catch (e) {
      error = e.message;
      return;
    }
    const ctrl = new AbortController();
    abort = ctrl;
    runStream(id, ctrl);
  }

  async function runStream(id, ctrl) {
    while (alive && currentId === id && !ctrl.signal.aborted) {
      try {
        await api.streamThreadEvents(id, (ev) => {
          if (alive && currentId === id) handleEvent(ev);
        }, ctrl.signal);
      } catch {
        if (ctrl.signal.aborted) return;
      }
      await new Promise((r) => setTimeout(r, 1500));
    }
  }

  function handleEvent(ev) {
    switch (ev.type) {
      case 'turn_started':
        running = true;
        error = '';
        streaming = '';
        thoughts = '';
        tools = [];
        break;
      case 'text':
        streaming += ev.delta;
        break;
      case 'thought':
        thoughts += ev.delta;
        break;
      case 'tool': {
        const i = tools.findIndex((t) => t.id === ev.tool_call_id);
        const item = { id: ev.tool_call_id, title: ev.title, status: ev.status };
        if (i >= 0) tools[i] = { ...tools[i], ...item };
        else tools = [...tools, item];
        break;
      }
      case 'approval':
        approvals = [...approvals.filter((a) => a.id !== ev.approval.id), ev.approval];
        break;
      case 'approval_decided':
        approvals = approvals.filter((a) => a.id !== ev.approval.id);
        break;
      case 'done':
        running = false;
        if (ev.message) messages = [...messages, ev.message];
        streaming = '';
        thoughts = '';
        tools = [];
        refreshThreadsOnly();
        break;
      case 'error':
        running = false;
        error = ev.error;
        streaming = '';
        thoughts = '';
        tools = [];
        break;
    }
  }

  async function refreshThreadsOnly() {
    try {
      threads = await api.listThreads();
    } catch {}
  }

  async function newChat() {
    if (!agents.length) return;
    try {
      const agentId = Number(newAgentId || agents[0].id);
      const t = await api.createThread(agentId, 'New conversation');
      threads = [t, ...threads];
      await openThread(t.id);
    } catch (e) {
      error = e.message;
    }
  }

  async function send() {
    const text = input.trim();
    if (!text || running) return;
    if (!currentId) {
      await newChat();
      if (!currentId) return;
    }
    input = '';
    error = '';
    messages = [...messages, { id: -Date.now(), role: 'user', content: text }];
    try {
      await api.sendMessage(currentId, text);
    } catch (e) {
      error = e.message;
      running = false;
    }
  }

  async function decide(id, allow) {
    try {
      await api.decideApproval(id, allow);
      approvals = approvals.filter((a) => a.id !== id);
    } catch (e) {
      error = e.message;
    }
  }

  async function removeThread(id, e) {
    e.stopPropagation();
    if (!confirm('Delete this conversation?')) return;
    try {
      await api.deleteThread(id);
      threads = threads.filter((t) => t.id !== id);
      if (currentId === id) {
        if (abort) abort.abort();
        currentId = null;
        messages = [];
        approvals = [];
        if (threads.length) openThread(threads[0].id);
      }
    } catch (err) {
      error = err.message;
    }
  }

  function onKeydown(e) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    }
  }
</script>

<div class="chat-page">
  <aside class="threads">
    <div class="row" style="margin-bottom: 8px;">
      {#if agents.length}
        <select class="grow" bind:value={newAgentId} aria-label="Agent">
          {#each agents as a}
            <option value={String(a.id)}>{a.name}</option>
          {/each}
        </select>
        <button class="primary" onclick={newChat}>+ New</button>
      {:else}
        <button class="primary grow" onclick={() => onNavigate('agents')}>Create an agent first</button>
      {/if}
    </div>
    {#if threads.length === 0}
      <p class="muted">No conversations yet.</p>
    {/if}
    {#each threads as t (t.id)}
      <div class="thread-row" class:active={t.id === currentId} onclick={() => openThread(t.id)} role="button" tabindex="0" onkeydown={(e) => e.key === 'Enter' && openThread(t.id)}>
        <div class="grow">
          <div class="title">{t.title}</div>
          <div class="muted">{t.agent_name}</div>
        </div>
        <button class="danger small" onclick={(e) => removeThread(t.id, e)} aria-label="Delete conversation">×</button>
      </div>
    {/each}
  </aside>

  <section class="conversation">
    {#if !currentId}
      <div class="empty">
        <h2>agentd</h2>
        <p class="muted">Pick an agent and start a conversation.</p>
      </div>
    {:else}
      <div class="messages">
        {#each messages as m (m.id)}
          <div class="msg {m.role}">
            <div class="role">{m.role === 'user' ? 'You' : 'Agent'}</div>
            <div class="body">{m.content}</div>
          </div>
        {/each}
        {#if streaming}
          <div class="msg assistant">
            <div class="role">Agent</div>
            <div class="body">{streaming}<span class="cursor">▍</span></div>
          </div>
        {:else if running}
          <div class="msg assistant">
            <div class="role">Agent</div>
            <div class="muted">Working…</div>
          </div>
        {/if}
        {#if tools.length}
          <div class="tools">
            {#each tools as t (t.id)}
              <div class="tool"><span class="badge">{t.status || 'running'}</span> {t.title}</div>
            {/each}
          </div>
        {/if}
        {#if thoughts}
          <details class="thoughts" bind:open={showThoughts}>
            <summary>Reasoning</summary>
            <div class="thought-text">{thoughts}</div>
          </details>
        {/if}
      </div>

      {#if error}
        <div class="error" style="margin: 8px 12px;">{error}</div>
      {/if}

      {#each approvals as a (a.id)}
        <div class="approval">
          <div class="approval-title">Permission needed: {a.title}</div>
          <pre class="code">{a.options_json}</pre>
          <div class="row">
            <button class="primary" onclick={() => decide(a.id, true)}>Allow once</button>
            <button class="danger" onclick={() => decide(a.id, false)}>Deny</button>
          </div>
        </div>
      {/each}

      <div class="composer">
        <textarea bind:value={input} onkeydown={onKeydown} placeholder="Write a message…" rows="2" disabled={running}></textarea>
        <button class="primary" onclick={send} disabled={running || !input.trim()}>Send</button>
      </div>
    {/if}
  </section>
</div>

<style>
  .chat-page { display: grid; grid-template-columns: 260px 1fr; height: 100%; min-height: 0; }
  .threads { border-right: 1px solid var(--border); padding: 12px; overflow-y: auto; }
  .thread-row { display: flex; align-items: center; gap: 8px; padding: 8px; border-radius: 8px; cursor: pointer; }
  .thread-row.active, .thread-row:hover { background: var(--panel); }
  .thread-row .title { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .thread-row .small { padding: 2px 8px; }
  .conversation { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .messages { flex: 1; overflow-y: auto; padding: 16px; display: flex; flex-direction: column; gap: 10px; }
  .msg { max-width: 85%; padding: 8px 12px; border-radius: 12px; background: var(--panel); border: 1px solid var(--border); }
  .msg.user { align-self: flex-end; background: var(--accent); border-color: var(--accent); color: var(--accent-text); }
  .msg.user .role { color: color-mix(in srgb, var(--accent-text) 75%, transparent); }
  .role { font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; opacity: 0.7; margin-bottom: 2px; }
  .body { white-space: pre-wrap; word-break: break-word; }
  .cursor { animation: blink 1s step-end infinite; }
  @keyframes blink { 50% { opacity: 0; } }
  .tools { display: flex; flex-direction: column; gap: 4px; }
  .tool { font-size: 13px; color: var(--muted); }
  .thoughts { font-size: 13px; color: var(--muted); }
  .thought-text { white-space: pre-wrap; margin-top: 6px; }
  .approval { margin: 0 12px 8px; padding: 10px; border: 1px solid var(--warn); border-radius: var(--radius); background: var(--panel); }
  .approval-title { font-weight: 600; margin-bottom: 6px; }
  .composer { display: flex; gap: 8px; padding: 12px; border-top: 1px solid var(--border); }
  .composer textarea { flex: 1; }
  .empty { margin: auto; text-align: center; padding: 24px; }
  @media (max-width: 720px) {
    .chat-page { grid-template-columns: 1fr; grid-template-rows: auto 1fr; }
    .threads { border-right: none; border-bottom: 1px solid var(--border); max-height: 30vh; }
    .msg { max-width: 95%; }
  }
</style>
