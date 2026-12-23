import assert from 'node:assert/strict';
import test from 'node:test';
import {
  analyzeLayoutSnapshot,
  contrastRatio,
  createAuditReportSession,
  parseCssColor,
  partitionViolations,
} from './layout-audit.mjs';

test('parseCssColor and contrastRatio compute WCAG 2.x ratios accurately', () => {
  assert.deepEqual(parseCssColor('#fff'), { r: 255, g: 255, b: 255, a: 1 });
  assert.deepEqual(parseCssColor('rgba(12, 11, 14, 0.5)'), { r: 12, g: 11, b: 14, a: 0.5 });
  assert.ok(contrastRatio('#ffffff', '#000000') > 20.9);
  assert.ok(contrastRatio('#49eeff', '#ffffff') < 2.0);
});

test('analyzeLayoutSnapshot catches all 9 breakage categories', () => {
  const snapshot = {
    viewport: { width: 360, height: 800 },
    document: { scrollWidth: 412, scrollHeight: 1200, clientWidth: 360 },
    elements: [
      {
        id: 1,
        parentId: 0,
        ancestorIds: [],
        tag: 'header',
        selector: 'header.topbar',
        classes: ['topbar'],
        visible: true,
        interactive: false,
        position: 'sticky',
        rect: { left: 0, top: 0, width: 360, height: 56, right: 360, bottom: 56 },
      },
      {
        id: 2,
        parentId: 10,
        ancestorIds: [10],
        tag: 'button',
        selector: 'button#a',
        classes: [],
        visible: true,
        interactive: true,
        isTextCheckTarget: true,
        rect: { left: 10, top: 100, width: 32, height: 32, right: 42, bottom: 132 },
        scrollWidth: 80,
        clientWidth: 32,
        scrollHeight: 32,
        clientHeight: 32,
        hasDirectText: true,
        text: 'Clipped label',
        color: 'rgb(200, 200, 200)',
        effectiveBgColor: 'rgb(255, 255, 255)',
        fontSize: 14,
        fontWeight: 400,
      },
      {
        id: 3,
        parentId: 10,
        ancestorIds: [10],
        tag: 'button',
        selector: 'button#b',
        classes: [],
        visible: true,
        interactive: true,
        rect: { left: 25, top: 110, width: 48, height: 48, right: 73, bottom: 158 },
      },
      {
        id: 4,
        parentId: 0,
        ancestorIds: [],
        tag: 'dialog',
        selector: 'dialog.modal',
        classes: ['modal'],
        visible: true,
        interactive: false,
        isOverlay: true,
        rect: { left: 20, top: 100, width: 400, height: 200, right: 420, bottom: 300 },
      },
      {
        id: 5,
        parentId: 0,
        ancestorIds: [],
        tag: 'svg',
        selector: 'svg.broken',
        classes: ['broken'],
        visible: true,
        interactive: false,
        rect: { left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0 },
      },
    ],
    activeElement: {
      id: 6,
      parentId: 10,
      ancestorIds: [10],
      tag: 'button',
      selector: 'button#occluded',
      classes: [],
      visible: true,
      interactive: true,
      rect: { left: 10, top: 20, width: 100, height: 44, right: 110, bottom: 64 },
    },
    fonts: [{ family: 'Orbitron', status: 'error' }],
    consoleErrors: ['boom'],
    pageErrors: ['uncaught'],
  };

  const report = analyzeLayoutSnapshot(snapshot);
  assert.equal(report.ok, false);
  for (const rule of [
    'horizontal-overflow',
    'element-overlap',
    'text-clipping',
    'off-viewport-overlay',
    'sticky-focus-occlusion',
    'touch-target-too-small',
    'empty-svg',
    'low-text-contrast',
    'font-load-error',
    'console-error',
    'page-error',
  ]) {
    assert.ok(report.summary.byRule[rule] >= 1, `expected violation for ${rule}`);
  }
});

test('partitionViolations and createAuditReportSession track allowlisted vs untracked violations', async () => {
  const allowlist = [
    { rule: 'low-border-contrast', selector: 'button.ghost', reason: 'pre-existing subtle divider border' },
  ];
  const violations = [
    { rule: 'low-border-contrast', selector: 'button.ghost', message: 'border 2.1:1' },
    { rule: 'horizontal-overflow', message: 'overflow 12px' },
  ];
  const { untracked, allowlisted } = partitionViolations(violations, allowlist, 'dashboard-360');
  assert.equal(allowlisted.length, 1);
  assert.equal(untracked.length, 1);
  assert.equal(untracked[0].rule, 'horizontal-overflow');

  const session = createAuditReportSession({ allowlist });
  const cleanSnapshot = {
    viewport: { width: 1280, height: 900 },
    document: { scrollWidth: 1280, scrollHeight: 900, clientWidth: 1280 },
    elements: [],
    fonts: [],
  };
  const entry = await session.check(cleanSnapshot, 'clean-1280');
  assert.equal(entry.ok, true);
  assert.equal(session.buildSummary().ok, true);
});

