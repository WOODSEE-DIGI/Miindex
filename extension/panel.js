const BASE = 'http://127.0.0.1:18765';
const $ = (id) => document.getElementById(id);

const statusEl = $('status');
const qEl = $('q');
const chEl = $('channel');
const fromEl = $('from');
const toEl = $('to');
const resultsEl = $('results');
const countEl = $('count');
const footerEl = $('footer');

function setStatus(text, cls) {
  statusEl.textContent = text;
  statusEl.className = 'status' + (cls ? ' ' + cls : '');
}

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  })[c]);
}

function fmtTime(sec) {
  const s = Math.max(0, Math.floor(sec));
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
}

async function api(path, options) {
  const res = await fetch(BASE + path, options);
  if (!res.ok) {
    const body = await res.json().catch(() => ({}));
    throw new Error(body.error || `HTTP ${res.status}`);
  }
  return res.json();
}

async function init() {
  try {
    const [stats, channels] = await Promise.all([api('/stats'), api('/channels')]);
    setStatus(`${stats.videos} videos · ${stats.segments} lines`, 'ok');
    for (const ch of channels) {
      const opt = document.createElement('option');
      opt.value = ch.label;
      opt.textContent = ch.label;
      chEl.appendChild(opt);
    }
    if (footerEl) {
      footerEl.textContent = stats.last_sync
        ? `Last indexed ${stats.last_sync.slice(0, 16).replace('T', ' ')} · local only`
        : 'No videos indexed yet — run newsindex sync';
    }
    await runSearch();
  } catch (e) {
    setStatus('bridge offline', 'err');
    resultsEl.innerHTML = `<div class="error">Cannot reach NewsIndex at ${BASE}.<br>Run <code>newsindex serve</code> on this machine.</div>`;
  }
}

function highlight(snippet, query) {
  const words = query.trim().replace(/^"|"$/g, '').split(/\s+/).filter(Boolean);
  let html = esc(snippet);
  for (const w of words) {
    if (w.length < 3) continue;
    const re = new RegExp(`(${w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')})`, 'ig');
    html = html.replace(re, '<mark>$1</mark>');
  }
  return html;
}

async function runSearch() {
  const q = qEl.value.trim();
  if (!q) {
    resultsEl.innerHTML = '<div class="empty">Type a phrase, e.g. <code>"network tokens remain valid"</code> or <code>account updater</code></div>';
    countEl.textContent = '';
    return;
  }
  const params = new URLSearchParams({ q, limit: '60' });
  if (chEl.value) params.set('channel', chEl.value);
  if (fromEl && fromEl.value) params.set('from', fromEl.value.replace(/-/g, ''));
  if (toEl && toEl.value) params.set('to', toEl.value.replace(/-/g, ''));
  try {
    const { hits } = await api('/search?' + params.toString());
    countEl.textContent = `${hits.length} hits`;
    if (!hits.length) {
      resultsEl.innerHTML = '<div class="empty">No transcript matches in selected channels.</div>';
      return;
    }
    resultsEl.innerHTML = hits.map((h, i) => `
      <div class="hit" data-i="${i}">
        <div class="meta"><span class="ch">${esc(h.channel_label)}</span><span>${esc(h.upload_date || '')} · ${fmtTime(h.duration)}</span></div>
        <div class="title">${esc(h.title)}</div>
        <div class="snippet">${fmtTime(h.start_sec)} — ${highlight(h.snippet, q)}</div>
        <div class="actions">
          <button data-act="open" data-i="${i}">Watch at ${fmtTime(h.start_sec)}</button>
          <button class="grab" data-act="grab" data-i="${i}">Grab ±4s clip + transcript</button>
        </div>
      </div>`).join('');
    resultsEl._hits = hits;
  } catch (e) {
    resultsEl.innerHTML = `<div class="error">${esc(e.message)}</div>`;
  }
}

resultsEl.addEventListener('click', async (ev) => {
  const btn = ev.target.closest('button[data-act]');
  if (!btn) return;
  const hit = (resultsEl._hits || [])[Number(btn.dataset.i)];
  if (!hit) return;
  const start = Math.max(0, hit.start_sec - 4);
  const end = Math.min(hit.duration || hit.end_sec + 4, hit.end_sec + 4);

  if (btn.dataset.act === 'open') {
    const url = `${hit.url}&t=${Math.floor(hit.start_sec)}s`;
    if (chrome.tabs) await chrome.tabs.create({ url });
    else window.open(url, '_blank');
    return;
  }
  if (btn.dataset.act === 'grab') {
    btn.disabled = true;
    btn.textContent = 'Exporting…';
    try {
      const out = await api('/grab', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ video_id: hit.video_id, start, end }),
      });
      btn.textContent = 'Saved ✓';
      btn.title = out.path;
      alert(`Clip + transcript + citation JSON saved:\n${out.path}\n\n${out.mp4}`);
    } catch (e) {
      btn.disabled = false;
      btn.textContent = 'Grab failed';
      alert(`Export failed: ${e.message}`);
    }
  }
});

let timer;
qEl.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(runSearch, 180); });
chEl.addEventListener('change', runSearch);
if (fromEl) fromEl.addEventListener('change', runSearch);
if (toEl) toEl.addEventListener('change', runSearch);
$('clear')?.addEventListener('click', () => {
  qEl.value = ''; chEl.value = '';
  if (fromEl) fromEl.value = '';
  if (toEl) toEl.value = '';
  runSearch();
});
$('openpanel')?.addEventListener('click', () => {
  if (chrome.sidePanel) chrome.sidePanel.open({ windowId: chrome.windows.WINDOW_ID_CURRENT });
});

init();
