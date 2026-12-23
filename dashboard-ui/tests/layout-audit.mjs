#!/usr/bin/env node
/**
 * Deterministic UI layout breakage audit library + CLI (Node stdlib only).
 * Matches the AttODao/hermes-ops `scripts/gui-test/ui-layout-audit.mjs` contract.
 * Works with Playwright Page instances (CSP-safe: no eval), raw CDP sessions
 * (`Runtime.evaluate`), or pre-collected JSON snapshots for unit testing.
 */
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const DEFAULT_OPTIONS = {
  overflowTolerance: 1,
  overlapTolerance: 1,
  clipTolerance: 2,
  viewportEdgeTolerance: 1,
  minTouchSize: 44,
  touchViewportMaxWidth: 900,
  touch: false,
  checkContrast: true,
  minNormalTextContrast: 4.5,
  minLargeTextContrast: 3.0,
  minControlBorderContrast: 3.0,
  ignoreOverlapSelectors: [],
  ignoreClipSelectors: [],
  ignoreTouchTargetSelectors: [],
  ignoreContrastSelectors: [],
  consoleErrors: [],
  pageErrors: [],
};

/**
 * Parse CSS rgb()/rgba()/#hex color strings into { r, g, b, a } (r,g,b in 0..255, a in 0..1).
 */
export function parseCssColor(input) {
  if (!input || typeof input !== 'string') return null;
  const s = input.trim().toLowerCase();
  if (s === 'transparent') return { r: 0, g: 0, b: 0, a: 0 };

  const hex = s.match(/^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/);
  if (hex) {
    const h = hex[1];
    if (h.length === 3 || h.length === 4) {
      const r = parseInt(h[0] + h[0], 16);
      const g = parseInt(h[1] + h[1], 16);
      const b = parseInt(h[2] + h[2], 16);
      const a = h.length === 4 ? parseInt(h[3] + h[3], 16) / 255 : 1;
      return { r, g, b, a };
    }
    const r = parseInt(h.slice(0, 2), 16);
    const g = parseInt(h.slice(2, 4), 16);
    const b = parseInt(h.slice(4, 6), 16);
    const a = h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1;
    return { r, g, b, a };
  }

  const rgb = s.match(
    /^rgba?\(\s*([0-9.]+)\s*[,\s]\s*([0-9.]+)\s*[,\s]\s*([0-9.]+)(?:\s*[,/]\s*([0-9.]+%?))?\s*\)$/
  );
  if (rgb) {
    const r = Math.max(0, Math.min(255, Number(rgb[1])));
    const g = Math.max(0, Math.min(255, Number(rgb[2])));
    const b = Math.max(0, Math.min(255, Number(rgb[3])));
    let a = 1;
    if (rgb[4] !== undefined) {
      a = rgb[4].endsWith('%') ? parseFloat(rgb[4]) / 100 : parseFloat(rgb[4]);
      a = Math.max(0, Math.min(1, a));
    }
    return { r, g, b, a };
  }

  const srgb = s.match(
    /^color\(\s*srgb\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)(?:\s*\/\s*([0-9.eE+-]+%?))?\s*\)$/
  );
  if (srgb) {
    const r = Math.max(0, Math.min(255, Number(srgb[1]) * 255));
    const g = Math.max(0, Math.min(255, Number(srgb[2]) * 255));
    const b = Math.max(0, Math.min(255, Number(srgb[3]) * 255));
    let a = 1;
    if (srgb[4] !== undefined) {
      a = srgb[4].endsWith('%') ? parseFloat(srgb[4]) / 100 : parseFloat(srgb[4]);
      a = Math.max(0, Math.min(1, a));
    }
    return { r, g, b, a };
  }
  return null;
}

export function compositeOver(fg, bg) {
  const a = fg.a ?? 1;
  if (a >= 1) return { r: fg.r, g: fg.g, b: fg.b, a: 1 };
  const ba = bg.a ?? 1;
  const outA = a + ba * (1 - a);
  if (outA <= 0) return { r: 0, g: 0, b: 0, a: 0 };
  return {
    r: (fg.r * a + bg.r * ba * (1 - a)) / outA,
    g: (fg.g * a + bg.g * ba * (1 - a)) / outA,
    b: (fg.b * a + bg.b * ba * (1 - a)) / outA,
    a: outA,
  };
}

