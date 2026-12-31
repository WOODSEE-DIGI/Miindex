const BASE = location.pathname.startsWith('/app/') ? '' : 'http://127.0.0.1:18765';
const $ = (id) => document.getElementById(id);

let cfg = null;

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  })[c]);
}

function setStatus(text, cls) {
  const el = $('status');
  el.textContent = text;
  el.className = 'status' + (cls ? ' ' + cls : '');
}

async function api(path, options) {
  const res = await fetch(BASE + path, options);
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(body.error || `HTTP ${res.status}`);
  return body;
}

function renderChannels() {
  $('channels-list').innerHTML = (cfg.channels || []).map((c, i) => `
    <div class="row">
      <span class="tag">${esc(c.label || c.id)}</span>
      <code>${esc(c.id)}</code>
      <button type="button" data-del-channel="${i}">Remove</button>
    </div>`).join('') || '<div class="hint">No channels configured.</div>';
}

function renderPlaylists() {
  $('playlists-list').innerHTML = (cfg.playlists || []).map((p, i) => `
    <div class="row">
      <span class="tag">${esc(p.label || p.url)}</span>
      <code>${esc(p.url)}</code>
      ${p.url.includes('instagram.com/')
        ? `<span class="hint">passive capture — <button type="button" data-open-url="${esc(p.url)}" title="${esc(p.url)}" class="linkbtn">open &amp; scroll ↗</button> <button type="button" data-copy-url="${esc(p.url)}" title="Copy link" class="linkbtn">copy</button></span>`
        : `<span class="hint">${p.discover_creators === false ? 'creators off' : 'creators on'}</span>`}
      <button type="button" data-del-playlist="${i}">Remove</button>
    </div>`).join('') || '<div class="hint">No playlists configured.</div>';
}

function fillForm() {
  const lf = cfg.local_files || {};
  $('lf-dirs').value = (lf.dirs || []).join('\n');
  $('lf-model').value = lf.model || '';
  $('lf-cli').value = lf.whisper_cli || 'whisper-cli';
  $('lf-lang').value = lf.language || 'en';
  $('doc-dirs').value = (cfg.doc_dirs || []).join('\n');
  $('cfg-port').value = cfg.port ?? 18765;
  $('cfg-max').value = cfg.max_per_channel ?? 400;
  $('cfg-cookies').value = cfg.cookies_from_browser || '';
  $('cfg-sleep').value = cfg.ytdlp_sleep ?? '';
  $('cfg-clipdir').value = cfg.clip_dir || '';
  $('cfg-dbpath').value = cfg.db_path || '';
  $('cfg-ytdlp').value = cfg.ytdlp || 'yt-dlp';
  $('cfg-ffmpeg').value = cfg.ffmpeg || 'ffmpeg';
  renderChannels();
  renderPlaylists();
}

async function load() {
  try {
    const data = await api('/config');
    cfg = data.config;
    $('config-path').textContent = `Config file: ${data.config_path}`;
    fillForm();
    loadThemeUI();
    loadBookmarkTrees();
    renderMcpSnippet(data.config_path, data.binary_path);
    setStatus('connected', 'ok');
    await loadPlatforms();
    await loadSources();
    await loadDead();
    await loadCaptureDiag();
    await loadCrawlStatus();
    await loadSyncStatus();
    await loadSettingsFavourites();
  } catch (e) {
    setStatus('error', 'err');
    $('settings-main').innerHTML = `<div class="error">Settings error: ${esc(e.message)}<br>${BASE ? `Cannot reach Miindex at ${BASE}. ` : ''}Run <code>miindex --config config.json serve</code> on this machine.</div>`;
  }
}

let platformEntries = [];

async function loadPlatforms() {
  try {
    const { platforms } = await api('/platforms');
    platformEntries = platforms;
    const cap = (typeof chrome !== 'undefined' && chrome.storage?.local)
      ? await new Promise(r => chrome.storage.local.get(['miindex_capture_enabled'], r))
      : {};
    $('platforms-list').innerHTML = platforms.map(p => {
      const isInstagram = p.id === 'instagram';
      const enabled = isInstagram ? !!cap.miindex_capture_enabled : p.enabled;
      return `
      <div class="row">
        <label><input type="checkbox" data-platform="${esc(p.id)}" ${enabled ? 'checked' : ''}>
        <span class="tag">${esc(p.label)}</span></label>
        <span class="badge ${enabled && p.ready ? 'ok' : 'warn'}">${enabled && p.ready ? 'ready' : enabled ? 'not ready' : 'off'}</span>
        <span class="hint">${esc(p.detail)}</span>
      </div>`;
    }).join('') || '<div class="hint">No platforms configured.</div>';
  } catch (_) {}
}

