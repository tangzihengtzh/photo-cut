// Standalone DOM regression test. No desktop, browser, WebView, or display needed.
const { JSDOM } = require('jsdom');
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { test } = require('node:test');

const read = (name) => fs.readFileSync(path.join(__dirname, '../ui', name), 'utf8');
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

function harness(count) {
  const dom = new JSDOM(read('index.html'), {
    url: 'http://photocut.localhost/',
    runScripts: 'outside-only',
  });
  const w = dom.window;
  w.ResizeObserver = class {
    observe() {}
  };
  w.Path2D = class {
    moveTo() {}
    lineTo() {}
    closePath() {}
    rect() {}
  };
  w.HTMLElement.prototype.scrollIntoView = () => {};
  w.HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  w.HTMLDialogElement.prototype.close = function (result) {
    this.open = false;
    this.returnValue = result;
    this.dispatchEvent(new w.Event('close'));
  };
  w.HTMLCanvasElement.prototype.getContext = () => new Proxy({}, { get: () => () => {} });
  w.HTMLCanvasElement.prototype.setPointerCapture = () => {};
  Object.defineProperties(w.HTMLCanvasElement.prototype, {
    clientWidth: { get: () => 864 },
    clientHeight: { get: () => 668 },
  });
  w.createImageBitmap = async () => ({ width: 801, height: 601, close() {} });
  w.structuredClone = structuredClone;
  const calls = [];
  const items = Array.from({ length: count }, (_, i) => ({
    path: 'E:\\样图\\a & b ' + i + '.png',
    id: i,
    recipe: null,
    warning: null,
  }));
  w.fetch = async (url, opts) => {
    const data = opts.body && JSON.parse(opts.body);
    calls.push({ url, data });
    const result = () => {
      if (data.cmd === 'import') return { skipped: 0, items };
      if (data.cmd === 'save')
        return (items[data.id] = {
          ...items[data.id],
          recipe: { points: data.points, starred: data.starred },
        });
      if (data.cmd === 'export') return 'photo.jpg';
      throw Error(data.cmd);
    };
    return {
      ok: true,
      headers: { get: () => JSON.stringify([801, 601, 20000, false]) },
      blob: async () => ({}),
      json: async () => structuredClone(result()),
    };
  };
  w.eval(read('icons.js') + '\n' + read('app.js'));
  return { dom, w, calls, $: (s) => w.document.querySelector(s) };
}

test('open, mark, undo, redo, preview, star, switch, export', async (t) => {
  const { dom, w, calls, $ } = harness(3);
  t.after(() => dom.window.close());
  await wait(10);
  assert.equal(w.document.body.dataset.view, 'grid');
  assert.equal(w.document.querySelectorAll('#grid .tile').length, 3);
  $('#grid .tile').dispatchEvent(new w.MouseEvent('dblclick', { bubbles: true }));
  await wait(10);
  assert.equal(w.document.body.dataset.view, 'edit');
  const canvas = $('#canvas');
  for (const [x, y] of [
    [32, 34],
    [32, 634],
    [832, 634],
    [832, 34],
  ]) {
    canvas.onpointerdown({ button: 0, offsetX: x, offsetY: y });
    canvas.onlostpointercapture();
  }
  await wait(180);
  const saved = calls.filter((c) => c.data?.cmd === 'save');
  assert.equal(saved.length, 4);
  assert.deepEqual(saved[3].data.points, [
    { x: 0, y: 0 },
    { x: 0, y: 600 },
    { x: 800, y: 600 },
    { x: 800, y: 0 },
  ]);
  assert.equal($('#compare').disabled, false);
  $('#compare').click();
  assert.equal($('#previewTag').hidden, false);
  $('#undo').click();
  assert.equal($('#stepCount').textContent, '3 / 4');
  $('#redo').click();
  $('#star').click();
  await wait(20);
  assert.equal($('#stepCount').textContent, '4 / 4');
  $('#next').click();
  await wait(10);
  assert.equal($('#stepCount').textContent, '0 / 4');
  $('#prev').click();
  await wait(10);
  assert.equal($('#stepCount').textContent, '4 / 4');
  assert.equal($('#star').classList.contains('on'), true);
  $('#exportBtn').click();
  await wait(10);
  assert.equal($('#exportDialog').open, true);
  $('#confirmExport').click();
  await wait(20);
  assert.equal(calls.at(-1).data.cmd, 'export');
  assert.equal(calls.at(-1).data.id, 0);
});

test('drag a corner, reject invalid ordering, check file name filtering', async (t) => {
  const { dom, w, $, calls } = harness(1);
  t.after(() => dom.window.close());
  await wait(20);
  $('#entire').click();
  const canvas = $('#canvas');
  canvas.onpointerdown({ button: 0, offsetX: 32, offsetY: 34 });
  canvas.onpointermove({ offsetX: 72, offsetY: 44 });
  canvas.onlostpointercapture();
  await wait(10);
  assert.deepEqual(calls.at(-1).data.points[0], { x: 40, y: 10 });
  canvas.onpointerdown({ button: 0, offsetX: 72, offsetY: 44 });
  canvas.onpointermove({ offsetX: 800, offsetY: 610 });
  canvas.onlostpointercapture();
  assert.equal($('#notice').hidden, false);
  $('#libraryTab').click();
  $('#query').value = 'missing';
  $('#query').oninput();
  assert.equal(w.document.querySelectorAll('#grid .tile').length, 0);
});