export function relativeLuminance(r, g, b) {
  const toLinear = (c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
}

export function contrastRatio(fgInput, bgInput) {
  const fgRaw = typeof fgInput === 'string' ? parseCssColor(fgInput) : fgInput;
  const bgRaw = typeof bgInput === 'string' ? parseCssColor(bgInput) : bgInput;
  if (!fgRaw || !bgRaw) return null;
  const bg = bgRaw.a < 1 ? compositeOver(bgRaw, { r: 255, g: 255, b: 255, a: 1 }) : bgRaw;
  const fg = fgRaw.a < 1 ? compositeOver(fgRaw, bg) : fgRaw;
  const l1 = relativeLuminance(fg.r, fg.g, fg.b);
  const l2 = relativeLuminance(bg.r, bg.g, bg.b);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return (lighter + 0.05) / (darker + 0.05);
}

function rectsIntersect(a, b, tol = 0) {
  if (!a || !b) return false;
  const overlapW = Math.min(a.right, b.right) - Math.max(a.left, b.left);
  const overlapH = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
  return overlapW > tol && overlapH > tol;
}

function normalizeRect(r) {
  if (!r) return null;
  const left = Number(r.left ?? r.x ?? 0);
  const top = Number(r.top ?? r.y ?? 0);
  const width = Number(r.width ?? ((r.right ?? left) - left));
  const height = Number(r.height ?? ((r.bottom ?? top) - top));
  const right = Number(r.right ?? (left + width));
  const bottom = Number(r.bottom ?? (top + height));
  return { left, top, width, height, right, bottom };
}

function matchesSelectorList(el, selectors) {
  if (!selectors || selectors.length === 0) return false;
  const hay = `${el.selector || ''} ${el.tag || ''} ${(el.classes || []).map((c) => `.${c}`).join(' ')}`;
  return selectors.some((sel) => {
    if (!sel) return false;
    if (Array.isArray(el.matchedIgnoreSelectors) && el.matchedIgnoreSelectors.includes(sel)) {
      return true;
    }
    return hay.includes(sel);
  });
}

function hasIgnoreFlag(el, key) {
  if (!el) return false;
  if (Array.isArray(el.auditIgnore) && el.auditIgnore.includes(key)) return true;
  const classes = el.classes || [];
  if (key === 'truncate' && classes.includes('allow-truncate')) return true;
  if (key === 'overlap' && classes.includes('allow-overlap')) return true;
  if (key === 'touch-target' && classes.includes('allow-small-target')) return true;
  if (key === 'contrast' && classes.includes('allow-low-contrast')) return true;
  return false;
}

function isAncestorOrDescendant(a, b) {
  if (!a || !b) return false;
  if (a.id != null && b.id != null && a.id === b.id) return true;
  if (Array.isArray(a.ancestorIds) && b.id != null && a.ancestorIds.includes(b.id)) return true;
  if (Array.isArray(b.ancestorIds) && a.id != null && b.ancestorIds.includes(a.id)) return true;
  return false;
}

/**
 * Pure deterministic layout breakage analysis on a collected snapshot.
 * Checks all 9 breakage categories.
 */
export function analyzeLayoutSnapshot(snapshot, rawOptions = {}) {
  const opts = { ...DEFAULT_OPTIONS, ...rawOptions };
  const violations = [];
  const viewport = snapshot?.viewport || { width: 0, height: 0 };
  const doc = snapshot?.document || { scrollWidth: 0, scrollHeight: 0, clientWidth: viewport.width };
  const elements = (snapshot?.elements || []).map((el) => ({
    ...el,
    rect: normalizeRect(el.rect),
  }));

  const addViolation = (rule, severity, message, details = {}) => {
    violations.push({ rule, severity, message, ...details });
  };

  // 1. Horizontal overflow
  if (viewport.width > 0 && doc.scrollWidth > viewport.width + opts.overflowTolerance) {
    addViolation(
      'horizontal-overflow',
      'error',
      `Document scrollWidth (${doc.scrollWidth}px) exceeds viewport width (${viewport.width}px) by ${doc.scrollWidth - viewport.width}px`,
      { scrollWidth: doc.scrollWidth, viewportWidth: viewport.width }
    );
  }

  // 2. Interactive / sibling bounding-box overlaps
  const overlapCandidates = elements.filter(
    (el) =>
      el.visible !== false &&
      el.rect &&
      el.rect.width > 0 &&
      el.rect.height > 0 &&
      (el.interactive || el.checkSiblingOverlap) &&
      !hasIgnoreFlag(el, 'overlap') &&
      !matchesSelectorList(el, opts.ignoreOverlapSelectors)
  );
  const seenOverlapPairs = new Set();
  for (let i = 0; i < overlapCandidates.length; i++) {
    const a = overlapCandidates[i];
    for (let j = i + 1; j < overlapCandidates.length; j++) {
      const b = overlapCandidates[j];
      const bothInteractive = Boolean(a.interactive && b.interactive);
      const sameParent = a.parentId != null && a.parentId === b.parentId;
      if (!bothInteractive && !sameParent) continue;
      if ((a.modalId ?? null) !== (b.modalId ?? null)) continue;
      if (isAncestorOrDescendant(a, b)) continue;
      if (rectsIntersect(a.rect, b.rect, opts.overlapTolerance)) {
        const pairKey = `${Math.min(a.id ?? i, b.id ?? j)}:${Math.max(a.id ?? i, b.id ?? j)}`;
        if (seenOverlapPairs.has(pairKey)) continue;
        seenOverlapPairs.add(pairKey);
        addViolation(
          'element-overlap',
          'error',
          `Overlapping elements: ${a.selector || a.tag} and ${b.selector || b.tag}`,
          {
            first: { selector: a.selector || a.tag, rect: a.rect },
            second: { selector: b.selector || b.tag, rect: b.rect },
          }
        );
      }
    }
  }

  // 3. Unintended text clipping / truncation
  for (const el of elements) {
    if (el.visible === false || !el.isTextCheckTarget) continue;
    if (hasIgnoreFlag(el, 'truncate') || matchesSelectorList(el, opts.ignoreClipSelectors)) continue;
    const sw = Number(el.scrollWidth ?? 0);
    const cw = Number(el.clientWidth ?? 0);
    const sh = Number(el.scrollHeight ?? 0);
    const ch = Number(el.clientHeight ?? 0);
    const clippedX = cw > 0 && sw > cw + opts.clipTolerance;
    const clippedY = ch > 0 && sh > ch + opts.clipTolerance;
    if (clippedX || clippedY) {
      addViolation(
        'text-clipping',
        'error',
        `Text clipped on ${el.selector || el.tag} (scroll ${sw}x${sh} > client ${cw}x${ch})`,
        {
          selector: el.selector || el.tag,
          text: (el.text || '').slice(0, 80),
          scrollWidth: sw,
          clientWidth: cw,
          scrollHeight: sh,
          clientHeight: ch,
        }
      );
    }
  }

  // 4. Off-viewport modals/dialogs/popovers
  for (const el of elements) {
    if (el.visible === false || !el.isOverlay || !el.rect) continue;
    if (el.rect.width <= 0 || el.rect.height <= 0) continue;
    const t = opts.viewportEdgeTolerance;
    const outLeft = el.rect.left < -t;
    const outTop = el.rect.top < -t;
    const outRight = viewport.width > 0 && el.rect.right > viewport.width + t;
    const outBottom = viewport.height > 0 && el.rect.bottom > viewport.height + t;
    if (outLeft || outTop || outRight || outBottom) {
      addViolation(
        'off-viewport-overlay',
        'error',
        `Overlay ${el.selector || el.tag} extends outside viewport (${viewport.width}x${viewport.height})`,
        { selector: el.selector || el.tag, rect: el.rect, viewport }
      );
    }
  }

  // 5. Sticky/fixed bar occlusion of focused element
  const active = snapshot?.activeElement
    ? { ...snapshot.activeElement, rect: normalizeRect(snapshot.activeElement.rect) }
    : null;
  if (active && active.visible !== false && active.rect && active.rect.width > 0 && active.rect.height > 0) {
    const fixedBars = elements.filter(
      (el) =>
        el.visible !== false &&
        el.rect &&
        el.rect.width > 0 &&
        el.rect.height > 0 &&
        (el.position === 'fixed' || el.position === 'sticky') &&
        !isAncestorOrDescendant(active, el)
    );
    for (const bar of fixedBars) {
      if (rectsIntersect(active.rect, bar.rect, 0)) {
        addViolation(
          'sticky-focus-occlusion',
          'error',
          `Focused element ${active.selector || active.tag} is occluded by ${bar.position} bar ${bar.selector || bar.tag}`,
          {
            activeElement: { selector: active.selector || active.tag, rect: active.rect },
            occluder: { selector: bar.selector || bar.tag, position: bar.position, rect: bar.rect },
          }
        );
      }
    }
  }

  // 6. Mobile/tablet touch target minimum size (< 44x44px)
  const checkTouch = Boolean(opts.touch) || (viewport.width > 0 && viewport.width <= opts.touchViewportMaxWidth);
  if (checkTouch) {
    for (const el of elements) {
      if (el.visible === false || !el.interactive || !el.rect) continue;
      if (el.rect.width <= 0 || el.rect.height <= 0) continue; // caught by check 7
      if (hasIgnoreFlag(el, 'touch-target') || matchesSelectorList(el, opts.ignoreTouchTargetSelectors)) continue;
      const tr = el.touchRect ? normalizeRect(el.touchRect) : el.rect;
      if (tr.width < opts.minTouchSize || tr.height < opts.minTouchSize) {
        addViolation(
          'touch-target-too-small',
          'error',
          `Interactive control ${el.selector || el.tag} is ${Math.round(tr.width)}x${Math.round(tr.height)}px (< ${opts.minTouchSize}x${opts.minTouchSize}px)`,
          {
            selector: el.selector || el.tag,
            width: tr.width,
            height: tr.height,
            minTouchSize: opts.minTouchSize,
          }
        );
      }
    }
  }

  // 7. Zero-size visible controls / broken <img> / empty <svg>
  for (const el of elements) {
    if (el.visible === false) continue;
    const r = el.rect;
    const zeroRect = !r || r.width === 0 || r.height === 0;
    if (el.tag === 'img') {
      const isDeferredLazy =
        el.imgLoading === 'lazy' &&
        el.imgComplete === false &&
        r &&
        viewport.height > 0 &&
        (r.top > viewport.height || r.bottom < 0);
      const natW = Number(el.naturalWidth ?? 1);
      const isBroken =
        zeroRect ||
        (el.imgComplete !== false && natW === 0) ||
        (!isDeferredLazy && el.imgComplete === false && natW === 0);
      if (isBroken) {
        addViolation(
          'broken-image',
          'error',
          `Broken or zero-size image: ${el.selector || 'img'}`,
          { selector: el.selector || 'img', src: el.src || '', naturalWidth: el.naturalWidth ?? 0, rect: r }
        );
      }
    } else if (el.tag === 'svg') {
      const emptyBbox = el.svgBbox && el.svgBbox.width === 0 && el.svgBbox.height === 0;
      if (zeroRect || emptyBbox) {
        addViolation(
          'empty-svg',
          'error',
          `Zero-size or empty SVG: ${el.selector || 'svg'}`,
          { selector: el.selector || 'svg', rect: r, svgBbox: el.svgBbox || null }
        );
      }
    } else if (el.interactive && zeroRect) {
      addViolation(
        'zero-size-control',
        'error',
        `Zero-size visible interactive control: ${el.selector || el.tag}`,
        { selector: el.selector || el.tag, rect: r }
      );
    }
  }

  // 8. Runtime WCAG 2.x contrast ratio check
  if (opts.checkContrast) {
    for (const el of elements) {
      if (el.visible === false) continue;
      if (hasIgnoreFlag(el, 'contrast') || matchesSelectorList(el, opts.ignoreContrastSelectors)) continue;

      if (el.hasDirectText && !el.bgClipText && el.color && el.effectiveBgColor) {
        const parsedFg = parseCssColor(el.color);
        const ratio = parsedFg && parsedFg.a > 0 ? contrastRatio(el.color, el.effectiveBgColor) : null;
        if (ratio !== null) {
          const fontSize = Number(el.fontSize ?? 16);
          const fontWeight = Number(el.fontWeight ?? 400);
          const isLarge = fontSize >= 24 || (fontSize >= 18.66 && fontWeight >= 700);
          const minRatio = isLarge ? opts.minLargeTextContrast : opts.minNormalTextContrast;
          if (ratio < minRatio) {
            addViolation(
              'low-text-contrast',
              'error',
              `Text contrast ${ratio.toFixed(2)}:1 < ${minRatio}:1 on ${el.selector || el.tag}`,
              {
                selector: el.selector || el.tag,
                ratio: Number(ratio.toFixed(2)),
                required: minRatio,
                isLargeText: isLarge,
                color: el.color,
                background: el.effectiveBgColor,
                text: (el.text || '').slice(0, 60),
              }
            );
          }
        }
      }

      if (
        el.interactive &&
        el.isFormControl !== false &&
        Number(el.borderWidth ?? 0) >= 1 &&
        el.borderColor &&
        el.parentBgColor
      ) {
        const parsedBorder = parseCssColor(el.borderColor);
        if (parsedBorder && parsedBorder.a > 0) {
          const ratio = contrastRatio(el.borderColor, el.parentBgColor);
          if (ratio !== null && ratio < opts.minControlBorderContrast) {
            addViolation(
              'low-border-contrast',
              'error',
              `Control border contrast ${ratio.toFixed(2)}:1 < ${opts.minControlBorderContrast}:1 on ${el.selector || el.tag}`,
              {
                selector: el.selector || el.tag,
                ratio: Number(ratio.toFixed(2)),
                required: opts.minControlBorderContrast,
                borderColor: el.borderColor,
                parentBackground: el.parentBgColor,
              }
            );
          }
        }
      }
    }
  }

  // 9. Font load verification & console/pageerror collection
  const fonts = snapshot?.fonts || [];
  for (const f of fonts) {
    if (f.status === 'error') {
      addViolation('font-load-error', 'error', `Failed to load font face: ${f.family || 'unknown'}`, {
        font: f,
      });
    }
  }

  const consoleErrors = [...(snapshot?.consoleErrors || []), ...(opts.consoleErrors || [])];
  for (const err of consoleErrors) {
    addViolation('console-error', 'error', `Console error: ${typeof err === 'string' ? err : err.text || JSON.stringify(err)}`, {
      error: err,
    });
  }

  const pageErrors = [...(snapshot?.pageErrors || []), ...(opts.pageErrors || [])];
  for (const err of pageErrors) {
    addViolation('page-error', 'error', `Uncaught page error: ${typeof err === 'string' ? err : err.message || JSON.stringify(err)}`, {
      error: err,
    });
  }

  const byRule = {};
  for (const v of violations) {
    byRule[v.rule] = (byRule[v.rule] || 0) + 1;
  }

  return {
    ok: violations.length === 0,
    summary: {
      violationCount: violations.length,
      byRule,
      viewport,
      checkedElements: elements.length,
      fontCount: fonts.length,
    },
    violations,
  };
}

/**
 * Browser-side collector function (self-contained so Playwright `page.evaluate`
 * can run it directly without `eval()`, preserving strict CSP compliance).
 */
async function collectLayoutSnapshotInBrowser(ignoreSelectors = []) {
  if (document.fonts && document.fonts.ready) {
    try {
      await Promise.race([document.fonts.ready, new Promise((r) => setTimeout(r, 1500))]);
    } catch {}
  }
  const idMap = new WeakMap();
  let nextId = 1;
  const getId = (el) => {
    if (!el) return null;
    if (!idMap.has(el)) idMap.set(el, nextId++);
    return idMap.get(el);
  };
  // Strip build-path-dependent Dioxus CSS module hashes (e.g. dx-button-149e8bc4)
  // so selectors stay deterministic across worktrees.
  const stableClasses = (el) =>
    Array.from(el.classList || []).filter((c) => !/^dx-[a-z0-9_-]+-[0-9a-f]{6,}$/i.test(c));
  const describeEl = (el) => {
    if (!el || !el.tagName) return 'unknown';
    const tag = el.tagName.toLowerCase();
    if (el.id) return tag + '#' + el.id;
    const cls = stableClasses(el).slice(0, 2).join('.');
    return cls ? tag + '.' + cls : tag;
  };
  const isInsideClosedDetails = (el) => {
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const parent = cur.parentElement;
      if (parent && parent.tagName && parent.tagName.toLowerCase() === 'details' && !parent.open) {
        if (cur.tagName.toLowerCase() !== 'summary') return true;
      }
      cur = parent;
    }
    return false;
  };
  const isVisuallyHidden = (el, cs) => {
    if (el.classList && (el.classList.contains('visually-hidden') || el.classList.contains('sr-only'))) {
      return true;
    }
    if (typeof el.closest === 'function' && el.closest('.visually-hidden, .sr-only')) {
      return true;
    }
    const r = el.getBoundingClientRect();
    if (
      r.width <= 1 &&
      r.height <= 1 &&
      (cs.clip === 'rect(0px, 0px, 0px, 0px)' || cs.clipPath === 'inset(50%)')
    ) {
      return true;
    }
    return false;
  };
  const isVisible = (el, cs) => {
    if (!el || el.nodeType !== 1) return false;
    if (el.hidden) return false;
    if (typeof el.closest === 'function' && el.closest('[inert]')) return false;
    if (isInsideClosedDetails(el)) return false;
    if (!cs) cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden' || cs.visibility === 'collapse') return false;
    if (parseFloat(cs.opacity || '1') <= 0) return false;
    if (isVisuallyHidden(el, cs)) return false;
    if (typeof el.checkVisibility === 'function') {
      try {
        if (!el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return false;
      } catch {}
    } else if (el.getClientRects().length === 0) {
      return false;
    }
    return true;
  };
  const parseBrowserColor = (s) => {
    if (!s || typeof s !== 'string') return null;
    const t = s.trim().toLowerCase();
    if (t === 'transparent') return { r: 0, g: 0, b: 0, a: 0 };
    const rgb = t.match(
      /^rgba?\(\s*([0-9.]+)\s*[,\s]\s*([0-9.]+)\s*[,\s]\s*([0-9.]+)(?:\s*[,/]\s*([0-9.]+%?))?\s*\)$/
    );
    if (rgb) {
      let a = 1;
      if (rgb[4] !== undefined) a = rgb[4].endsWith('%') ? parseFloat(rgb[4]) / 100 : parseFloat(rgb[4]);
      return { r: Number(rgb[1]), g: Number(rgb[2]), b: Number(rgb[3]), a: Math.max(0, Math.min(1, a)) };
    }
    const srgb = t.match(
      /^color\(\s*srgb\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)\s+([0-9.eE+-]+)(?:\s*\/\s*([0-9.eE+-]+%?))?\s*\)$/
    );
    if (srgb) {
      let a = 1;
      if (srgb[4] !== undefined) a = srgb[4].endsWith('%') ? parseFloat(srgb[4]) / 100 : parseFloat(srgb[4]);
      return { r: Number(srgb[1]) * 255, g: Number(srgb[2]) * 255, b: Number(srgb[3]) * 255, a: Math.max(0, Math.min(1, a)) };
    }
    return null;
  };
  const blendOver = (fg, bg) => {
    const a = fg.a;
    if (a >= 0.999) return { r: fg.r, g: fg.g, b: fg.b, a: 1 };
    const outA = a + bg.a * (1 - a);
    if (outA <= 0) return { r: 0, g: 0, b: 0, a: 0 };
    return {
      r: (fg.r * a + bg.r * bg.a * (1 - a)) / outA,
      g: (fg.g * a + bg.g * bg.a * (1 - a)) / outA,
      b: (fg.b * a + bg.b * bg.a * (1 - a)) / outA,
      a: outA,
    };
  };
  const parseGradientAvgColor = (bgImage) => {
    if (!bgImage || bgImage === 'none' || !bgImage.includes('gradient(')) return null;
    const matches = bgImage.match(/rgba?\([^)]+\)|color\(srgb[^)]+\)/gi);
    if (!matches || matches.length === 0) return null;
    const parsed = matches.map(parseBrowserColor).filter((c) => c && c.a > 0.01);
    if (parsed.length === 0) return null;
    const sum = parsed.reduce((acc, c) => ({ r: acc.r + c.r, g: acc.g + c.g, b: acc.b + c.b, a: acc.a + c.a }), {
      r: 0, g: 0, b: 0, a: 0,
    });
    return {
      r: sum.r / parsed.length,
      g: sum.g / parsed.length,
      b: sum.b / parsed.length,
      a: sum.a / parsed.length,
    };
  };
  const effectiveBg = (el) => {
    const layers = [];
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const style = getComputedStyle(cur);
      const isTextClip = style.webkitBackgroundClip === 'text' || style.backgroundClip === 'text';
      const gradColor = !isTextClip ? parseGradientAvgColor(style.backgroundImage) : null;
      const bgColor = parseBrowserColor(style.backgroundColor);
      if (gradColor && gradColor.a > 0.01) {
        layers.push(gradColor);
        if (gradColor.a >= 0.999) break;
      }
      if (bgColor && bgColor.a > 0.01) {
        layers.push(bgColor);
        if (bgColor.a >= 0.999) break;
      }
      cur = cur.parentElement;
    }
    let acc = { r: 255, g: 255, b: 255, a: 1 };
    for (let i = layers.length - 1; i >= 0; i--) {
      acc = blendOver(layers[i], acc);
    }
    return `rgb(${Math.round(acc.r)}, ${Math.round(acc.g)}, ${Math.round(acc.b)})`;
  };
  const interactiveSel =
    'a[href],button,input:not([type="hidden"]),select,textarea,[role="button"],[role="tab"],[role="checkbox"],[role="radio"],[role="switch"],[tabindex]:not([tabindex="-1"])';
  const formControlSel =
    'button,input:not([type="hidden"]),select,textarea,[role="button"],[role="checkbox"],[role="radio"],[role="switch"]';
  const modalSel = 'dialog[open],[role="dialog"],[role="alertdialog"],[aria-modal="true"]';
  const textTargetSel = 'button,[role="button"],[role="tab"],.badge,h1,h2,h3,h4,h5,h6,a,label';
  const overlaySel =
    '[role="dialog"],[role="alertdialog"],dialog[open],.modal,.popover,.help-tip,.nav-drawer,[data-audit-role="overlay"]';

  const all = Array.from(document.querySelectorAll('*'));
  const elements = [];
  const serializeEl = (el) => {
    const cs = getComputedStyle(el);
    const vis = isVisible(el, cs);
    const r = el.getBoundingClientRect();
    const tag = el.tagName.toLowerCase();
    const interactive = el.matches(interactiveSel);
    const isTextCheckTarget = el.matches(textTargetSel);
    let isOverlay = el.matches(overlaySel);
    if (!isOverlay) {
      try {
        if (el.matches(':popover-open')) isOverlay = true;
      } catch {}
    }
    const position = cs.position;
    const hasDirectText = Array.from(el.childNodes).some(
      (n) => n.nodeType === 3 && n.textContent && n.textContent.trim().length > 0
    );
    if (
      !interactive &&
      !isTextCheckTarget &&
      !isOverlay &&
      tag !== 'img' &&
      tag !== 'svg' &&
      position !== 'fixed' &&
      position !== 'sticky' &&
      !hasDirectText
    ) {
      return null;
    }
    const ancestorIds = [];
    let p = el.parentElement;
    while (p) {
      ancestorIds.push(getId(p));
      p = p.parentElement;
    }
    const matchedIgnoreSelectors = [];
    for (const s of ignoreSelectors) {
      try {
        if (s && el.matches(s)) matchedIgnoreSelectors.push(s);
      } catch {}
    }
    let svgBbox = null;
    if (tag === 'svg' && typeof el.getBBox === 'function') {
      try {
        const b = el.getBBox();
        svgBbox = { width: b.width, height: b.height };
      } catch {}
    }
    const borderWidth = Math.max(
      parseFloat(cs.borderTopWidth) || 0,
      parseFloat(cs.borderRightWidth) || 0,
      parseFloat(cs.borderBottomWidth) || 0,
      parseFloat(cs.borderLeftWidth) || 0
    );
    const rawIgnore = (el.getAttribute('data-audit-ignore') || '').split(/[\s,]+/).filter(Boolean);
    const modalEl = typeof el.closest === 'function' ? el.closest(modalSel) : null;
    const modalId = modalEl ? getId(modalEl) : null;
    const isFormControl = el.matches(formControlSel);
    const bgClipText = cs.webkitBackgroundClip === 'text' || cs.backgroundClip === 'text';
    let touchRect = null;
    if (tag === 'input' && (el.type === 'checkbox' || el.type === 'radio')) {
      let labelEl = typeof el.closest === 'function' ? el.closest('label') : null;
      if (!labelEl && el.id && typeof CSS !== 'undefined' && typeof CSS.escape === 'function') {
        labelEl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
      }
      if (labelEl && isVisible(labelEl)) {
        const lr = labelEl.getBoundingClientRect();
        const left = Math.min(r.left, lr.left);
        const top = Math.min(r.top, lr.top);
        const right = Math.max(r.right, lr.right);
        const bottom = Math.max(r.bottom, lr.bottom);
        touchRect = { left, top, right, bottom, width: right - left, height: bottom - top };
      }
    }
    return {
      id: getId(el),
      parentId: getId(el.parentElement),
      ancestorIds,
      modalId,
      tag,
      selector: describeEl(el),
      classes: stableClasses(el),
      auditIgnore: rawIgnore,
      matchedIgnoreSelectors,
      visible: vis,
      interactive,
      isFormControl,
      bgClipText,
      isTextCheckTarget,
      isOverlay,
      position,
      rect: { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height },
      touchRect,
      scrollWidth: el.scrollWidth,
      clientWidth: el.clientWidth,
      scrollHeight: el.scrollHeight,
      clientHeight: el.clientHeight,
      hasDirectText,
      text: (el.innerText || el.textContent || '').trim().slice(0, 120),
      color: cs.color,
      effectiveBgColor: effectiveBg(el),
      parentBgColor: el.parentElement ? effectiveBg(el.parentElement) : 'rgb(255, 255, 255)',
      fontSize: parseFloat(cs.fontSize) || 16,
      fontWeight: parseInt(cs.fontWeight, 10) || 400,
      borderWidth,
      borderColor: cs.borderTopColor || cs.borderColor,
      imgComplete: tag === 'img' ? el.complete : undefined,
      imgLoading: tag === 'img' ? (el.loading || el.getAttribute('loading') || '') : undefined,
      naturalWidth: tag === 'img' ? el.naturalWidth : undefined,
      src: tag === 'img' ? (el.currentSrc || el.src || '') : undefined,
      svgBbox,
    };
  };

  for (const el of all) {
    const rec = serializeEl(el);
    if (rec) elements.push(rec);
  }

  let activeElement = null;
  if (
    document.activeElement &&
    document.activeElement !== document.body &&
    document.activeElement !== document.documentElement
  ) {
    activeElement = serializeEl(document.activeElement);
  }

  const fonts = [];
  if (document.fonts) {
    for (const f of document.fonts) {
      fonts.push({ family: f.family, status: f.status, weight: f.weight, style: f.style });
    }
  }

  return {
    viewport: { width: window.innerWidth, height: window.innerHeight },
    document: {
      scrollWidth: document.documentElement.scrollWidth,
      scrollHeight: document.documentElement.scrollHeight,
      clientWidth: document.documentElement.clientWidth,
    },
    elements,
    activeElement,
    fonts,
  };
}