$('platforms-list').addEventListener('change', (e) => {
  const box = e.target.closest('input[data-platform]');
  if (!box) return;
  if (box.dataset.platform === 'instagram') {
    if (typeof chrome !== 'undefined' && chrome.storage?.local) {
      chrome.storage.local.set({ miindex_capture_enabled: box.checked }, () => {
        setStatus(`Instagram passive capture ${box.checked ? 'enabled' : 'disabled'}`, 'ok');
        loadPlatforms();
      });
    }
    return;
  }
  const p = platformEntries.find(x => x.id === box.dataset.platform);
  if (!p) return;
  if (!cfg.platforms) cfg.platforms = [];
  const entry = cfg.platforms.find(x => x.id === p.id);
  if (entry) entry.enabled = box.checked;
  else cfg.platforms.push({ id: p.id, label: p.label, enabled: box.checked, auth: p.auth });
  setStatus(`${p.label} ${box.checked ? 'enabled' : 'disabled'} — press Save`, 'ok');
});

function renderMcpSnippet(configPath, binaryPath) {
  // Derive binary path from config path if the backend didn't supply it.
  const fallbackBin = (configPath || '').replace(/config\.[^/\\]+$/, 'miindex');
  const snippet = {
    "mcpServers": {
      "miindex": {
        "command": binaryPath || fallbackBin || "miindex",
        "args": ["--config", configPath || "config.json", "mcp"]
      }
    }
  };
  $('mcp-snippet').textContent = JSON.stringify(snippet, null, 2);
  $('mcp-tools').textContent = 'miindex_status, miindex_platforms, miindex_get_config, miindex_set_config, miindex_resolve_source, miindex_add_source, miindex_sync, miindex_search, miindex_list_publishers, miindex_set_publisher_enabled';
}

$('copy-mcp').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText($('mcp-snippet').textContent);
    $('mcp-msg').textContent = 'Copied ✓';
  } catch (_) { $('mcp-msg').textContent = 'Select and copy the JSON above'; }
});

$('copy-whisper-prompt').addEventListener('click', async () => {
  try {
    await navigator.clipboard.writeText($('whisper-prompt').textContent);
    $('whisper-msg').textContent = 'Copied ✓';
  } catch (_) { $('whisper-msg').textContent = 'Select and copy the prompt above'; }
});

async function loadCaptureDiag() {
  try {
    const d = await api('/capture/diag');
    $('capture-diag').textContent = d.last_ping
      ? `Instagram capture active · last seen ${d.last_ping.at.slice(0, 16).replace('T', ' ')}`
      : 'Instagram capture waiting — open an Instagram page and scroll.';
  } catch (_) {}
}
setInterval(() => { if (cfg) loadCaptureDiag(); }, 10000);

async function loadDead() {
  try {
    const items = await api('/dead');
    $('dead-count').textContent = String(items.length);
    $('dead-list').innerHTML = items.map(([id, title, url]) => `
      <div class="row">
        <span class="tag">${esc(title)}</span>
        <a href="${esc(url)}" target="_blank" rel="noopener" class="hint">${esc(url)}</a>
        <button type="button" data-restore="${esc(id)}">Restore</button>
      </div>`).join('') || '<div class="hint">No hidden dead links.</div>';
  } catch (_) {}
}

$('dead-list').addEventListener('click', async (e) => {
  const btn = e.target.closest('button[data-restore]');
  if (!btn) return;
  try {
    await api('/dead', {
      method: 'DELETE',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ video_id: btn.dataset.restore }),
    });
    loadDead();
    setStatus('link restored', 'ok');
  } catch (err) { setStatus(err.message, 'err'); }
});

let filterEntries = [];

async function loadSources() {
  try {
    const [channels, sources] = await Promise.all([api('/channels'), api('/sources')]);
    const configIds = new Set((cfg.channels || []).map(c => c.id));
    const enabled = new Map(sources.map(s => [s.channel_id, s]));
    // Build the exact list the search dropdown shows, in the same order.
    filterEntries = channels.map(ch => {
      const src = enabled.get(ch.id);
      const tracked = configIds.has(ch.id) || ch.id === 'local';
      return {
        id: ch.id,
        label: ch.label,
        kind: tracked ? 'tracked' : 'from collection',
        collections: src?.collections || [],
        url: ch.id === 'local' ? '' : (tracked ? '' : `https://www.youtube.com/channel/${ch.id}/videos`),
        enabled: tracked ? true : (src?.enabled ?? true),
      };
    });
    $('filter-count').textContent = String(filterEntries.length);
    renderFilterList();
  } catch (_) {}
}

