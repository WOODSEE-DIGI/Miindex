const BASE = location.pathname.startsWith('/app/') ? '' : 'http://127.0.0.1:18765';
const $ = (id) => document.getElementById(id);

const statusEl = $('status');
const qEl = $('q');
const chEl = $('channel');
const fromEl = $('from');
const toEl = $('to');
const resultsEl = $('results');
const countEl = $('count');
const footerEl = $('footer');
const limitEl = $('limit');
const densityEl = $('density');
const groupedEl = $('grouped');
const previewsEl = $('previews');

function thumbFor(videoId) {
  if (!videoId || /^(local-|bm-|instagram-)/.test(videoId)) return '';
  return `https://i.ytimg.com/vi/${encodeURIComponent(videoId)}/hqdefault.jpg`;
}

const homeEl = $('home');
const feedEl = $('feed');
const favBarEl = $('fav-bar');
let favourites = [];

function favIdentity(h) {
  const src = String(h.source_type || '');
  const url = String(h.url || '');
  if ((src.startsWith('youtube') || /youtube\.com\/watch|youtu\.be\//.test(url))
      && String(h.channel_id || '').startsWith('UC')) {
    return { kind: 'channel', key: String(h.channel_id), label: String(h.channel_label || ''), thumb_url: h.thumb_url || '' };
  }
  if (src.startsWith('capture:') || String(h.channel_id || '').startsWith('capture_instagram')) {
    return { kind: 'instagram', key: String(h.channel_label || ''), label: String(h.channel_label || ''), thumb_url: '' };
  }
  if (src === 'documents' || src === 'notes' || src === 'local' || src === 'whisper' || url.startsWith('file://')) {
    return null;
  }
  const m = url.match(/^https?:\/\/([^/]+)/i);
  if (m) {
    const domain = m[1].toLowerCase().replace(/^www\./, '');
    return { kind: 'domain', key: domain, label: domain, thumb_url: '' };
  }
  return null;
}

function isFav(kind, key) {
  return favourites.some(f => f.kind === kind && f.key === key);
}

function starMarkup(h) {
  const id = favIdentity(h);
  if (!id || !id.key) return '';
  const on = isFav(id.kind, id.key);
  return `<button class="star ${on ? 'on' : ''}" data-act="star" data-kind="${esc(id.kind)}" data-key="${esc(id.key)}"
    data-label="${esc(id.label)}" data-thumb="${esc(id.thumb_url)}" title="${on ? 'Remove favourite' : 'Add to favourites'}">${on ? '★' : '☆'}</button>`;
}

const INITIAL_LIMIT = 60;
const MORE_STEP = 60;
let currentLimit = INITIAL_LIMIT;
let allHits = [];
let activeQuery = '';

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

function fmtDate(d) {
  const s = String(d || '');
  return s.length === 8 ? `${s.slice(0, 4)}-${s.slice(4, 6)}-${s.slice(6, 8)}` : s;
}

async function api(path, options) {
  const res = await fetch(BASE + path, options);
  if (!res.ok) {
    const body = await res.json().catch(() => ({}));
    throw new Error(body.error || `HTTP ${res.status}`);
  }
  return res.json();
}

function feedCardMarkup(item) {
  const kind = item.kind || 'web';
  const imgUrl = item.thumb || (item.video_id ? thumbFor(item.video_id) : '');
  const thumb = imgUrl ? `<img src="${esc(imgUrl)}" alt="" loading="lazy" onerror="this.parentElement.innerHTML='<div class=domain-art>${esc((item.source || 'M').slice(0, 1).toUpperCase())}</div>'">`
    : `<div class="domain-art">${esc((item.source || 'M').slice(0, 1).toUpperCase())}</div>`;
  const badge = kind === 'youtube' ? 'YouTube' : kind === 'instagram' ? 'Instagram' : 'Web';
  const date = String(item.date || '').slice(0, 10);
  const favKey = kind === 'youtube' ? 'channel' : kind === 'instagram' ? 'instagram' : 'domain';
  const favVal = kind === 'youtube' ? '' : (item.source || '');
  return `<article class="feed-card">
    <div class="cover">${thumb}<span class="badge">${badge}</span></div>
    <div class="body">
      <div class="ftitle">${esc(item.title)}</div>
      <div class="fsnippet">${esc(item.snippet || '')}</div>
      <div class="fmeta">
        <span>${esc(item.source || '')}${date ? ' · ' + esc(date) : ''}</span>
        <a href="${esc(item.url)}" target="_blank" rel="noopener">Open ↗</a>
      </div>
    </div>
  </article>`;
}

function renderHome(data) {
  favourites = data.favourites || [];
  const items = data.items || [];
  if (!homeEl) return;
  if (!favourites.length) {
    feedEl.innerHTML = '<div class="fav-empty">No favourite sources yet. Click ☆ next to any channel, website or Instagram post in your search results to pin its latest items here.</div>';
  } else {
    feedEl.innerHTML = items.length
      ? items.map(feedCardMarkup).join('')
      : '<div class="fav-empty">Favourites are pinned — run a sync or bookmark crawl to pull their latest items.</div>';
  }
  favBarEl.innerHTML = favourites.length
    ? `<span class="hint">Pinned sources:</span>` + favourites.map(f =>
        `<span class="fav-chip" title="${esc(f.kind)}">${esc(f.label || f.key)}
           <button type="button" data-unstar-kind="${esc(f.kind)}" data-unstar-key="${esc(f.key)}" title="Unpin">×</button>
         </span>`).join('')
    : '';
}

async function loadHome() {
  if (!feedEl) return;
  try {
    renderHome(await api('/feed'));
  } catch (_) {}
}

async function toggleFavourite(kind, key, label, thumbUrl) {
  const exists = isFav(kind, key);
  try {
    await api('/favourites', {
      method: exists ? 'DELETE' : 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ kind, key, label, thumb_url: thumbUrl || '' }),
    });
    await Promise.all([loadHome(), runSearch()]);
  } catch (e) { setStatus(e.message, 'err'); }
}