function collectIgnoreSelectors(options = {}) {
  return [
    ...(options.ignoreOverlapSelectors || []),
    ...(options.ignoreClipSelectors || []),
    ...(options.ignoreTouchTargetSelectors || []),
    ...(options.ignoreContrastSelectors || []),
  ];
}

/**
 * Self-contained browser evaluation script string for CDP `Runtime.evaluate`.
 */
export function collectLayoutSnapshotScript(options = {}) {
  const ignoreSelectors = JSON.stringify(collectIgnoreSelectors(options));
  return `(${collectLayoutSnapshotInBrowser.toString()})(${ignoreSelectors})`;
}

/**
 * Attach console error and pageerror listeners to a Playwright Page (or compatible EventEmitter).
 */
export function attachErrorCollectors(page) {
  const consoleErrors = [];
  const pageErrors = [];
  if (!page || typeof page.on !== 'function') {
    return { consoleErrors, pageErrors, detach: () => {} };
  }
  const onConsole = (msg) => {
    try {
      const type = typeof msg.type === 'function' ? msg.type() : msg.type;
      if (type === 'error') {
        const text = typeof msg.text === 'function' ? msg.text() : String(msg.text ?? msg);
        consoleErrors.push(text);
      }
    } catch {}
  };
  const onPageError = (err) => {
    pageErrors.push(err?.message || String(err));
  };
  page.on('console', onConsole);
  page.on('pageerror', onPageError);
  return {
    consoleErrors,
    pageErrors,
    detach: () => {
      if (typeof page.off === 'function') {
        page.off('console', onConsole);
        page.off('pageerror', onPageError);
      } else if (typeof page.removeListener === 'function') {
        page.removeListener('console', onConsole);
        page.removeListener('pageerror', onPageError);
      }
    },
  };
}