function renderFilterList() {
  const needle = ($('filter-search').value || '').trim().toLowerCase();
  const rows = filterEntries.filter(e =>
    e.label.toLowerCase().includes(needle) ||
    e.id.toLowerCase().includes(needle) ||
    e.collections.some(c => c.toLowerCase().includes(needle)));
  $('sources-list').innerHTML = rows.map(e => `
    <tr>
      <td><input type="checkbox" data-source="${esc(e.id)}" ${e.enabled ? 'checked' : ''} ${e.kind === 'tracked' ? 'disabled' : ''}></td>
      <td><span class="tag">${esc(e.label)}</span><br><code>${esc(e.id)}</code></td>
      <td><span class="badge">${e.kind}</span></td>
      <td>${e.collections.length ? e.collections.map(c => `<span class="pill">${esc(c)}</span>`).join('') : '<span class="hint">—</span>'}</td>
      <td>${e.kind === 'tracked'
        ? `<button type="button" data-untrack="${esc(e.id)}">Untrack</button>`
        : `<button type="button" data-track="${esc(e.id)}">Track</button>`}</td>
    </tr>`).join('') || '<tr><td colspan="5" class="hint">No matching channels.</td></tr>';
}

$('sources-list').addEventListener('click', async (e) => {
  const track = e.target.closest('button[data-track]');
  const untrack = e.target.closest('button[data-untrack]');
  if (!track && !untrack) return;
  const id = track ? track.dataset.track : untrack.dataset.untrack;
  const entry = filterEntries.find(x => x.id === id);
  if (!entry) return;
  if (track) {
    if (cfg.channels.some(c => c.id === id)) return;
    cfg.channels.push({ id, label: entry.label, tag: '' });
    setStatus(`tracking full channel: ${entry.label}`, 'ok');
  } else {
    cfg.channels = cfg.channels.filter(c => c.id !== id);
    setStatus(`collection-only: ${entry.label}`, 'ok');
  }
  entry.kind = track ? 'tracked' : 'from collection';
  renderChannels();
  renderFilterList();
  $('save').click();
});

$('filter-search').addEventListener('input', renderFilterList);

async function loadSyncStatus() {
  try {
    const s = await api('/sync/status');
    $('sync-status').textContent = s.running
      ? 'Sync running…'
      : s.last_error ? `Error: ${s.last_error}`
      : s.last_result ? `Last sync: ${s.last_result}` : '';
    $('run-sync').disabled = !!s.running;
  } catch (_) {}
}

async function resolveInto(inputId, labelId, kind) {
  const val = $(inputId).value.trim();
  if (!val) return;
  try {
    const info = await api('/resolve?' + new URLSearchParams({ url: val }));
    if (info.kind !== kind) {
      throw new Error(`${inputId === 'ch-input' ? 'Channel' : 'Playlist'} expected, got ${info.kind}`);
    }
    $(inputId).value = info.url;
    if (!$(labelId).value) $(labelId).value = info.label || '';
    setStatus(`resolved: ${info.label || info.id}`, 'ok');
  } catch (e) {
    setStatus(e.message, 'err');
  }
}

// Unified source adder: auto-detects channel vs playlist/collection.
async function addUnifiedSource(resolveOnly) {
  const raw = ($('src-input').value || '').trim();
  const label = ($('src-label').value || '').trim();
  if (!raw) { $('src-msg').textContent = 'Paste a channel, playlist or Instagram collection URL first.'; return; }
  try {
    const info = await api('/resolve?' + new URLSearchParams({ url: raw }));
    $('src-msg').textContent = `Detected ${info.kind}: ${info.label || info.id}`;
    if (resolveOnly) {
      $('src-input').value = info.url || raw;
      if (!label && info.label) $('src-label').value = info.label;
      return;
    }
    if (info.kind === 'channel') {
      if (!cfg.channels.some(c => c.id === info.id)) {
        cfg.channels.push({ id: info.id, label: label || info.label || info.id, tag: '' });
      }
      $('src-msg').textContent = `Added tracked channel: ${label || info.label || info.id}`;
      renderChannels();
    } else if (['playlist', 'collection'].includes(info.kind)) {
      if (!cfg.playlists.some(p => p.url.includes(info.id))) {
        cfg.playlists.push({ url: info.url, label: label || info.label || info.id, discover_creators: true });
      }
      $('src-msg').textContent = `Added collection: ${label || info.label || info.id}`;
      renderPlaylists();
    } else {
      $('src-msg').textContent = `Unsupported source type: ${info.kind}`;
      return;
    }
    $('src-input').value = ''; $('src-label').value = '';
    $('save').click();
    await loadSources();
  } catch (err) { setStatus(err.message, 'err'); }
}
$('src-resolve').addEventListener('click', () => addUnifiedSource(true));
$('src-add').addEventListener('click', () => addUnifiedSource(false));