async function init() {
  bindEvents();
  applyViewOptions();
  try {
    const [stats, filters] = await Promise.all([api('/stats'), api('/filters')]);
    setStatus(`${stats.videos} items · ${stats.segments} lines`, 'ok');
    const groups = [
      ['Platforms', filters.platforms || []],
      ['Collections', filters.collections || []],
      ['Publishers', filters.publishers || []],
    ];
    for (const [name, opts] of groups) {
      if (!opts.length) continue;
      const og = document.createElement('optgroup');
      og.label = name;
      for (const o of opts) {
        const el = document.createElement('option');
        el.value = o.id;
        el.textContent = `${o.label} (${o.count})`;
        og.appendChild(el);
      }
      chEl.appendChild(og);
    }
    if (footerEl) {
      footerEl.textContent = stats.last_sync
        ? `Last indexed ${stats.last_sync.slice(0, 16).replace('T', ' ')} · local only`
        : 'No videos indexed yet — run miindex sync';
    }
    await Promise.all([loadHome(), runSearch()]);
  } catch (e) {
    setStatus('bridge offline', 'err');
    resultsEl.innerHTML = `<div class="error">Cannot reach Miindex at ${BASE}.<br>Run <code>miindex serve</code> on this machine.</div>`;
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

function hitMarkup(h, i, query) {
  const url = String(h.url || '');
  const src = String(h.source_type || '');
  const isLocal = url.startsWith('file://') || src === 'local' || src === 'whisper';
  const isLink = src === 'bookmark' || src === 'documents' || src === 'notes' || src === 'web_clip' || src.startsWith('capture:')
    || (!isLocal && !src.startsWith('youtube') && !src.startsWith('manual') && !src.startsWith('auto'));
  return `
    <div class="hit" data-i="${i}">
      <div class="line">
        ${isLocal || isLink
          ? `<span class="ts" title="${isLocal ? 'Local archival file' : 'Saved link'}">${isLink ? '🔗' : fmtTime(h.start_sec)}</span>`
          : `<button class="ts" data-act="open" data-i="${i}" title="Watch at ${fmtTime(h.start_sec)}">${fmtTime(h.start_sec)}</button>`}
        <span class="snippet">${highlight(h.snippet, query)}</span>
        ${starMarkup(h)}
      </div>
      <div class="actions">
        ${!isLocal && !(src === 'documents' || src === 'notes') ? `<button class="act" data-act="open" data-i="${i}">${isLink ? 'Open link ↗' : 'Watch at ' + fmtTime(h.start_sec)}</button>` : ''}
        ${!isLocal && !isLink ? `<button class="act grab" data-act="grab" data-i="${i}">Grab ±4s clip + transcript</button>` : ''}
        ${isLink ? `<button class="act" data-act="copy" data-i="${i}">${src === 'documents' || src === 'notes' ? 'Copy path' : 'Copy URL'}</button>` : ''}
        ${isLink ? `<button class="act dead" data-act="dead" data-i="${i}" title="Hide this from future searches">Hide</button>` : ''}
      </div>
    </div>`;
}

function renderHits(hits) {
  resultsEl._hits = hits;
  allHits = hits;
  const grouped = !groupedEl || groupedEl.checked;
  const limitReached = hits.length >= currentLimit;
  countEl.textContent = `${hits.length} hit${hits.length === 1 ? '' : 's'}${limitReached ? '+' : ''}`;

  if (!hits.length) {
    resultsEl.innerHTML = '<div class="empty">No transcript matches in selected channels.</div>';
    return;
  }

  if (grouped) {
    const groups = new Map();
    hits.forEach((h, i) => {
      const key = h.video_id;
      if (!groups.has(key)) groups.set(key, { meta: h, items: [] });
      groups.get(key).items.push([h, i]);
    });
    const showPreviews = !previewsEl || previewsEl.checked;
    resultsEl.className = 'grouped' + (densityEl && densityEl.value === 'compact' ? ' compact' : '') + (showPreviews ? ' with-previews' : '');
    resultsEl.innerHTML = [...groups.values()].map((g, gi) => {
      const thumb = showPreviews ? (g.meta.thumb_url || thumbFor(g.meta.video_id)) : '';
      return `
      <details class="group" ${gi < 8 ? 'open' : ''}>
        <summary>
          ${thumb ? `<img class="thumb" src="${thumb}" alt="" loading="lazy" onerror="this.remove()">` : ''}
          <span class="title">${esc(g.meta.title)}</span>
          ${starMarkup(g.meta)}
          <span class="meta"><span class="ch">${esc(g.meta.channel_label)}</span>${g.meta.upload_date ? ` · <span class="date">${esc(fmtDate(g.meta.upload_date))}</span>` : ''} · <span class="n">${g.items.length} hit${g.items.length === 1 ? '' : 's'}</span></span>
        </summary>
        <div class="hits">${g.items.map(([h, i]) => hitMarkup(h, i, activeQuery)).join('')}</div>
      </details>`;
    }).join('');
  } else {
    resultsEl.className = 'flat' + (densityEl && densityEl.value === 'compact' ? ' compact' : '');
    resultsEl.innerHTML = hits.map((h, i) =>
      `<div class="group"><div class="hits">${hitMarkup(h, i, activeQuery)}</div></div>`
    ).join('');
  }

  if (limitReached) {
    const more = document.createElement('div');
    more.className = 'more';
    more.innerHTML = `<button type="button" id="loadmore">Load ${MORE_STEP} more</button>`;
    more.querySelector('button').addEventListener('click', () => {
      currentLimit += MORE_STEP;
      runSearch();
    });
    resultsEl.appendChild(more);
  }
}

function applyViewOptions() {
  if (densityEl) {
    resultsEl.classList.toggle('compact', densityEl.value === 'compact');
  }
}

async function runSearch() {
  const q = qEl.value.trim();
  activeQuery = q;
  document.body.classList.toggle('searching', Boolean(q));
  if (!q) {
    allHits = [];
    resultsEl._hits = [];
    resultsEl.innerHTML = '';
    countEl.textContent = '';
    return;
  }
  const params = new URLSearchParams({ q, limit: String(currentLimit) });
  if (chEl.value) params.set('channel', chEl.value);
  if (fromEl && fromEl.value) params.set('from', fromEl.value.replace(/-/g, ''));
  if (toEl && toEl.value) params.set('to', toEl.value.replace(/-/g, ''));
  try {
    const { hits } = await api('/search?' + params.toString());
    renderHits(hits);
  } catch (e) {
    resultsEl.innerHTML = `<div class="error">${esc(e.message)}</div>`;
  }
}

function bindEvents() {
  document.body.addEventListener('click', async (ev) => {
    const unstar = ev.target.closest('button[data-unstar-kind]');
    if (unstar) {
      await toggleFavourite(unstar.dataset.unstarKind, unstar.dataset.unstarKey, '', '');
    }
  });
  resultsEl.addEventListener('click', async (ev) => {
    const btn = ev.target.closest('button[data-act]');
    if (!btn) return;
    if (btn.dataset.act === 'star') {
      await toggleFavourite(btn.dataset.kind, btn.dataset.key, btn.dataset.label, btn.dataset.thumb);
      return;
    }
    const hit = (resultsEl._hits || [])[Number(btn.dataset.i)];
    if (!hit) return;
    const start = Math.max(0, hit.start_sec - 4);
    const end = Math.min(hit.duration || hit.end_sec + 4, hit.end_sec + 4);

    if (btn.dataset.act === 'open') {
      const src = String(hit.source_type || '');
      const isLink = src === 'bookmark' || src.startsWith('capture:');
      const url = isLink ? hit.url : `${hit.url}&t=${Math.floor(hit.start_sec)}s`;
      if (chrome.tabs) await chrome.tabs.create({ url });
      else window.open(url, '_blank');
      return;
    }
    if (btn.dataset.act === 'copy') {
      try {
        await navigator.clipboard.writeText(hit.url);
        btn.textContent = 'Copied ✓';
        setTimeout(() => { btn.textContent = 'Copy URL'; }, 1500);
      } catch (_) { alert(hit.url); }
      return;
    }
    if (btn.dataset.act === 'dead') {
      try {
        await api('/dead', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ video_id: hit.video_id }),
        });
        btn.textContent = 'Hidden ✓';
        setTimeout(() => runSearch(), 400);
      } catch (e) { setStatus(e.message, 'err'); }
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
  qEl.addEventListener('input', () => {
    clearTimeout(timer);
    currentLimit = INITIAL_LIMIT;
    timer = setTimeout(runSearch, 180);
  });
  chEl.addEventListener('change', () => { currentLimit = INITIAL_LIMIT; runSearch(); });
  if (fromEl) fromEl.addEventListener('change', () => { currentLimit = INITIAL_LIMIT; runSearch(); });
  if (toEl) toEl.addEventListener('change', () => { currentLimit = INITIAL_LIMIT; runSearch(); });
  if (limitEl) limitEl.addEventListener('change', () => {
    currentLimit = Number(limitEl.value) || INITIAL_LIMIT;
    runSearch();
  });
  if (densityEl) densityEl.addEventListener('change', () => {
    resultsEl.classList.toggle('compact', densityEl.value === 'compact');
  });
  if (groupedEl) groupedEl.addEventListener('change', runSearch);
  if (previewsEl) previewsEl.addEventListener('change', runSearch);
  $('clear')?.addEventListener('click', () => {
    qEl.value = ''; chEl.value = '';
    if (fromEl) fromEl.value = '';
    if (toEl) toEl.value = '';
    currentLimit = INITIAL_LIMIT;
    runSearch();
  });
  $('fulltab')?.addEventListener('click', () => {
    const url = chrome.runtime?.getURL ? chrome.runtime.getURL('results.html') : 'results.html';
    if (chrome.tabs) chrome.tabs.create({ url });
    else window.open(url, '_blank');
  });
  $('settings')?.addEventListener('click', () => {
    const url = location.pathname.startsWith('/app/')
      ? '/app/settings.html'
      : (chrome.runtime?.getURL ? chrome.runtime.getURL('settings.html') : 'settings.html');
    if (chrome.tabs && !location.pathname.startsWith('/app/')) chrome.tabs.create({ url });
    else window.location.href = url;
  });
}

init();