/**
 * Evaluate layout audit against:
 *  - a Playwright Page (`typeof pageOrEval.evaluate === 'function'`) — CSP-safe
 *  - a raw CDP client (`typeof pageOrEval.send === 'function'`)
 *  - a custom async evaluator function (`typeof pageOrEval === 'function'`)
 *  - a pre-collected snapshot object (for testing/offline analysis)
 */
export async function auditPageLayout(pageOrEval, options = {}) {
  let snapshot;

  if (typeof pageOrEval === 'function') {
    const expr = collectLayoutSnapshotScript(options);
    snapshot = await pageOrEval(expr);
  } else if (pageOrEval && typeof pageOrEval.evaluate === 'function') {
    // Playwright Page: invoke function directly to avoid CSP eval() rejection.
    snapshot = await pageOrEval.evaluate(collectLayoutSnapshotInBrowser, collectIgnoreSelectors(options));
  } else if (pageOrEval && typeof pageOrEval.send === 'function') {
    const expr = collectLayoutSnapshotScript(options);
    const res = await pageOrEval.send('Runtime.evaluate', {
      expression: expr,
      awaitPromise: true,
      returnByValue: true,
    });
    if (res?.exceptionDetails) {
      throw new Error(`CDP Runtime.evaluate exception: ${JSON.stringify(res.exceptionDetails)}`);
    }
    snapshot = res?.result?.value;
  } else if (pageOrEval && typeof pageOrEval === 'object' && pageOrEval.viewport) {
    snapshot = pageOrEval;
  } else {
    throw new Error('auditPageLayout expects a Playwright Page, CDP client, evaluator function, or snapshot object');
  }

  return analyzeLayoutSnapshot(snapshot, options);
}