$('ch-resolve').addEventListener('click', () => resolveInto('ch-input', 'ch-label', 'channel'));
$('pl-resolve').addEventListener('click', () => resolveInto('pl-input', 'pl-label', 'playlist'));

$('ch-add').addEventListener('click', async () => {
  const raw = $('ch-input').value.trim();
  const label = $('ch-label').value.trim();
  if (!raw) return;
  try {
    const info = await api('/resolve?' + new URLSearchParams({ url: raw }));
    if (info.kind !== 'channel') throw new Error('That looks like a playlist, not a channel');
    if (!cfg.channels.some(c => c.id === info.id)) {
      cfg.channels.push({ id: info.id, label: label || info.label || info.id, tag: '' });
    }
    $('ch-input').value = ''; $('ch-label').value = '';
    renderChannels();
    setStatus('added channel (save to apply)', 'ok');
  } catch (e) { setStatus(e.message, 'err'); }
});

$('pl-add').addEventListener('click', async () => {
  const raw = $('pl-input').value.trim();
  const label = $('pl-label').value.trim();
  if (!raw) return;
  try {
    const info = await api('/resolve?' + new URLSearchParams({ url: raw }));
    if (!['playlist', 'collection'].includes(info.kind)) throw new Error('That is neither a playlist nor a collection');
    if (!cfg.playlists.some(p => p.url.includes(info.id))) {
      cfg.playlists.push({ url: info.url, label: label || info.label || info.id, discover_creators: true });
    }
    $('pl-input').value = ''; $('pl-label').value = '';
    renderPlaylists();
    setStatus('added playlist (save to apply)', 'ok');
  } catch (e) { setStatus(e.message, 'err'); }
});

$('channels-list').addEventListener('click', (e) => {
  const btn = e.target.closest('button[data-del-channel]');
  if (!btn) return;
  cfg.channels.splice(Number(btn.dataset.delChannel), 1);
  renderChannels();
});
$('playlists-list').addEventListener('click', (e) => {
  const openBtn = e.target.closest('button[data-open-url]');
  if (openBtn) {
    setStatus(`opening ${openBtn.dataset.openUrl.slice(0, 70)}`, 'ok');
    if (chrome.tabs) chrome.tabs.create({ url: openBtn.dataset.openUrl, active: true });
    else window.open(openBtn.dataset.openUrl, '_blank');
    return;
  }
  const copyBtn = e.target.closest('button[data-copy-url]');
  if (copyBtn) {
    navigator.clipboard.writeText(copyBtn.dataset.copyUrl)
      .then(() => setStatus('link copied', 'ok'))
      .catch(() => alert(copyBtn.dataset.copyUrl));
    return;
  }
  const btn = e.target.closest('button[data-del-playlist]');
  if (!btn) return;
  cfg.playlists.splice(Number(btn.dataset.delPlaylist), 1);
  renderPlaylists();
});
$('sources-list').addEventListener('change', async (e) => {
  const box = e.target.closest('input[data-source]');
  if (!box) return;
  try {
    await api('/sources', {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ channel_id: box.dataset.source, enabled: box.checked }),
    });
    setStatus('source updated', 'ok');
  } catch (err) { setStatus(err.message, 'err'); }
});

$('sync-docs').addEventListener('click', async () => {
  try {
    $('save').click();
    await api('/sync/docs', { method: 'POST' });
    $('doc-sync-msg').textContent = 'Indexing documents…';
    setStatus('document indexing started', 'ok');
  } catch (e) { setStatus(e.message, 'err'); }
});

$('sync-local').addEventListener('click', async () => {
  try {
    $('save').click();
    await api('/sync/local', { method: 'POST' });
    $('local-sync-msg').textContent = 'Transcribing local files…';
    setStatus('local transcription started', 'ok');
  } catch (e) { setStatus(e.message, 'err'); }
});

