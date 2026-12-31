// Theme engine for Miindex — loads ThemeSwatches.json palettes, applies CSS vars
// with guaranteed text contrast, and supports custom theme JSON import.
(() => {
  const TEQUILA = {
    id: 'tequila-sunrise',
    name: 'Tequila Sunrise',
    description: 'Plum, magenta, coral and amber',
    appearance: 'dark',
    swatches: [
      { name: 'Background', hex: '1A0B24FF' },
      { name: 'Surface', hex: '2C1238FF' },
      { name: 'Surface2', hex: '3C1A4AFF' },
      { name: 'Text', hex: 'FFF4FAFF' },
      { name: 'Subtext', hex: 'E8C4DCFF' },
      { name: 'Accent', hex: 'FF7EB6FF' },
      { name: 'Pink', hex: 'FF4FA3FF' },
      { name: 'Lavender', hex: 'C77DFFFF' },
      { name: 'Peach', hex: 'FFAF7BFF' },
    ],
  };

  let palettes = [TEQUILA];
  const STORAGE_KEY = 'miindex_theme';

  function hexToRgb(hex) {
    const h = String(hex || '').replace('#', '').slice(0, 6);
    if (!/^[0-9a-fA-F]{6}$/.test(h)) return null;
    return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
  }
  function rgbToHex([r, g, b]) {
    return [r, g, b].map(v => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0')).join('');
  }
  function lum([r, g, b]) {
    const f = v => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); };
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
  }
  function contrast(a, b) {
    const [l1, l2] = [lum(a), lum(b)].sort((x, y) => y - x);
    return (l1 + 0.05) / (l2 + 0.05);
  }
  function ensureContrast(fg, bg, min = 4.5) {
    let c = hexToRgb(fg), b = hexToRgb(bg);
    if (!c || !b) return fg;
    if (contrast(c, b) >= min) return rgbToHex(c);
    const target = lum(b) > 0.4 ? [20, 12, 28] : [255, 246, 252];
    for (let i = 0; i <= 10; i++) {
      const mix = c.map((v, j) => v + (target[j] - v) * (i / 10));
      if (contrast(mix, b) >= min) return rgbToHex(mix);
    }
    return rgbToHex(target);
  }
  function swatch(palette, names, fallback) {
    for (const n of names) {
      const s = (palette.swatches || []).find(x => x.name.toLowerCase() === n.toLowerCase());
      const rgb = s && hexToRgb(s.hex);
      if (rgb) return rgbToHex(rgb);
    }
    return fallback;
  }

  function apply(palette, save = true) {
    const bg = swatch(palette, ['Background', 'Base', 'Crust'], '1A0B24');
    const panel = swatch(palette, ['Surface', 'Surface 0', 'Mantle'], '2C1238');
    const panel2 = swatch(palette, ['Surface2', 'Surface 1', 'Surface 2'], '3C1A4A');
    const line = swatch(palette, ['Overlay 0', 'Surface 2'], '5A2D6B');
    const accent = swatch(palette, ['Accent', 'Pink', 'Mauve'], 'FF7EB6');
    const pink = swatch(palette, ['Pink', 'Accent'], 'FF4FA3');
    const lavender = swatch(palette, ['Lavender', 'Mauve', 'Accent'], 'C77DFF');
    const peach = swatch(palette, ['Peach', 'Yellow', 'Accent'], 'FFAF7B');
    const rawFg = swatch(palette, ['Text'], 'FFF4FA');
    const rawMuted = swatch(palette, ['Subtext', 'Subtext 0'], 'E8C4DC');
    const fg = ensureContrast(rawFg, bg, 7);
    const muted = ensureContrast(rawMuted, bg, 4.5);
    const accentSafe = ensureContrast(accent, bg, 4.5);
    const root = document.documentElement;
    const vars = {
      '--bg': `#${bg}`, '--panel': `#${panel}`, '--panel-2': `#${panel2}`,
      '--line': `#${line}`, '--fg': `#${fg}`, '--muted': `#${muted}`,
      '--accent': `#${accentSafe}`, '--accent-raw': `#${accent}`,
      '--pink': `#${pink}`, '--lavender': `#${lavender}`, '--peach': `#${peach}`,
      '--grad': `linear-gradient(135deg, #${bg} 0%, #${panel} 42%, #${panel2} 72%, #${bg} 100%)`,
      '--grad-bar': `linear-gradient(90deg, #${pink}, #${lavender}, #${peach})`,
    };
    for (const [k, v] of Object.entries(vars)) root.style.setProperty(k, v);
    root.dataset.theme = palette.id || 'custom';
    if (save) {
      try { localStorage.setItem(STORAGE_KEY, JSON.stringify(palette)); } catch (_) {}
      if (typeof chrome !== 'undefined' && chrome.storage?.local) {
        chrome.storage.local.set({ miindex_theme: palette });
      }
    }
    document.dispatchEvent(new CustomEvent('miindex-theme-changed', { detail: palette }));
    return vars;
  }

  function listPalettes() { return palettes; }
  function findPalette(id) { return palettes.find(p => p.id === id) || TEQUILA; }

  async function init() {
    try {
      const res = await fetch('themes/ThemeSwatches.json');
      if (res.ok) {
        const data = await res.json();
        if (Array.isArray(data) && data.length) palettes = [TEQUILA, ...data];
      }
    } catch (_) {}
    let saved = null;
    try { saved = JSON.parse(localStorage.getItem(STORAGE_KEY) || 'null'); } catch (_) {}
    if (!saved && typeof chrome !== 'undefined' && chrome.storage?.local) {
      saved = await new Promise(r => chrome.storage.local.get(['miindex_theme'], x => r(x.miindex_theme || null)));
    }
    apply(saved || findPalette('tequila-sunrise'), false);
    if (typeof chrome !== 'undefined' && chrome.storage?.onChanged) {
      chrome.storage.onChanged.addListener((changes) => {
        if (changes.miindex_theme?.newValue) apply(changes.miindex_theme.newValue, false);
      });
    }
  }

  window.MiindexTheme = { init, apply, listPalettes, findPalette, TEQUILA };
  init();
})();