/**
 * Match a violation against a tracked baseline allowlist entry.
 * Allowlist entries specify `{ rule, selector?, scenario?, secondSelector?, reason }`.
 */
export function matchesAllowlistEntry(violation, entry, scenario = '') {
  if (!entry || entry.rule !== violation.rule) return false;
  if (entry.scenario) {
    if (entry.scenario instanceof RegExp) {
      if (!entry.scenario.test(scenario)) return false;
    } else if (entry.scenario !== scenario) {
      return false;
    }
  }
  const primarySel = violation.selector || violation.first?.selector || violation.activeElement?.selector || '';
  if (entry.selector) {
    if (entry.selector instanceof RegExp) {
      if (!entry.selector.test(primarySel)) return false;
    } else if (!primarySel.includes(entry.selector)) {
      return false;
    }
  }
  if (entry.secondSelector) {
    const secondarySel = violation.second?.selector || violation.occluder?.selector || '';
    if (entry.secondSelector instanceof RegExp) {
      if (!entry.secondSelector.test(secondarySel)) return false;
    } else if (!secondarySel.includes(entry.secondSelector)) {
      return false;
    }
  }
  return true;
}

export function partitionViolations(violations, allowlist = [], scenario = '') {
  const untracked = [];
  const allowlisted = [];
  for (const v of violations || []) {
    const matched = allowlist.find((entry) => matchesAllowlistEntry(v, entry, scenario));
    if (matched) {
      allowlisted.push({ ...v, allowlistReason: matched.reason || 'tracked pre-existing item' });
    } else {
      untracked.push(v);
    }
  }
  return { untracked, allowlisted };
}