$('run-sync').addEventListener('click', async () => {
  try {
    $('save').click();
    await api('/sync', { method: 'POST' });
    setStatus('sync started', 'ok');
    loadSyncStatus();
  } catch (e) { setStatus(e.message, 'err'); }
});
setInterval(() => { if (cfg) loadSyncStatus(); }, 5000);

$('save').addEventListener('click', async () => {
  const sleepRaw = $('cfg-sleep').value.trim();
  const payload = {
    ...cfg,
    port: Number($('cfg-port').value) || 18765,
    max_per_channel: Number($('cfg-max').value) || 400,
    cookies_from_browser: $('cfg-cookies').value.trim() || null,
    ytdlp_sleep: sleepRaw ? Number(sleepRaw) : null,
    clip_dir: $('cfg-clipdir').value.trim(),
    db_path: $('cfg-dbpath').value.trim(),
    ytdlp: $('cfg-ytdlp').value.trim() || 'yt-dlp',
    ffmpeg: $('cfg-ffmpeg').value.trim() || 'ffmpeg',
    local_files: {
      ...(cfg.local_files || {}),
      dirs: $('lf-dirs').value.split('\n').map(s => s.trim()).filter(Boolean),
      model: $('lf-model').value.trim() || null,
      whisper_cli: $('lf-cli').value.trim() || 'whisper-cli',
      language: $('lf-lang').value.trim() || 'en',
    },
    bookmark_folders: Array.from(document.querySelectorAll('#bookmark-tree input[data-folder]:checked'))
      .map(x => x.dataset.folder),
    doc_dirs: $('doc-dirs').value.split('\n').map(s => s.trim()).filter(Boolean),
  };
  try {
    const res = await api('/config', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    cfg = res.config;
    $('save-msg').textContent = 'Saved ✓';
    setStatus('saved', 'ok');
  } catch (e) {
    $('save-msg').textContent = '';
    setStatus(e.message, 'err');
  }
});

let importedTree = null;
let liveTree = [];

function bookmarkRows(nodes, depth, selected) {
  const rows = [];
  function walk(node, d) {
    const title = node.title || (String(node.id) === '1' ? 'Bookmarks bar' : String(node.id) === '2' ? 'Other bookmarks' : 'Root');
    const isFolder = !node.url;
    const count = (node.children || []).filter(c => c.url).length;
    rows.push(`
      <div class="row tree-row" style="padding-left:${d * 16}px">
        ${isFolder
          ? `<label><input type="checkbox" data-folder="${esc(node.id)}" ${selected.has(node.id) ? 'checked' : ''}>
             <span>${esc(title)}</span></label><span class="hint">${count} bookmark${count === 1 ? '' : 's'}</span>`
          : `<span class="hint">🔗 ${esc(title)}</span>`}
      </div>`);
    (node.children || []).forEach(c => walk(c, d + 1));
  }
  (nodes || []).forEach(n => walk(n, depth));
  return rows;
}

function renderBookmarkTree() {
  const host = $('bookmark-tree');
  const selected = new Set(cfg.bookmark_folders || []);
  const parts = [];
  if (liveTree.length) parts.push(bookmarkRows(liveTree, 0, selected).join(''));
  if (importedTree) {
    parts.push('<div class="row tree-row hint">— Imported HTML —</div>');
    parts.push(bookmarkRows([importedTree], 0, selected).join(''));
  }
  host.innerHTML = parts.join('') || '<p class="hint">No bookmarks found.</p>';
}

function loadBookmarkTrees() {
  const withStorage = (cb) => (typeof chrome !== 'undefined' && chrome.storage?.local)
    ? chrome.storage.local.get(['miindex_imported_bookmarks'], cb)
    : cb({});
  withStorage((r) => {
    importedTree = r.miindex_imported_bookmarks || null;
    if (typeof chrome !== 'undefined' && chrome.bookmarks?.getTree) {
      chrome.bookmarks.getTree((roots) => {
        liveTree = roots || [];
        renderBookmarkTree();
      });
    } else {
      liveTree = [];
      renderBookmarkTree();
    }
  });
}

function findImportedNode(node, id) {
  if (node.id === id) return node;
  for (const c of node.children || []) {
    const hit = findImportedNode(c, id);
    if (hit) return hit;
  }
  return null;
}

function collectUrls(node, out) {
  if (node.url && /^https?:\/\//.test(node.url)) out.push(node.url);
  for (const c of node.children || []) collectUrls(c, out);
}

$('export-bookmarks').addEventListener('click', async () => {
  const ids = Array.from(document.querySelectorAll('#bookmark-tree input[data-folder]:checked'))
    .map(x => x.dataset.folder);
  if (!ids.length) {
    $('bookmark-msg').textContent = 'Tick at least one folder to export its URLs.';
    return;
  }
  const urls = [];
  for (const id of ids) {
    let node = null;
    if (id.startsWith('imp-')) {
      node = importedTree ? findImportedNode(importedTree, id) : null;
    } else if (typeof chrome !== 'undefined' && chrome.bookmarks?.getSubTree) {
      node = await new Promise(resolve => chrome.bookmarks.getSubTree(id, r =>
        chrome.runtime.lastError ? resolve(null) : resolve(r[0] || null)));
    }
    if (node) collectUrls(node, urls);
  }
  const unique = [...new Set(urls)];
  if (!unique.length) {
    $('bookmark-msg').textContent = 'No URLs found in the selected folders.';
    return;
  }
  const blob = new Blob([unique.join('\n') + '\n'], { type: 'text/plain;charset=utf-8' });
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = 'miindex-bookmarks.txt';
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  $('bookmark-msg').textContent = `Exported ${unique.length} URLs — share this file so a friend can import the same sources.`;
});

$('import-bookmarks').addEventListener('click', () => $('bookmark-file').click());
$('bookmark-file').addEventListener('change', async (e) => {
  const file = e.target.files && e.target.files[0];
  if (!file) return;
  try {
    const html = await file.text();
    importedTree = parseBookmarkHtml(html);
    if (typeof chrome !== 'undefined' && chrome.storage?.local) {
      await new Promise(resolve => chrome.storage.local.set({ miindex_imported_bookmarks: importedTree }, resolve));
    }
    renderBookmarkTree();
    $('bookmark-msg').textContent = `Imported ${file.name} — tick folders then index`;
  } catch (err) {
    $('bookmark-msg').textContent = '';
    setStatus(err.message, 'err');
  }
  e.target.value = '';
});

$('clear-imported').addEventListener('click', async () => {
  importedTree = null;
  if (typeof chrome !== 'undefined' && chrome.storage?.local) {
    await new Promise(resolve => chrome.storage.local.remove('miindex_imported_bookmarks', resolve));
  }
  renderBookmarkTree();
  $('bookmark-msg').textContent = 'Imported bookmarks cleared';
});

$('crawl-bookmarks').addEventListener('click', async () => {
  try {
    await api('/bookmarks/crawl', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({}) });
    $('crawl-status').textContent = 'Fetching page text…';
    setStatus('bookmark page crawl started', 'ok');
    loadCrawlStatus();
  } catch (e) { setStatus(e.message, 'err'); }
});

async function loadCrawlStatus() {
  try {
    const d = await api('/bookmarks/crawl/status');
    const b = d.stats?.buckets || {};
    const stats = Object.entries(b).map(([k, v]) => `${k}: ${v}`).join(' · ');
    $('crawl-status').textContent = d.running
      ? 'Fetching page text…'
      : (d.last_result || '') + (stats ? ` — ${stats}` : '');
  } catch (_) {}
}
setInterval(() => { if (cfg) loadCrawlStatus(); }, 6000);

// Auto-index + auto-fetch whenever a bookmark folder is ticked.
async function syncSelectedBookmarks(showMessage) {
  const ids = Array.from(document.querySelectorAll('#bookmark-tree input[data-folder]:checked'))
    .map(x => x.dataset.folder);
  if (!ids.length) {
    if (showMessage) $('bookmark-msg').textContent = 'Select at least one folder first.';
    return;
  }
  if (typeof chrome === 'undefined' || !chrome.bookmarks?.getSubTree) {
    $('bookmark-msg').textContent = 'Live browser bookmark folders are available in the extension settings; use Import bookmarks HTML here.';
    return;
  }
  try {
    const folders = await Promise.all(ids.map(id => {
      if (id.startsWith('imp-')) {
        const node = importedTree ? findImportedNode(importedTree, id) : null;
        return node ? Promise.resolve(node) : Promise.resolve(null);
      }
      return new Promise((resolve, reject) => chrome.bookmarks.getSubTree(id, r =>
        chrome.runtime.lastError ? reject(new Error(chrome.runtime.lastError.message)) : resolve(r[0]))
      );
    }));
    const res = await api('/bookmarks', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ folders: folders.filter(Boolean) }),
    });
    // Persist selected folder IDs.
    cfg.bookmark_folders = ids;
    await new Promise(resolve => api('/config', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(cfg),
    }).then(resolve).catch(resolve));
    if (showMessage) $('bookmark-msg').textContent = `Indexed ${res.bookmarks} bookmarks — fetching page text…`;
    setStatus(`bookmarks indexed (${res.bookmarks})`, 'ok');
    loadCrawlStatus();
  } catch (e) {
    $('bookmark-msg').textContent = `Error: ${e.message}`;
    setStatus(e.message, 'err');
  }
}

