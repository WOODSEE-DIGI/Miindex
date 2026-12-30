// Passive Instagram capture: observes rendered posts while you scroll.
// No clicks, no GraphQL calls, no cookie extraction, no account changes.
(() => {
  const BASE = 'http://127.0.0.1:18765';
  const seen = new Set();
  const queue = new Map();
  let timer = null;
  let enabled = false;
  let lastPing = 0;

  function loadState() {
    chrome.storage.local.get(['miindex_capture_enabled'], (res) => {
      enabled = !!res.miindex_capture_enabled;
    });
  }
  chrome.storage.onChanged.addListener((changes) => {
    if (changes.miindex_capture_enabled) {
      enabled = !!changes.miindex_capture_enabled.newValue;
      if (enabled) scheduleSweep();
    }
  });
  loadState();
  // Ping the local bridge so Settings can confirm the content script is injected.
  fetch(BASE + '/capture/ping', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ url: location.href }),
  }).catch(() => {});

  function sourceFromPath() {
    const p = location.pathname.toLowerCase();
    const m = p.match(/\/saved\/(\d{4})\/(\d+)/);
    if (m) {
      const name = collectionName();
      return name ? `Saved / ${name}` : `Saved / ${m[1]}`;
    }
    if (p.startsWith('/saved')) return 'Saved';
    if (p.startsWith('/likes') || p.startsWith('/accounts/activity')) return 'Liked';
    if (p.startsWith('/reels')) return 'Reels';
    if (p.startsWith('/p/')) return 'Post';
    return 'Feed';
  }

  function collectionName() {
    // Instagram renders the collection title in the Saved collection header.
    const candidates = document.querySelectorAll('h1, h2, [role="heading"], [data-testid="collection-title"]');
    for (const el of candidates) {
      const t = clean(el.innerText || el.textContent);
      if (t && t.length < 80 && !/^(saved|collections|all posts)$/i.test(t)) return t;
    }
    return '';
  }

  function shortcodeFromHref(href) {
    const m = href.match(/\/(?:p|reel|reels|tv)\/([A-Za-z0-9_-]{6,})/);
    return m ? m[1] : null;
  }

  function clean(s) {
    return String(s || '').replace(/\s+/g, ' ').trim();
  }

  function extractPost(link) {
    const href = link.href;
    const id = shortcodeFromHref(href);
    if (!id || seen.has(id)) return null;
    seen.add(id);

    // Walk up to the post card container (article or a reasonable ancestor).
    let card = link.closest('article');
    if (!card) {
      card = link.parentElement;
      for (let i = 0; i < 5 && card && card !== document.body; i++) {
        if (card.querySelector('img, time, a[href^="/"]')) break;
        card = card.parentElement;
      }
    }
    card = card || link.parentElement;

    // Author: first profile link in the card that isn't the post link itself.
    let author = '';
    const profileLinks = card.querySelectorAll('a[href^="/"]');
    for (const a of profileLinks) {
      const path = a.getAttribute('href') || '';
      const name = clean(a.textContent || a.getAttribute('aria-label') || path.replace(/^\/|\/$/g, ''));
      if (/^\/[A-Za-z0-9._]+\/?$/.test(path) && name && name.length < 60 && !path.includes('/p/')) {
        author = name;
        break;
      }
    }

    // Caption: prefer elements explicitly holding caption text, else card text minus UI chrome.
    let caption = '';
    const captionEl = card.querySelector('[data-testid="post-caption"], .Caption, div[role="button"] span');
    if (captionEl) caption = clean(captionEl.innerText);
    if (!caption) {
      const text = clean(card.innerText || '');
      if (text && text.length < 2200) caption = text;
    }
    if (caption.length > 2000) caption = caption.slice(0, 2000);

    const img = card.querySelector('img[alt], img[src]');
    const imageAlt = img ? clean(img.getAttribute('alt')) : '';
    const rawSrc = img ? img.getAttribute('src') : '';
    const imageUrl = rawSrc && rawSrc.startsWith('https://') && rawSrc.length < 2000 ? rawSrc : null;
    const timeEl = card.querySelector('time[datetime]');
    const ts = timeEl ? Date.parse(timeEl.getAttribute('datetime')) : NaN;

    return {
      id,
      author: author || null,
      caption: caption || null,
      url: href.split('?')[0],
      source: sourceFromPath(),
      timestamp: Number.isFinite(ts) ? Math.floor(ts / 1000) : null,
      image_alt: imageAlt || null,
      image_url: imageUrl,
    };
  }

  function flush() {
    timer = null;
    if (!enabled || queue.size === 0) return;
    const posts = Array.from(queue.values()).slice(0, 200);
    posts.forEach(p => queue.delete(p.id));
    fetch(BASE + '/capture', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ platform: 'Instagram', posts }),
    }).catch(() => {
      // Bridge may be offline; re-queue for next sweep (bounded).
      posts.forEach(p => { if (queue.size < 500) queue.set(p.id, p); });
    });
  }

  function sweep() {
    if (!enabled) return;
    const links = document.querySelectorAll('a[href*="/p/"], a[href*="/reel/"], a[href*="/reels/"], a[href*="/tv/"]');
    const now = Date.now();
    if (now - lastPing > 15000) {
      lastPing = now;
      fetch(BASE + '/capture/ping', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ url: location.href + ` (links=${links.length}, seen=${seen.size})` }),
      }).catch(() => {});
    }
    for (const link of links) {
      const post = extractPost(link);
      if (post) {
        queue.set(post.id, post);
        if (queue.size >= 20 && !timer) {
          timer = setTimeout(flush, 300);
        }
      }
    }
    if (queue.size > 0 && !timer) timer = setTimeout(flush, 1500);
  }

  let sweepTimer = null;
  function scheduleSweep() {
    if (sweepTimer || !enabled) return;
    sweepTimer = setTimeout(() => { sweepTimer = null; sweep(); }, 250);
  }

  const observer = new MutationObserver(scheduleSweep);
  observer.observe(document.documentElement, { childList: true, subtree: true });
  window.addEventListener('scroll', scheduleSweep, { passive: true });
  window.addEventListener('popstate', scheduleSweep);
  setInterval(sweep, 3000);
  scheduleSweep();
})();
