// Parse Netscape bookmark HTML exports (Chrome, Firefox, Safari, Edge, Brave)
// into the same {id, title, url, children} tree used by /bookmarks.
function parseBookmarkHtml(html) {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  const dl = doc.querySelector('dl');
  if (!dl) throw new Error('No bookmark list found in this HTML file');

  let nextId = 1;
  function parseDl(dlEl, prefix) {
    const nodes = [];
    let pendingFolder = null;
    for (const child of Array.from(dlEl.children)) {
      const tag = child.tagName.toLowerCase();
      if (tag === 'dt') {
        const h3 = child.querySelector(':scope > h3');
        const a = child.querySelector(':scope > a');
        const nestedDl = child.querySelector(':scope > dl');
        if (h3) {
          const id = `imp-${prefix}-${nextId++}`;
          pendingFolder = {
            id,
            title: (h3.textContent || '').trim(),
            url: null,
            children: nestedDl ? parseDl(nestedDl, id) : [],
          };
          nodes.push(pendingFolder);
        } else if (a && a.getAttribute('href')) {
          nodes.push({
            id: `imp-${prefix}-${nextId++}`,
            title: (a.textContent || '').trim(),
            url: a.getAttribute('href'),
            children: [],
          });
        }
      } else if (tag === 'dd') {
        // Description lines are ignored.
        continue;
      }
    }
    return nodes;
  }

  const roots = parseDl(dl, 'root');
  return {
    id: 'imp-root',
    title: 'Imported bookmarks',
    url: null,
    children: roots,
  };
}