$('bookmark-tree').addEventListener('change', (e) => {
  if (e.target.closest('input[data-folder]')) syncSelectedBookmarks(false);
});

$('index-bookmarks').addEventListener('click', () => syncSelectedBookmarks(true));

function loadThemeUI() {
  const sel = $('theme-select');
  if (!sel || !window.MiindexTheme) return;
  const list = MiindexTheme.listPalettes();
  sel.innerHTML = list.map(p => `<option value="${esc(p.id)}">${esc(p.name)}</option>`).join('');
  const current = document.documentElement.dataset.theme || 'tequila-sunrise';
  if (list.some(p => p.id === current)) sel.value = current;
  renderThemeSwatches();
}

function renderThemeSwatches() {
  const host = $('theme-swatches');
  if (!host || !window.MiindexTheme) return;
  const id = $('theme-select').value;
  const p = MiindexTheme.findPalette(id);
  host.innerHTML = (p.swatches || []).slice(0, 8).map(s => {
    const hex = String(s.hex || '').replace('#', '').slice(0, 6);
    return `<span class="swatch" title="${esc(s.name)} #${esc(hex)}" style="background:#${esc(hex)}"></span>`;
  }).join('');
}

$('theme-select')?.addEventListener('change', (e) => {
  MiindexTheme.apply(MiindexTheme.findPalette(e.target.value));
  renderThemeSwatches();
});
$('import-theme')?.addEventListener('click', () => $('theme-file').click());
$('theme-file')?.addEventListener('change', async (e) => {
  const f = e.target.files && e.target.files[0];
  if (!f) return;
  try {
    const data = JSON.parse(await f.text());
    const palettes = Array.isArray(data) ? data : [data];
    const valid = palettes.find(p => p && p.swatches && Array.isArray(p.swatches));
    if (!valid) throw new Error('No palette with swatches found in JSON');
    valid.id = valid.id || 'custom-' + Date.now();
    valid.name = valid.name || f.name.replace(/\.json$/i, '');
    MiindexTheme.apply(valid);
    loadThemeUI();
    $('theme-select').value = valid.id;
    setStatus(`theme "${valid.name}" loaded`, 'ok');
  } catch (err) { setStatus(err.message, 'err'); }
  e.target.value = '';
});

