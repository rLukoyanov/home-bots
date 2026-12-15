const SERVER_KEY = 'agentd_server';
const TOKEN_KEY = 'agentd_token';

export function getServerBase() {
  return localStorage.getItem(SERVER_KEY) || '';
}

export function getToken() {
  return localStorage.getItem(TOKEN_KEY) || '';
}

export function setConnection(server, token) {
  if (server) localStorage.setItem(SERVER_KEY, server.replace(/\/+$/, ''));
  else localStorage.removeItem(SERVER_KEY);
  if (token) localStorage.setItem(TOKEN_KEY, token);
  else localStorage.removeItem(TOKEN_KEY);
}

export function clearConnection() {
  localStorage.removeItem(SERVER_KEY);
  localStorage.removeItem(TOKEN_KEY);
}

export function isLoopbackOrigin() {
  if (typeof location === 'undefined') return false;
  if (location.protocol !== 'http:' && location.protocol !== 'https:') return false;
  return ['localhost', '127.0.0.1', '[::1]'].includes(location.hostname);
}

export function needsPairing() {
  return !getToken() && !isLoopbackOrigin();
}

function authHeaders() {
  const token = getToken();
  return token ? { authorization: `Bearer ${token}` } : {};
}

export async function api(path, { method = 'GET', body } = {}) {
  const headers = authHeaders();
  if (body !== undefined) headers['content-type'] = 'application/json';
  let res;
  try {
    res = await fetch(getServerBase() + path, {
      method,
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
  } catch {
    throw new Error('Could not reach the server');
  }
  if (res.status === 204) return null;
  const text = await res.text();
  let data = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = text;
  }
  if (!res.ok) {
    const err = new Error((data && data.error) || `HTTP ${res.status}`);
    err.status = res.status;
    throw err;
  }
  return data;
}

export async function pairWithServer(server, code, deviceName = 'Phone') {
  const base = server.replace(/\/+$/, '');
  const res = await fetch(base + '/api/pair', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ code: code.trim(), device_name: deviceName }),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  setConnection(base, data.token);
  return data;
}

export const listAgents = () => api('/api/agents');
export const createAgent = (a) => api('/api/agents', { method: 'POST', body: a });
export const updateAgent = (id, a) => api(`/api/agents/${id}`, { method: 'PUT', body: a });
export const deleteAgent = (id) => api(`/api/agents/${id}`, { method: 'DELETE' });

export const listThreads = () => api('/api/threads');
export const createThread = (agentId, title) => api('/api/threads', { method: 'POST', body: { agent_id: agentId, title } });
export const getThread = (id) => api(`/api/threads/${id}`);
export const deleteThread = (id) => api(`/api/threads/${id}`, { method: 'DELETE' });
export const sendMessage = (id, content) => api(`/api/threads/${id}/messages`, { method: 'POST', body: { content } });
export const decideApproval = (id, allow, optionId = null) =>
  api(`/api/approvals/${id}/decision`, { method: 'POST', body: { allow, option_id: optionId } });

export const listNotes = (agentId = null, q = '') => {
  const params = new URLSearchParams();
  if (agentId != null) params.set('agent_id', agentId);
  if (q) params.set('q', q);
  const qs = params.toString();
  return api('/api/notes' + (qs ? `?${qs}` : ''));
};
export const createNote = (n) => api('/api/notes', { method: 'POST', body: n });
export const updateNote = (id, n) => api(`/api/notes/${id}`, { method: 'PUT', body: n });
export const deleteNote = (id) => api(`/api/notes/${id}`, { method: 'DELETE' });

export const listRoutines = () => api('/api/routines');
export const createRoutine = (r) => api('/api/routines', { method: 'POST', body: r });
export const updateRoutine = (id, r) => api(`/api/routines/${id}`, { method: 'PUT', body: r });
export const deleteRoutine = (id) => api(`/api/routines/${id}`, { method: 'DELETE' });
export const runRoutine = (id) => api(`/api/routines/${id}/run`, { method: 'POST' });
export const routineRuns = (id) => api(`/api/routines/${id}/runs`);

export const createPairingCode = () => api('/api/pairing-codes', { method: 'POST' });
export const listDevices = () => api('/api/devices');
export const revokeDevice = (id) => api(`/api/devices/${id}`, { method: 'DELETE' });

export async function streamThreadEvents(threadId, onEvent, signal) {
  const token = getToken();
  const headers = authHeaders();
  const query = token ? `?token=${encodeURIComponent(token)}` : '';
  const res = await fetch(`${getServerBase()}/api/threads/${threadId}/events${query}`, { headers, signal });
  if (!res.ok || !res.body) throw new Error(`stream failed: HTTP ${res.status}`);
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buf = '';
  while (true) {
    const { value, done } = await reader.read();
    if (done) break;
    buf += decoder.decode(value, { stream: true });
    let idx;
    while ((idx = buf.indexOf('\n\n')) !== -1) {
      const frame = buf.slice(0, idx);
      buf = buf.slice(idx + 2);
      let data = '';
      for (const line of frame.split('\n')) {
        if (line.startsWith('data:')) data += line.slice(5).trim();
      }
      if (data) {
        try {
          onEvent(JSON.parse(data));
        } catch (e) {
          console.warn('bad event', e);
        }
      }
    }
  }
}