/**
 * Accumulator for multi-viewport / multi-state layout audit runs.
 */
export function createAuditReportSession({ reportPath = null, allowlist = [] } = {}) {
  const scenarios = [];
  return {
    scenarios,
    async check(pageOrEval, scenarioName, options = {}) {
      const report = await auditPageLayout(pageOrEval, options);
      const { untracked, allowlisted } = partitionViolations(report.violations, allowlist, scenarioName);
      const entry = {
        scenario: scenarioName,
        ok: untracked.length === 0,
        viewport: report.summary.viewport,
        checkedElements: report.summary.checkedElements,
        fontCount: report.summary.fontCount,
        violationCount: report.violations.length,
        untrackedCount: untracked.length,
        allowlistedCount: allowlisted.length,
        byRule: report.summary.byRule,
        untracked,
        allowlisted,
      };
      scenarios.push(entry);
      return entry;
    },
    buildSummary() {
      const totalViolations = scenarios.reduce((n, s) => n + s.violationCount, 0);
      const untrackedViolations = scenarios.reduce((n, s) => n + s.untrackedCount, 0);
      const allowlistedViolations = scenarios.reduce((n, s) => n + s.allowlistedCount, 0);
      const failedScenarios = scenarios.filter((s) => !s.ok).map((s) => s.scenario);
      return {
        ok: untrackedViolations === 0,
        scenarioCount: scenarios.length,
        failedScenarioCount: failedScenarios.length,
        failedScenarios,
        totalViolations,
        untrackedViolations,
        allowlistedViolations,
        scenarios,
      };
    },
    writeReport(targetPath = reportPath) {
      const summary = this.buildSummary();
      if (targetPath) {
        fs.mkdirSync(path.dirname(targetPath), { recursive: true });
        fs.writeFileSync(targetPath, JSON.stringify(summary, null, 2) + '\n', 'utf8');
      }
      return summary;
    },
  };
}