test('analyzeLayoutSnapshot handles modal layers, labeled checkboxes, line SVGs, and gradient text cleanly', () => {
  assert.deepEqual(parseCssColor('color(srgb 1 0.5 0 / 0.5)'), { r: 255, g: 127.5, b: 0, a: 0.5 });
  const snapshot = {
    viewport: { width: 412, height: 915 },
    document: { scrollWidth: 412, scrollHeight: 915, clientWidth: 412 },
    elements: [
      {
        id: 1,
        parentId: 0,
        ancestorIds: [],
        modalId: null,
        tag: 'button',
        selector: 'button#bg-btn',
        classes: [],
        visible: true,
        interactive: true,
        rect: { left: 10, top: 10, width: 100, height: 48, right: 110, bottom: 58 },
      },
      {
        id: 2,
        parentId: 20,
        ancestorIds: [20],
        modalId: 20,
        tag: 'button',
        selector: 'button#modal-btn',
        classes: [],
        visible: true,
        interactive: true,
        rect: { left: 10, top: 10, width: 100, height: 48, right: 110, bottom: 58 },
      },
      {
        id: 3,
        parentId: 30,
        ancestorIds: [30],
        modalId: 20,
        tag: 'input',
        selector: 'input#check',
        classes: [],
        visible: true,
        interactive: true,
        rect: { left: 20, top: 80, width: 24, height: 24, right: 44, bottom: 104 },
        touchRect: { left: 12, top: 70, width: 200, height: 48, right: 212, bottom: 118 },
      },
      {
        id: 4,
        parentId: 0,
        ancestorIds: [],
        modalId: null,
        tag: 'svg',
        selector: 'svg.tl-now',
        classes: ['tl-now'],
        visible: true,
        interactive: false,
        rect: { left: 100, top: 10, width: 2, height: 40, right: 102, bottom: 50 },
        svgBbox: { width: 0, height: 40 },
      },
      {
        id: 5,
        parentId: 0,
        ancestorIds: [],
        modalId: null,
        tag: 'span',
        selector: 'span.wordmark',
        classes: ['wordmark'],
        visible: true,
        interactive: false,
        bgClipText: true,
        hasDirectText: true,
        color: 'rgba(0, 0, 0, 0)',
        effectiveBgColor: 'rgb(12, 11, 14)',
        rect: { left: 10, top: 10, width: 60, height: 24, right: 70, bottom: 34 },
      },
      {
        id: 6,
        parentId: 0,
        ancestorIds: [],
        modalId: null,
        tag: 'section',
        selector: 'section#panel',
        classes: [],
        visible: true,
        interactive: true,
        isFormControl: false,
        borderWidth: 1,
        borderColor: 'rgb(56, 51, 63)',
        parentBgColor: 'rgb(12, 11, 14)',
        rect: { left: 0, top: 200, width: 412, height: 300, right: 412, bottom: 500 },
      },
      {
        id: 7,
        parentId: 0,
        ancestorIds: [],
        modalId: null,
        tag: 'img',
        selector: 'img.featured-icon',
        classes: ['featured-icon'],
        visible: true,
        interactive: false,
        imgLoading: 'lazy',
        imgComplete: false,
        naturalWidth: 0,
        rect: { left: 10, top: 1400, width: 40, height: 40, right: 50, bottom: 1440 },
      },
      {
        id: 8,
        parentId: 0,
        ancestorIds: [],
        modalId: null,
        tag: 'img',
        selector: 'img.featured-icon-decoding',
        classes: ['featured-icon'],
        visible: true,
        interactive: false,
        imgLoading: 'lazy',
        imgComplete: false,
        naturalWidth: 32,
        rect: { left: 10, top: 870, width: 40, height: 40, right: 50, bottom: 910 },
      },
    ],
    fonts: [],
  };
  const report = analyzeLayoutSnapshot(snapshot);
  assert.equal(report.ok, true, `expected zero violations, got: ${JSON.stringify(report.violations)}`);
});
