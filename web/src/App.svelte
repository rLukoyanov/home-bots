<script>
  import { needsPairing } from './lib/api.js';
  import Chat from './pages/Chat.svelte';
  import Agents from './pages/Agents.svelte';
  import Notes from './pages/Notes.svelte';
  import Routines from './pages/Routines.svelte';
  import Pair from './pages/Pair.svelte';

  let paired = $state(!needsPairing());
  let tab = $state('chat');

  const tabs = [
    { id: 'chat', label: 'Chat' },
    { id: 'agents', label: 'Agents' },
    { id: 'notes', label: 'Notes' },
    { id: 'routines', label: 'Routines' },
    { id: 'pair', label: 'Pair' },
  ];

  function onPaired() {
    paired = true;
    tab = 'chat';
  }

  function navigate(id) {
    tab = id;
  }
</script>

{#if !paired}
  <Pair standalone onPaired={onPaired} />
{:else}
  <div class="shell">
    <header>
      <strong class="brand">agentd</strong>
      <nav>
        {#each tabs as t}
          <button class:active={tab === t.id} onclick={() => (tab = t.id)}>{t.label}</button>
        {/each}
      </nav>
    </header>
    <main>
      {#if tab === 'chat'}
        <Chat onNavigate={navigate} />
      {:else if tab === 'agents'}
        <Agents />
      {:else if tab === 'notes'}
        <Notes />
      {:else if tab === 'routines'}
        <Routines />
      {:else if tab === 'pair'}
        <Pair />
      {/if}
    </main>
  </div>
{/if}

<style>
  .shell { display: flex; flex-direction: column; height: 100vh; height: 100dvh; }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: calc(8px + env(safe-area-inset-top, 0px)) 12px 8px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    flex-wrap: wrap;
  }
  .brand { font-weight: 800; letter-spacing: -0.02em; }
  nav { display: flex; gap: 6px; flex-wrap: wrap; }
  nav button { border: none; background: transparent; padding: 6px 10px; }
  nav button.active { background: var(--accent); color: var(--accent-text); }
  main { flex: 1; min-height: 0; overflow: auto; }
  @media (max-width: 720px) {
    header { padding: calc(6px + env(safe-area-inset-top, 0px)) 8px 6px; gap: 6px; }
    nav { width: 100%; justify-content: space-between; }
    nav button { padding: 6px 8px; font-size: 13px; flex: 1; }
  }
</style>