// Folder drag-and-drop + confirmation before indexing.
function showConfirm(title, message, folders, inputId, startAction) {
  const overlay = document.createElement('div');
  overlay.className = 'confirm-box';
  overlay.innerHTML = `
    <div class="confirm-card">
      <h3>${esc(title)}</h3>
      <p>${esc(message)}</p>
      <ul>${folders.map(f => `<li>${esc(f)}</li>`).join('')}</ul>
      <label class="hint">Path to index (browsers hide absolute paths on drop — verify or edit):</label>
      <input id="confirm-path" type="text" value="${esc(folders[0] || '')}" style="width:100%;margin-top:6px">
      <div class="confirm-actions">
        <button type="button" id="confirm-cancel">Cancel</button>
        <button type="button" id="confirm-ok" class="primary">Confirm &amp; index</button>
      </div>
    </div>`;
  document.body.appendChild(overlay);
  const close = () => overlay.remove();
  overlay.querySelector('#confirm-cancel').addEventListener('click', close);
  overlay.addEventListener('click', e => { if (e.target === overlay) close(); });
  overlay.querySelector('#confirm-ok').addEventListener('click', async () => {
    const path = overlay.querySelector('#confirm-path').value.trim();
    close();
    if (!path) return;
    const ta = $(inputId);
    const existing = ta.value.split('\n').map(s => s.trim()).filter(Boolean);
    if (!existing.includes(path)) existing.push(path);
    ta.value = existing.join('\n');
    $('save').click();
    await startAction();
  });
}

async function entriesFromDrop(e) {
  e.preventDefault();
  const out = [];
  const items = e.dataTransfer?.items || [];
  for (const item of items) {
    if (item.kind !== 'file') continue;
    const handle = item.getAsFileSystemHandle ? await item.getAsFileSystemHandle() : null;
    if (handle && handle.getSystemPath) {
      try { out.push(await handle.getSystemPath()); continue; } catch (_) {}
    }
    const entry = item.webkitGetAsEntry ? item.webkitGetAsEntry() : null;
    if (entry) out.push(entry.fullPath || entry.name || 'Dropped folder');
  }
  return out;
}

