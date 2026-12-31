// Secondary popup UI: clip current page into Miindex, or open the main web UI.
const BASE = 'http://127.0.0.1:18765';
const WEB_UI = 'http://miindex.local:18765/app/results.html';
const $ = (id) => document.getElementById(id);

function setStatus(text, cls) {
  $('status').textContent = text;
  $('status').className = 'status' + (cls ? ' ' + cls : '');
}

async function checkBridge() {
  try {
    const r = await fetch(BASE + '/health');
    if (!r.ok) throw new Error();
    setStatus('ready', 'ok');
  } catch (_) {
    setStatus('bridge offline', 'err');
    $('clip-msg').textContent = 'Start the local bridge: miindex --config config.json serve';
  }
}

$('clip-page').addEventListener('click', async () => {
  const btn = $('clip-page');
  btn.disabled = true;
  btn.textContent = 'Clipping…';
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    if (!tab || !tab.id || !tab.url || !/^https?:\/\//.test(tab.url)) {
      throw new Error('Open a web page first');
    }
    const results = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => ({ title: document.title, text: document.body?.innerText || '' }),
    });
    const page = results?.[0]?.result || {};
    const res = await fetch(BASE + '/clip', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: tab.url, title: page.title, text: page.text }),
    });
    const body = await res.json();
    if (!res.ok) throw new Error(body.error || `HTTP ${res.status}`);
    $('clip-msg').textContent = `Clipped "${page.title || tab.url}" — ${body.segments} sections indexed.`;
    setStatus('clipped ✓', 'ok');
  } catch (e) {
    $('clip-msg').textContent = `Clip failed: ${e.message}`;
    setStatus('error', 'err');
  } finally {
    btn.disabled = false;
    btn.textContent = '✂ Clip this page';
  }
});

$('open-web').addEventListener('click', () => {
  chrome.tabs.create({ url: WEB_UI, active: true });
});

$('settings').addEventListener('click', () => {
  const url = chrome.runtime?.getURL ? chrome.runtime.getURL('settings.html') : 'settings.html';
  chrome.tabs.create({ url });
});

checkBridge();
