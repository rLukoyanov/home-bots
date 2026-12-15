<script>
  import { onMount } from 'svelte';
  import * as api from '../lib/api.js';

  let { standalone = false, onPaired = () => {} } = $props();

  let server = $state(initialServer());
  let code = $state('');
  let deviceName = $state('iPhone');
  let error = $state('');
  let busy = $state(false);
  let pairing = $state(null);
  let devices = $state([]);
  let canScan = $state(typeof window !== 'undefined' && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window));

  async function scanQr() {
    error = '';
    try {
      const mod = await import('@tauri-apps/plugin-barcode-scanner');
      const res = await mod.scan({ windowed: false, formats: [mod.Format.QRCode] });
      applyPayload(res.content);
    } catch (e) {
      error = e?.message || String(e);
    }
  }

  function applyPayload(content) {
    try {
      const u = new URL(content);
      if (u.protocol !== 'agentd:') throw new Error('protocol');
      const srv = u.searchParams.get('server');
      const c = u.searchParams.get('code');
      if (srv) server = srv;
      if (c) code = c;
    } catch {
      error = 'This is not an agentd pairing QR code.';
    }
  }

  function initialServer() {
    const saved = localStorage.getItem('agentd_server');
    if (saved) return saved;
    if (typeof location !== 'undefined' && location.protocol.startsWith('http')) return location.origin;
    return '';
  }

  onMount(async () => {
    if (!standalone) {
      try {
        devices = await api.listDevices();
      } catch (e) {
        error = e.message;
      }
    }
  });

  async function connect() {
    error = '';
    if (!server.trim()) {
      error = 'Enter the server address shown on your Mac.';
      return;
    }
    if (!code.trim()) {
      error = 'Enter the pairing code.';
      return;
    }
    busy = true;
    try {
      await api.pairWithServer(server.trim(), code, deviceName.trim() || 'Phone');
      onPaired();
    } catch (e) {
      error = e.message;
    } finally {
      busy = false;
    }
  }

  async function createCode() {
    error = '';
    busy = true;
    try {
      pairing = await api.createPairingCode();
    } catch (e) {
      error = e.message;
    } finally {
      busy = false;
    }
  }

  async function reloadDevices() {
    try {
      devices = await api.listDevices();
    } catch (e) {
      error = e.message;
    }
  }

  async function revoke(d) {
    if (!confirm(`Revoke "${d.name}"?`)) return;
    try {
      await api.revokeDevice(d.id);
      await reloadDevices();
    } catch (e) {
      error = e.message;
    }
  }

  function forget() {
    api.clearConnection();
    location.reload();
  }
</script>

<div class="page" class:standalone>
  {#if standalone}
    <h2>Connect to agentd</h2>
    <p class="muted">Enter the server address and the 8-character code from your Mac (the Pair tab in the agentd web app).</p>
  {:else}
    <h2>Phone pairing</h2>
    <p class="muted">Create a one-time code, scan the QR from the agentd app on your phone (or type address + code), valid for 5 minutes.</p>
  {/if}

  {#if error}<div class="error">{error}</div>{/if}

  <div class="card stack">
    <label class="field"><span>Server address</span><input bind:value={server} placeholder="http://192.168.0.3:8788" autocapitalize="off" autocorrect="off" /></label>
    <label class="field"><span>Pairing code</span><input bind:value={code} placeholder="ABCD2345" autocapitalize="characters" autocorrect="off" /></label>
    <label class="field"><span>This device's name</span><input bind:value={deviceName} /></label>
    <div class="row">
      <button class="primary" onclick={connect} disabled={busy}>Connect</button>
      {#if standalone && canScan}
        <button onclick={scanQr} disabled={busy}>Scan QR code</button>
      {/if}
    </div>
  </div>

  {#if !standalone}
    <div class="card stack">
      <button class="primary" onclick={createCode} disabled={busy}>Create pairing code</button>
      {#if pairing}
        <div class="qr">{@html pairing.qr_svg}</div>
        <div class="code">{pairing.code}</div>
        <div class="muted">Expires at {pairing.expires_at} · server {pairing.server_url}</div>
        <pre class="code">{pairing.payload}</pre>
      {/if}
    </div>

    <h3>Paired devices</h3>
    {#if devices.length === 0}<p class="muted">No devices paired yet.</p>{/if}
    {#each devices as d (d.id)}
      <div class="card row">
        <div class="grow">
          <strong>{d.name}</strong>
          {#if d.revoked_at}<span class="badge warn">revoked</span>{/if}
          <div class="muted">paired {d.created_at}{#if d.last_seen_at} · last seen {d.last_seen_at}{/if}</div>
        </div>
        {#if !d.revoked_at}<button class="danger" onclick={() => revoke(d)}>Revoke</button>{/if}
      </div>
    {/each}
    <div class="row" style="margin-top: 12px;">
      <button onclick={forget}>Forget server on this device</button>
    </div>
  {/if}
</div>

<style>
  .page.standalone { max-width: 520px; }
  .qr { display: flex; justify-content: center; background: #fff; padding: 12px; border-radius: 12px; }
  .qr :global(svg) { width: 240px; height: 240px; }
  .code { font-size: 32px; font-weight: 700; letter-spacing: 0.15em; text-align: center; font-family: ui-monospace, Menlo, monospace; }
</style>