function setupDropZone(zoneId, pickerId, inputId, title, description, actionEndpoint, statusId) {
  const zone = $(zoneId);
  const picker = $(pickerId);
  if (!zone || !picker) return;
  zone.addEventListener('dragover', e => { e.preventDefault(); zone.classList.add('dragover'); });
  zone.addEventListener('dragleave', () => zone.classList.remove('dragover'));
  zone.addEventListener('drop', async (e) => {
    zone.classList.remove('dragover');
    const folders = await entriesFromDrop(e);
    if (!folders.length) return;
    showConfirm(title, description, folders, inputId, async () => {
      await api(actionEndpoint, { method: 'POST' });
      if ($(statusId)) $(statusId).textContent = 'Indexing started…';
    });
  });
  zone.querySelector('[data-pick-dir]')?.addEventListener('click', () => picker.click());
  picker.addEventListener('change', async () => {
    const names = Array.from(picker.files || []).map(f => f.webkitRelativePath.split('/')[0]).filter(Boolean);
    const unique = [...new Set(names)];
    if (!unique.length) return;
    showConfirm(title, description, unique, inputId, async () => {
      await api(actionEndpoint, { method: 'POST' });
      if ($(statusId)) $(statusId).textContent = 'Indexing started…';
    });
    picker.value = '';
  });
}

setupDropZone('lf-drop', 'lf-picker', 'lf-dirs', 'Index local media folder?',
  'Whisper.cpp will transcribe audio/video files in this folder and add their transcripts to your local search index. This can take time for large folders.',
  '/sync/local', 'local-sync-msg');

setupDropZone('doc-drop', 'doc-picker', 'doc-dirs', 'Index notes & documents folder?',
  'Markdown, text, HTML and PDF files in this folder will be indexed into full-text search.',
  '/sync/docs', 'doc-sync-msg');

// Settings pages + pinned sources manager.
function showSettingsPage(name) {
  document.querySelectorAll('#settings-nav button').forEach(b =>
    b.classList.toggle('active', b.dataset.page === name));
  document.querySelectorAll('.settings-page').forEach(p =>
    p.classList.toggle('active', p.dataset.page === name));
  window.scrollTo?.(0, 0);
}
document.querySelectorAll('#settings-nav button').forEach(b =>
  b.addEventListener('click', () => showSettingsPage(b.dataset.page)));

async function loadSettingsFavourites() {
  const box = $('settings-fav-list');
  if (!box) return;
  try {
    const data = await api('/favourites');
    const list = data.favourites || [];
    box.innerHTML = list.length
      ? list.map(f => `<span class="fav-chip" title="${esc(f.kind)}">${esc(f.label || f.key)}
          <button type="button" data-rm-kind="${esc(f.kind)}" data-rm-key="${esc(f.key)}" title="Unpin">×</button>
        </span>`).join('')
      : '<span class="hint">No pinned sources yet.</span>';
  } catch (_) { box.innerHTML = '<span class="hint">Could not load pinned sources.</span>'; }
}

$('settings-fav-list')?.addEventListener('click', async (ev) => {
  const btn = ev.target.closest('button[data-rm-kind]');
  if (!btn) return;
  try {
    await api('/favourites', {
      method: 'DELETE',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ kind: btn.dataset.rmKind, key: btn.dataset.rmKey }),
    });
    await loadSettingsFavourites();
  } catch (e) { setStatus(e.message, 'err'); }
});

$('fav-add')?.addEventListener('click', async () => {
  const kind = $('fav-kind').value;
  let key = $('fav-key').value.trim();
  const label = $('fav-label').value.trim();
  if (!key) { $('fav-msg').textContent = 'Enter a domain, channel ID or account name first.'; return; }
  if (kind === 'domain') {
    key = key.replace(/^https?:\/\//i, '').split('/')[0].replace(/^www\./i, '').toLowerCase();
  }
  try {
    await api('/favourites', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ kind, key, label: label || key }),
    });
    $('fav-key').value = ''; $('fav-label').value = '';
    $('fav-msg').textContent = `Pinned ${label || key} — its latest items will appear on the start page.`;
    await loadSettingsFavourites();
  } catch (e) { setStatus(e.message, 'err'); }
});

load();