async function evaluateViaCdpWs(wsUrl, expression) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const id = 1;
    ws.addEventListener('open', () => {
      ws.send(
        JSON.stringify({
          id,
          method: 'Runtime.evaluate',
          params: { expression, awaitPromise: true, returnByValue: true },
        })
      );
    });
    ws.addEventListener('message', (ev) => {
      const msg = JSON.parse(String(ev.data));
      if (msg.id === id) {
        ws.close();
        if (msg.error) reject(new Error(JSON.stringify(msg.error)));
        else if (msg.result?.exceptionDetails) reject(new Error(JSON.stringify(msg.result.exceptionDetails)));
        else resolve(msg.result?.result?.value);
      }
    });
    ws.addEventListener('error', (err) => reject(err));
  });
}

async function main(argv) {
  const args = [...argv];
  let snapshotPath = null;
  let cdpWs = null;
  let cdpHttp = null;
  let outPath = null;
  let printScript = false;
  let options = {};

  while (args.length > 0) {
    const a = args.shift();
    if (a === '--snapshot') snapshotPath = args.shift();
    else if (a === '--cdp') cdpWs = args.shift();
    else if (a === '--cdp-http') cdpHttp = args.shift();
    else if (a === '--out') outPath = args.shift();
    else if (a === '--touch') options.touch = true;
    else if (a === '--no-contrast') options.checkContrast = false;
    else if (a === '--options') options = { ...options, ...JSON.parse(args.shift()) };
    else if (a === '--print-script') printScript = true;
    else if (a === '-h' || a === '--help') {
      console.log(`Usage: layout-audit.mjs [options]
  --snapshot <file.json|->   Audit a pre-collected JSON snapshot
  --cdp <ws://...>           Audit a live CDP WebSocket target
  --cdp-http <http://...>    Discover first page target from CDP HTTP /json endpoint and audit it
  --out <file.json>          Write JSON report to file in addition to stdout
  --touch                    Force 44x44px touch-target check regardless of viewport width
  --no-contrast              Disable WCAG contrast check
  --options <json>           Merge custom options JSON
  --print-script             Print the browser snapshot collector script`);
      process.exit(0);
    } else {
      console.error(`Unknown argument: ${a}`);
      process.exit(2);
    }
  }

  if (printScript) {
    console.log(collectLayoutSnapshotScript(options));
    process.exit(0);
  }

  let report;
  if (snapshotPath) {
    const raw = snapshotPath === '-' ? fs.readFileSync(0, 'utf8') : fs.readFileSync(snapshotPath, 'utf8');
    report = analyzeLayoutSnapshot(JSON.parse(raw), options);
  } else if (cdpWs || cdpHttp) {
    let wsUrl = cdpWs;
    if (!wsUrl && cdpHttp) {
      const resp = await fetch(`${cdpHttp.replace(/\/$/, '')}/json`);
      const targets = await resp.json();
      const pageTarget = targets.find((t) => t.type === 'page' && t.webSocketDebuggerUrl) || targets[0];
      if (!pageTarget?.webSocketDebuggerUrl) {
        throw new Error(`No inspectable CDP target found at ${cdpHttp}/json`);
      }
      wsUrl = pageTarget.webSocketDebuggerUrl;
    }
    report = await auditPageLayout((expr) => evaluateViaCdpWs(wsUrl, expr), options);
  } else {
    console.error('Specify --snapshot, --cdp, --cdp-http, or --print-script');
    process.exit(2);
  }

  const formatted = JSON.stringify(report, null, 2);
  if (outPath) {
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, formatted + '\n', 'utf8');
  }
  console.log(formatted);
  process.exit(report.ok ? 0 : 1);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch((err) => {
    console.error(err?.stack || String(err));
    process.exit(2);
  });
}
