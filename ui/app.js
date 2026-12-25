'use strict';
const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];
const assets = new Map(),
  selected = new Set(),
  historyById = new Map();
let current = null,
  visible = [],
  view = 'edit',
  filter = 'all',
  ascending = true,
  anchor = null;
let image = null,
  meta = null,
  preview = null,
  editing = null,
  serial = 0,
  revision = 0;
let timer,
  previewTimer,
  syncing = Promise.resolve(),
  busy = false,
  dropped = false,
  cancelled = false;
const names = ['左上', '左下', '右下', '右上'];
const filters = [
  ['all', 'stack', '全部照片', () => true],
  ['starred', 'star', '收藏', (a) => a.recipe?.starred],
  ['done', 'checked', '已矫正', (a) => a.recipe?.points.length === 4],
  ['todo', 'circle', '待矫正', (a) => a.recipe?.points.length !== 4],
];
const formatSize = (n) => (n > 1048576 ? (n / 1048576).toFixed(1) + ' MB' : Math.ceil(n / 1024) + ' KB');
const filename = (path) => path.split(/[\\/]/).pop();
const folder = (path) => path.slice(0, -filename(path).length - 1);
const esc = (str) =>
  String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
const errorText = (e) => e.message || String(e);
function notify(text, error = false, delay = 3400) {
  const el = $('#notice');
  clearTimeout(timer);
  el.textContent = text;
  el.hidden = !text;
  el.classList.toggle('error', error);
  timer = setTimeout(() => (el.hidden = true), delay);
}
function message(title, body, action = '知道了', cancel = false) {
  const el = $('#prompt');
  $('#prompt h2').textContent = title;
  $('#prompt .body').textContent = body;
  $('#prompt .dialog-actions [data-close]').hidden = !cancel;
  $('#accept').textContent = action;
  el.returnValue = '';
  el.showModal();
  return new Promise((resolve) => (el.onclose = () => resolve(el.returnValue === 'yes')));
}
$('#accept').onclick = () => $('#prompt').close('yes');
$$('[data-close]').forEach((b) => (b.onclick = () => b.closest('dialog').close()));
async function request(path, data) {
  const response = await fetch(
    path,
    data === undefined ? {} : { method: 'POST', body: JSON.stringify(data) },
  );
  if (!response.ok) throw new Error(await response.text());
  return response;
}
async function api(cmd, payload = {}) {
  return (await request('/api', { cmd, ...payload })).json();
}
async function bitmap(path, data) {
  const res = await request(path, data);
  return [await createImageBitmap(await res.blob()), JSON.parse(res.headers.get('x-photo'))];
}

function sidebar() {
  const all = [...assets.values()];
  const folders = new Map();
  for (const a of all) {
    const f = folder(a.path);
    folders.set(f, (folders.get(f) || 0) + 1);
  }
  function button(key, ico, text, count) {
    return (
      '<button data-key="' +
      esc(key) +
      '" class="' +
      (filter === key ? 'active' : '') +
      '" title="' +
      esc(folders.has(key) ? key : text) +
      '">' +
      icon(ico) +
      '<span>' +
      esc(text) +
      '</span><small>' +
      count +
      '</small></button>'
    );
  }
  $('#filters').innerHTML = filters
    .map(([key, ico, text, fn]) => button(key, ico, text, all.filter(fn).length))
    .join('');
  $('#folders').innerHTML = [...folders].map(([f, n]) => button(f, 'folder', filename(f) || f, n)).join('');
}
function status(a) {
  if (a.warning) return '<span title="' + esc(a.warning) + '" class="bad">' + icon('alert') + '</span>';
  const r = a.recipe;
  return (
    (r?.starred ? '<span class="onstar">' + icon('star') + '</span>' : '') +
    (r?.points.length === 4
      ? '<span class="done" title="已矫正">' + icon('checked') + '</span>'
      : r?.points.length
        ? '<span class="partial" title="标记中">' + icon('quad') + '</span>'
        : '')
  );
}
function tile(a) {
  return (
    '<div class="tile" data-id="' +
    a.id +
    '" title="' +
    esc(a.path) +
    '"><div class="picture">' +
    '<img loading="lazy" decoding="async" src="/thumb/' +
    a.id +
    '" alt=""></div>' +
    '<input type="checkbox" aria-label="选中 ' +
    esc(filename(a.path)) +
    '"><div class="caption"><span>' +
    esc(filename(a.path)) +
    '</span>' +
    status(a) +
    '</div></div>'
  );
}
function filterItems() {
  const query = $('#query').value.trim().toLowerCase();
  const rule = filters.find((f) => f[0] === filter);
  const matches = rule?.[3] || ((a) => folder(a.path) === filter);
  const collator = new Intl.Collator('zh-CN', { numeric: true, sensitivity: 'base' });
  visible = [...assets.values()]
    .filter((a) => matches(a) && filename(a.path).toLowerCase().includes(query))
    .sort((a, b) => (ascending ? 1 : -1) * collator.compare(filename(a.path), filename(b.path)))
    .map((a) => a.id);
  $('#collection').textContent = rule?.[2] || filename(filter) || filter;
  $('#total').textContent = $('#filmCount').textContent = visible.length + ' 张';
}
function showTiles() {
  const panel = view === 'grid' ? $('#grid') : $('#strip');
  (view === 'grid' ? $('#strip') : $('#grid')).replaceChildren();
  panel.innerHTML = visible.length
    ? visible.map((id) => tile(assets.get(id))).join('')
    : '<div class="noresults">没有符合条件的照片</div>';
  updateSelection(true);
}
function updateSelection(scroll = false) {
  const index = visible.indexOf(current);
  $('#position').textContent = index + 1 + ' / ' + visible.length;
  $('#prev').disabled = index <= 0;
  $('#next').disabled = index < 0 || index === visible.length - 1;
  $$('.tile').forEach((t) => {
    const id = +t.dataset.id,
      check = selected.has(id);
    t.classList.toggle('selected', check);
    t.classList.toggle('current', id === current);
    t.querySelector('input').checked = check;
  });
  $$('.selection').forEach((el) => {
    el.innerHTML =
      '<span>已选 ' +
      selected.size +
      ' 张</span><button data-select="all">全选</button><button data-select="none" ' +
      (selected.size ? '' : 'disabled') +
      '>取消选择</button>';
  });
  $('#exportCount').textContent = selected.size || '';
  $('#sync').disabled = !preview || ![...selected].some((id) => id !== current);
  $('#sync').title = '将本图四个角的位置按比例应用到勾选的其他照片';
  if (scroll && view === 'edit') $('.tile.current')?.scrollIntoView({ inline: 'nearest', block: 'nearest' });
}
function selectRange(id, range) {
  if (range && visible.includes(anchor)) {
    const a = visible.indexOf(id),
      b = visible.indexOf(anchor);
    visible.slice(Math.min(a, b), Math.max(a, b) + 1).forEach((i) => selected.add(i));
  } else {
    selected.has(id) ? selected.delete(id) : selected.add(id);
    anchor = id;
  }
  updateSelection();
}
function selectAll(all = true) {
  selected.clear();
  anchor = null;
  if (all) visible.forEach((id) => selected.add(id));
  updateSelection();
}
function rebuild(reset = false) {
  if (reset) {
    selected.clear();
    anchor = null;
  }
  filterItems();
  sidebar();
  showTiles();
}
function gridView() {
  document.body.dataset.view = view = 'grid';
  rebuild();
}
function step(offset) {
  const id = visible[visible.indexOf(current) + offset];
  if (id !== undefined) openImage(id);
}
$('#libraryTab').onclick = gridView;
$('#editTab').onclick = () =>
  openImage(visible.find((id) => selected.has(id)) ?? (visible.includes(current) ? current : visible[0]));
$('#prev').onclick = () => step(-1);
$('#next').onclick = () => step(1);
$('#query').oninput = () => rebuild(true);
$('#sort').onclick = () => {
  ascending = !ascending;
  $('#sort').lastChild.textContent = ascending ? '升序' : '降序';
  rebuild();
};
$('#tileSize').oninput = (e) => $('#grid').style.setProperty('--tile', e.target.value + 'px');
$('#sidebar').onclick = (e) => {
  const b = e.target.closest('[data-key]');
  if (!b) return;
  filter = b.dataset.key;
  $('#query').value = '';
  selectAll(false);
  gridView();
};
document.addEventListener(
  'error',
  (e) => {
    if (e.target.matches?.('.picture img')) e.target.parentElement.innerHTML = icon('alert');
  },
  true,
);
document.onclick = (e) => {
  if (!e.target.closest('#menuBtn')) $('#menu').hidden = true;
  const select = e.target.closest('[data-select]');
  if (select) return selectAll(select.dataset.select === 'all');
  const t = e.target.closest('.tile');
  if (!t) return;
  const id = +t.dataset.id;
  if (e.ctrlKey || e.shiftKey || e.target.tagName === 'INPUT') return selectRange(id, e.shiftKey);
  if (view === 'edit') openImage(id);
  else {
    if (!selected.has(id)) selected.clear();
    selected.add(id);
    anchor = id;
    updateSelection();
  }
};
$('#grid').ondblclick = (e) => {
  const t = e.target.closest('.tile');
  if (t && e.target.tagName !== 'INPUT') {
    if (selected.size === 1) selected.clear();
    openImage(+t.dataset.id);
  }
};
$('#strip').onwheel = (e) => {
  if (e.deltaY) {
    e.preventDefault();
    $('#strip').scrollLeft += e.deltaY;
  }
};
$('#menuBtn').onclick = () => ($('#menu').hidden = !$('#menu').hidden);
$$('.recursive').forEach(
  (el) => (el.onchange = () => $$('.recursive').forEach((c) => (c.checked = el.checked))),
);
$$('[data-import]').forEach((el) => (el.onclick = () => importPhotos(el.dataset.import)));

async function importPhotos(mode) {
  if (busy) {
    if (mode === 'pending') dropped = true;
    return;
  }
  busy = true;
  try {
    if (!(await saved([...historyById.keys()]))) return;
    const data = await api('import', { mode, recursive: $('.recursive').checked });
    if (!data) return;
    if (!data.items.length) return notify('没有找到可导入的图片', true);
    ++serial;
    resetPreview();
    for (const item of data.items) {
      historyById.delete(item.id);
      assets.set(item.id, item);
    }
    document.body.classList.remove('empty');
    filter = 'all';
    $('#query').value = '';
    selected.clear();
    anchor = null;
    current = data.items[0].id;
    if (data.items.length === 1) {
      rebuild();
      await openImage(current);
    } else gridView();
    if (data.skipped) notify('有 ' + data.skipped + ' 个项目无法读取', true);
  } catch (e) {
    notify(errorText(e), true);
  } finally {
    endBusy();
  }
}
function endBusy() {
  busy = false;
  if (dropped && !$('dialog[open]')) {
    dropped = false;
    importPhotos('pending');
  }
}
window.receiveDrop = () => {
  document.body.classList.remove('dragging');
  if ($('dialog[open]')) dropped = true;
  else importPhotos('pending');
};
document.addEventListener(
  'close',
  () => {
    if (!busy && dropped) endBusy();
  },
  true,
);

const canvas = $('#canvas'),
  ctx = canvas.getContext('2d');
let showResult = false,
  guides = true,
  scale = 1,
  panX = 0,
  panY = 0,
  drag = null,
  space = false,
  focus = -1;
let display = {};
const canEdit = () => image && editing && !meta.readonly;
const clamp = (n, a, b) => Math.max(a, Math.min(n, b));
function fit() {
  scale = 1;
  panX = panY = 0;
  draw();
}
function draw() {
  const width = canvas.clientWidth,
    height = canvas.clientHeight,
    dpr = window.devicePixelRatio;
  if (!width || !height) return;
  const cw = Math.round(width * dpr),
    ch = Math.round(height * dpr);
  if (canvas.width !== cw || canvas.height !== ch) {
    canvas.width = cw;
    canvas.height = ch;
  }
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, width, height);
  if (!image) return;
  const img = showResult && preview ? preview : image;
  const w = img.width,
    h = img.height;
  const ratio = Math.min((width - 64) / w, (height - 68) / h) * scale;
  const sw = w * ratio,
    sh = h * ratio;
  panX = clamp(panX, -sw / 2 - width / 2 + 55, sw / 2 + width / 2 - 55);
  panY = clamp(panY, -sh / 2 - height / 2 + 55, sh / 2 + height / 2 - 55);
  const x = (width - sw) / 2 + panX,
    y = (height - sh) / 2 + panY;
  display = { x, y, w: sw, h: sh };
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(img, x, y, sw, sh);
  $('#zoom').textContent = Math.round((sw / (showResult ? meta.outWidth : meta.w)) * 100) + '%';
  $('#fit').classList.toggle('active', scale === 1 && !panX && !panY);
  if (showResult) return;
  const points = editing.points.map(screenPoint);
  if (!points.length) return;
  const line = new Path2D();
  line.moveTo(points[0].x, points[0].y);
  points.slice(1).forEach((p) => line.lineTo(p.x, p.y));
  if (points.length === 4) {
    line.closePath();
    const mask = new Path2D(line);
    mask.rect(x, y, sw, sh);
    ctx.fillStyle = 'rgba(4,10,14,.56)';
    ctx.fill(mask, 'evenodd');
    if (guides) {
      ctx.beginPath();
      for (let i = 0; i < 2; i++)
        for (let j = 1; j < 3; j++) {
          const lerp = (a, b) => [a.x + ((b.x - a.x) * j) / 3, a.y + ((b.y - a.y) * j) / 3];
          ctx.moveTo(...lerp(points[i], points[i + 1]));
          ctx.lineTo(...lerp(points[(i + 3) % 4], points[(i + 2) % 4]));
        }
      ctx.lineWidth = 1;
      ctx.strokeStyle = '#ffffff99';
      ctx.stroke();
    }
  }
  ctx.strokeStyle = '#0c2828af';
  ctx.lineWidth = 3.5;
  ctx.stroke(line);
  ctx.strokeStyle = '#7bfbd4';
  ctx.lineWidth = 1.7;
  ctx.stroke(line);
  points.forEach((p, i) => {
    ctx.beginPath();
    ctx.arc(p.x, p.y, i === focus ? 8 : 6, 0, Math.PI * 2);
    ctx.fillStyle = i === focus ? '#88ffdb' : '#f5fff9';
    ctx.fill();
    ctx.lineWidth = 2;
    ctx.strokeStyle = '#153b32';
    ctx.stroke();
    const dx = i < 2 ? -17 : 17,
      dy = i === 0 || i === 3 ? -17 : 17;
    const bx = clamp(p.x + dx, 12, width - 12),
      by = clamp(p.y + dy, 12, height - 12);
    ctx.beginPath();
    ctx.arc(bx, by, 10, 0, Math.PI * 2);
    ctx.fillStyle = '#11332eed';
    ctx.fill();
    ctx.fillStyle = '#94ffdf';
    ctx.font = 'bold 12px Segoe UI';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(i + 1, bx, by);
  });
}
function screenPoint(p) {
  return {
    x: display.x + (p.x / Math.max(1, meta.w - 1)) * display.w,
    y: display.y + (p.y / Math.max(1, meta.h - 1)) * display.h,
  };
}
function sourcePoint(e) {
  const u = clamp((e.offsetX - display.x) / display.w, 0, 1),
    v = clamp((e.offsetY - display.y) / display.h, 0, 1);
  return { x: Math.round(u * (meta.w - 1)), y: Math.round(v * (meta.h - 1)) };
}
function hit(e) {
  return editing.points.map(screenPoint).findIndex((p) => Math.hypot(e.offsetX - p.x, e.offsetY - p.y) < 13);
}
function zoomTo(value, x = canvas.clientWidth / 2, y = canvas.clientHeight / 2) {
  if (!image) return;
  const next = clamp(value, 0.3, 32),
    m = next / scale;
  panX = panX * m + (x - canvas.clientWidth / 2) * (1 - m);
  panY = panY * m + (y - canvas.clientHeight / 2) * (1 - m);
  scale = next;
  draw();
}
canvas.onwheel = (e) => {
  e.preventDefault();
  zoomTo(scale * Math.exp(-e.deltaY * 0.0015), e.offsetX, e.offsetY);
};
canvas.onpointerdown = (e) => {
  if (!image || drag) return;
  const index = hit(e);
  if (space || e.button === 1 || showResult || !canEdit() || (index < 0 && editing.points.length === 4)) {
    drag = { pan: true, x: e.clientX - panX, y: e.clientY - panY };
  } else if (e.button === 0) {
    if (
      index < 0 &&
      (e.offsetX < display.x - 1 ||
        e.offsetX > display.x + display.w + 1 ||
        e.offsetY < display.y - 1 ||
        e.offsetY > display.y + display.h + 1)
    )
      return;
    focus = index < 0 ? editing.points.length : index;
    drag = { index: focus, before: structuredClone(editing.points) };
    if (index < 0) editing.points.push(sourcePoint(e));
    pointPanel();
    draw();
  }
  if (drag) canvas.setPointerCapture(e.pointerId);
};
canvas.onpointermove = (e) => {
  if (!image) return;
  if (drag?.pan) {
    panX = e.clientX - drag.x;
    panY = e.clientY - drag.y;
    draw();
  } else if (drag) {
    editing.points[drag.index] = sourcePoint(e);
    pointPanel();
    draw();
  }
  canvas.style.cursor = drag?.pan
    ? 'grabbing'
    : space || showResult || !canEdit()
      ? 'grab'
      : hit(e) >= 0
        ? 'move'
        : editing.points.length < 4
          ? 'crosshair'
          : 'grab';
};
canvas.onlostpointercapture = () => {
  const op = drag;
  drag = null;
  if (op && !op.pan) commit(op.before);
};
canvas.oncontextmenu = (e) => e.preventDefault();
new ResizeObserver(draw).observe(canvas);
$('#fit').onclick = fit;
$('#zoomIn').onclick = () => zoomTo(scale * 1.25);
$('#zoomOut').onclick = () => zoomTo(scale / 1.25);
$('#zoom').onclick = () => image && zoomTo((scale * (showResult ? meta.outWidth : meta.w)) / display.w);
$('#guides').classList.add('active');
$('#guides').onclick = () => {
  $('#guides').classList.toggle('active', (guides = !guides));
  draw();
};
function compare(value) {
  showResult = !!(preview && value);
  $('#previewTag').hidden = !showResult;
  $('#compare').classList.toggle('active', showResult);
  $('#compare').lastChild.textContent = showResult ? '返回原图' : '预览';
  fit();
}
$('#compare').onclick = $('#mini').onclick = () => compare(!showResult);

function valid(points) {
  if (points.length !== 4) return true;
  return points.every((a, i) => {
    const b = points[(i + 1) % 4],
      c = points[(i + 2) % 4];
    return (
      (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) < -1e-6 && Math.hypot(b.x - a.x, b.y - a.y) >= 1
    );
  });
}
function commit(before, record = true) {
  if (!valid(editing.points)) {
    editing.points = before;
    notify('请从左上开始，按左上 → 左下 → 右下 → 右上标记，四边不可交叉。', true);
  }
  if (JSON.stringify(before) !== JSON.stringify(editing.points)) {
    if (record) {
      editing.undo.push(before);
      if (editing.undo.length > 100) editing.undo.shift();
      editing.redo = [];
    }
    save();
    refreshPreview();
  }
  pointPanel();
  draw();
}
function replacePoints(points, record = true) {
  if (!canEdit() || drag) return;
  const before = editing.points;
  editing.points = points;
  focus = -1;
  commit(before, record);
}
function undo(redo = false) {
  if (!canEdit() || drag) return;
  const from = redo ? editing.redo : editing.undo;
  if (!from.length) return;
  (redo ? editing.undo : editing.redo).push(editing.points);
  replacePoints(from.pop(), false);
}
$('#undo').onclick = () => undo();
$('#redo').onclick = () => undo(true);
$('#reset').onclick = () => replacePoints([]);
$('#entire').onclick = () =>
  replacePoints([
    { x: 0, y: 0 },
    { x: 0, y: meta.h - 1 },
    { x: meta.w - 1, y: meta.h - 1 },
    { x: meta.w - 1, y: 0 },
  ]);
$('#star').onclick = () => {
  if (!canEdit()) return;
  editing.starred = !editing.starred;
  pointPanel();
  save();
};
$('#pointList').innerHTML = names
  .map(
    (name, i) =>
      '<div class="point"><button><i>' +
      (i + 1) +
      '</i>' +
      name +
      '</button>' +
      ['x', 'y']
        .map(
          (axis) =>
            '<label>' +
            axis.toUpperCase() +
            '<input type="number" min="0" step="1" aria-label="' +
            name +
            axis +
            '"></label>',
        )
        .join('') +
      '</div>',
  )
  .join('');
$$('.point').forEach((row, i) => {
  row.querySelector('button').onclick = () => {
    focus = i;
    draw();
    pointPanel();
  };
  [...row.querySelectorAll('input')].forEach((el, j) => {
    el.onchange = () => {
      if (!canEdit() || !editing.points[i]) return;
      if (!el.value) {
        pointPanel();
        return;
      }
      const points = structuredClone(editing.points);
      points[i][j ? 'y' : 'x'] = clamp(Math.round(+el.value), 0, (j ? meta.h : meta.w) - 1);
      focus = i;
      replacePoints(points);
    };
    el.onkeydown = (e) => {
      if (e.key === 'Enter') el.blur();
    };
  });
});
function pointPanel() {
  const points = editing?.points || [],
    n = points.length;
  $('#step').textContent = n === 4 ? '拖动角点微调' : '点击' + names[n] + '角';
  $('#stepCount').textContent = n + ' / 4';
  $$('.point').forEach((row, i) => {
    row.classList.toggle('set', !!points[i]);
    row.classList.toggle('current', focus === i || (i === n && focus < 0));
    row.querySelector('button').disabled = !points[i];
    [...row.querySelectorAll('input')].forEach((el, j) => {
      el.disabled = !points[i] || !canEdit();
      el.value = points[i] ? Math.round(points[i][j ? 'y' : 'x']) : '';
      el.max = meta ? (j ? meta.h : meta.w) - 1 : 0;
      el.placeholder = '—';
    });
  });
  $('#star').classList.toggle('on', !!editing?.starred);
  $('#star').disabled = $('#entire').disabled = !canEdit();
  $('#reset').disabled = !canEdit() || !n;
  $('#undo').disabled = !canEdit() || !editing.undo.length;
  $('#redo').disabled = !canEdit() || !editing.redo.length;
}
function updateSave() {
  const el = $('#saveStatus');
  el.classList.toggle('bad', !!editing?.error);
  el.title = editing?.error || '标记自动保存在原图旁的 .photocut.json 中';
  el.innerHTML = !editing
    ? ''
    : meta.readonly
      ? '只读'
      : editing.error
        ? '保存失败 · 处理'
        : editing.dirty
          ? '保存中…'
          : assets.get(current).recipe
            ? icon('check') + ' 已保存'
            : '自动保存';
}
$('#saveStatus').onclick = async () => {
  if (!editing?.error) return;
  const id = current;
  const ok = await message(
    '标记未保存',
    editing.error +
      '\n\n修复写入权限后可按 Ctrl + S 重试。重新载入将放弃本图未保存的修改，读取磁盘上的标记。',
    '重新载入',
    true,
  );
  if (ok) {
    await syncing;
    assets.set(id, await api('reload', { id }));
    historyById.delete(id);
    sidebar();
    showTiles();
    await openImage(id);
  }
};
function save() {
  const id = current,
    state = editing,
    version = ++state.version;
  const payload = { id, points: structuredClone(state.points), starred: state.starred };
  state.dirty = true;
  state.error = '';
  updateSave();
  syncing = syncing.then(async () => {
    try {
      const item = await api('save', payload);
      assets.set(id, item);
      if (state.version === version) {
        state.dirty = false;
        state.error = '';
      }
      sidebar();
      const caption = $('.tile[data-id="' + id + '"] .caption');
      if (caption) caption.innerHTML = '<span>' + esc(filename(item.path)) + '</span>' + status(item);
      if (view === 'grid') rebuild();
    } catch (e) {
      state.error = errorText(e);
      notify('标记未保存 · ' + state.error, true, 6500);
    }
    if (id === current) updateSave();
  });
}
function resetPreview() {
  clearTimeout(previewTimer);
  revision++;
  preview?.close();
  preview = null;
  $('#mini canvas').hidden = true;
  $('#mini span').hidden = false;
  $('#mini span').textContent = '标记四个角后生成预览';
  $('#outSize').textContent = '';
  $('#mini').disabled = $('#compare').disabled = $('#sync').disabled = true;
  if (showResult) compare(false);
}
function refreshPreview() {
  resetPreview();
  if (!canEdit() || editing.points.length !== 4) return;
  const stamp = revision,
    id = current,
    points = structuredClone(editing.points);
  $('#mini span').textContent = '正在矫正…';
  previewTimer = setTimeout(async () => {
    try {
      const [result, [w, h]] = await bitmap('/preview/' + id, points);
      if (stamp !== revision) {
        result.close();
        return;
      }
      preview = result;
      meta.outWidth = w;
      const mini = $('#mini canvas');
      mini.width = result.width;
      mini.height = result.height;
      mini.getContext('2d').drawImage(result, 0, 0);
      mini.hidden = false;
      $('#mini span').hidden = true;
      $('#outSize').textContent = w + ' × ' + h;
      $('#mini').disabled = $('#compare').disabled = false;
      $('#sync').disabled = ![...selected].some((i) => i !== id);
    } catch (e) {
      if (stamp === revision) $('#mini span').textContent = errorText(e);
    }
  }, 110);
}
async function openImage(id) {
  if (id == null) return notify('请先选择有照片的集合');
  if (drag) return;
  const token = ++serial;
  const change = view !== 'edit';
  document.body.dataset.view = view = 'edit';
  current = id;
  if (change) showTiles();
  else updateSelection(true);
  const item = assets.get(id),
    name = filename(item.path);
  $('#filename').textContent = name;
  $('#filename').title = item.path;
  image?.close();
  image = meta = editing = null;
  focus = -1;
  resetPreview();
  updateSave();
  pointPanel();
  draw();
  $('#loadMsg').textContent = '正在读取原图…';
  $('#readOnly').hidden = true;
  $('#info').textContent = '';
  try {
    const [bmp, [w, h, bytes, readonly]] = await bitmap('/image/' + id);
    if (token !== serial) {
      bmp.close();
      return;
    }
    image = bmp;
    meta = { w, h, readonly };
    if (readonly) {
      item.warning = item.warning || '原图与标记不匹配';
      $('#readOnly').hidden = false;
      $('#readOnly').textContent = item.warning + ' · 只读';
    }
    if (!historyById.has(id) || readonly) {
      historyById.set(id, {
        points: readonly ? [] : structuredClone(item.recipe?.points || []),
        starred: !!item.recipe?.starred,
        undo: [],
        redo: [],
        version: 0,
      });
    }
    editing = historyById.get(id);
    $('#loadMsg').textContent = '';
    $('#info').innerHTML =
      '<div class="row">原图尺寸<span>' +
      w +
      ' × ' +
      h +
      ' px</span></div><div class="row">文件信息<span>' +
      esc(name.split('.').pop().toUpperCase()) +
      '　' +
      formatSize(bytes) +
      '</span></div>';
    updateSave();
    pointPanel();
    fit();
    refreshPreview();
  } catch (e) {
    if (token === serial) $('#loadMsg').textContent = errorText(e);
  }
}

async function saved(ids) {
  await syncing;
  if (ids.some((id) => historyById.get(id)?.dirty)) {
    const failed = ids.filter((id) => historyById.get(id)?.dirty).map((id) => filename(assets.get(id).path));
    await message(
      '存在未保存的照片',
      failed.join('、') +
        '\n请检查原图目录的写入权限和标记文件。返回对应照片后按 Ctrl + S 重试，或点击「保存失败 · 处理」。',
    );
    return false;
  }
  return true;
}
const orderedSelection = () =>
  [...selected].sort((a, b) =>
    assets.get(a).path.localeCompare(assets.get(b).path, 'zh-CN', { numeric: true }),
  );
function targets() {
  switch ($('#scope').value) {
    case 'selected':
      return orderedSelection();
    case 'all':
      return visible.slice();
    case 'done':
      return visible.filter((id) => assets.get(id).recipe?.points.length === 4);
    default:
      return [current];
  }
}
function summary() {
  const list = targets(),
    counts = [0, 0, 0];
  for (const id of list) {
    const item = assets.get(id),
      n = item.recipe?.points.length || 0;
    counts[item.warning ? 2 : n === 4 ? 0 : n ? 2 : 1]++;
  }
  $('#jpeg').hidden = $('#format').value !== 'jpg';
  $('#numBox').hidden = $('#naming').value !== 'number';
  $('#number').disabled = $('#numBox').hidden;
  $('#confirmExport').disabled = !counts[0] && !counts[1];
  $('#summary').textContent =
    '矫正 ' +
    counts[0] +
    ' 张 · 原图转格式 ' +
    counts[1] +
    ' 张' +
    (counts[2] ? ' · 跳过 ' + counts[2] + ' 张未完成或异常照片' : '') +
    '\n已存在的文件会自动加序号，原图保持不变。';
}
let outputFolder = null;
$('#destination').onclick = async () => {
  const path = await api('folder');
  if (path) {
    outputFolder = path;
    $('#destination span').textContent = path;
    $('#destination').title = path;
  }
};
$('#same').onclick = () => {
  outputFolder = null;
  $('#destination span').textContent = '与原图相同';
  $('#destination').title = '';
};
$('#quality').oninput = (e) => ($('#level').textContent = e.target.value);
$('#exportForm').onchange = summary;
$('#exportBtn').onclick = async () => {
  if (!assets.size || busy || drag) return;
  await syncing;
  const choices = [];
  if (selected.size) choices.push(['selected', '所选照片', selected.size]);
  if (view === 'edit') choices.push(['current', '当前照片', 1]);
  if (visible.length) {
    choices.push(['all', '当前筛选', visible.length]);
    const n = visible.filter((id) => assets.get(id).recipe?.points.length === 4).length;
    if (n) choices.push(['done', '筛选中已矫正', n]);
  }
  if (!choices.length) return notify('没有可导出的照片');
  $('#scope').innerHTML = choices
    .map(([key, text, n]) => '<option value="' + key + '">' + text + '（' + n + ' 张）</option>')
    .join('');
  summary();
  $('#exportDialog').showModal();
};
$('#cancelJob').onclick = () => {
  cancelled = true;
  $('#cancelJob').disabled = true;
  $('#cancelJob').textContent = '正在停止…';
};
$('#progress').oncancel = (e) => {
  e.preventDefault();
  $('#cancelJob').click();
};
async function batch(title, ids, task) {
  busy = true;
  cancelled = false;
  const reports = [],
    success = [],
    dialog = $('#progress');
  $('#progress h2').textContent = title;
  $('#cancelJob').textContent = '停止';
  $('#cancelJob').disabled = false;
  const meter = $('progress');
  meter.max = ids.length;
  meter.value = 0;
  dialog.showModal();
  try {
    for (const [i, id] of ids.entries()) {
      if (cancelled) break;
      const name = filename(assets.get(id).path);
      $('#progress p').textContent = i + 1 + ' / ' + ids.length + '　' + name;
      try {
        success.push(await task(id, success.length));
      } catch (e) {
        reports.push(name + ' · ' + errorText(e));
      }
      meter.value = i + 1;
    }
  } finally {
    dialog.close();
    endBusy();
  }
  const stats =
    (cancelled ? '已停止 · ' : '') +
    '成功 ' +
    success.length +
    ' 张' +
    (reports.length ? ' · 失败 ' + reports.length + ' 张' : '');
  if (reports.length) await message(title + '结果', stats + '\n\n' + reports.join('\n'));
  else
    notify(
      title +
        ' · ' +
        stats +
        (typeof success[0] === 'string' ? '\n' + success[0] + (success.length > 1 ? ' 等' : '') : ''),
      false,
      4800,
    );
  return success.length;
}
$('#exportForm').onsubmit = async (e) => {
  e.preventDefault();
  $('#exportDialog').close();
  const ids = targets().filter((id) => {
    const a = assets.get(id),
      n = a.recipe?.points.length || 0;
    return !a.warning && (n === 0 || n === 4);
  });
  if (!(await saved(ids))) return;
  const format = $('#format').value,
    quality = +$('#quality').value;
  const start = $('#naming').value === 'number' ? +$('#number').value : null;
  const count = await batch('导出照片', ids, (id, i) =>
    api('export', {
      id,
      original_dir: !outputFolder,
      options: {
        format,
        quality,
        number: start == null ? null : start + i,
      },
    }),
  );
  if (start != null) $('#number').value = start + count;
};
$('#sync').onclick = async () => {
  if (!preview || busy) return;
  const from = current,
    ids = orderedSelection().filter((id) => id !== from);
  if (!ids.length || !(await saved([from, ...ids]))) return;
  const marked = ids.filter((id) => assets.get(id).recipe?.points.length).length;
  const ok = await message(
    '同步四角标记',
    '按宽高比例将当前标记应用到 ' +
      ids.length +
      ' 张照片。' +
      (marked ? '其中 ' + marked + ' 张已有标记，将被替换。' : '') +
      '\n目标照片的收藏状态保持不变。',
    '同步标记',
    true,
  );
  if (!ok) return;
  await batch('同步标记', ids, async (id) => {
    const updated = await api('copy', { id, from });
    assets.set(id, updated);
    historyById.delete(id);
  });
  sidebar();
  showTiles();
};
$('#keys').onclick = () =>
  message(
    '快捷键与操作',
    [
      'Ctrl + O　　　  导入照片',
      'Ctrl + A　　　  全选当前筛选结果',
      'Ctrl / Shift + 单击　 多选 / 连选',
      '双击缩略图　　 进入矫正',
      '← / →　　　　 上一张 / 下一张',
      'F　　　　　　  收藏或取消收藏',
      'G / P　　　　   三分线 / 矫正预览',
      '滚轮　　　　　 缩放画面',
      '空格 + 拖动　　 平移画面',
      '0 / 1　　　　　 适应窗口 / 实际大小',
      'Ctrl + Z / Y　　 撤销 / 重做',
      'Ctrl + S　　　   保存标记',
      'Ctrl + E　　　   导出照片',
      'Esc　　　　　  退出预览或返回资源库',
    ].join('\n'),
  );
window.onkeydown = (e) => {
  if ($('dialog[open]') || e.target.matches('input,select') || busy || drag) return;
  const key = e.key.toLowerCase();
  if (e.ctrlKey) {
    const actions = {
      o: () => importPhotos('files'),
      e: () => $('#exportBtn').click(),
      s: () => canEdit() && view === 'edit' && save(),
      a: () => selectAll(),
      z: () => view === 'edit' && undo(e.shiftKey),
      y: () => view === 'edit' && undo(true),
    };
    if (actions[key]) {
      e.preventDefault();
      actions[key]();
    }
    return;
  }
  if (key === '?') return $('#keys').click();
  if (view === 'grid') {
    if (key === 'enter' && selected.size) openImage(selected.values().next().value);
    if (key === 'escape') selectAll(false);
    return;
  }
  if (!assets.size) return;
  const actions = {
    arrowleft: () => step(-1),
    arrowright: () => step(1),
    escape: () => (showResult ? compare(false) : gridView()),
    p: () => $('#compare').click(),
    g: () => $('#guides').click(),
    f: () => $('#star').click(),
    0: fit,
    1: () => $('#zoom').click(),
    ' ': () => (space = true),
  };
  if (actions[key]) {
    e.preventDefault();
    if (!e.repeat || key.startsWith('arrow')) actions[key]();
  }
};
window.onkeyup = (e) => {
  if (e.key === ' ') space = false;
};
window.onblur = () => (space = false);
window.closeStudio = async () => {
  if (busy && $('#progress').open) {
    $('#cancelJob').click();
    return;
  }
  if ($('#prompt').open) {
    $('#prompt').close();
    return;
  }
  await syncing;
  const dirty = [...historyById.values()].filter((s) => s.dirty).length;
  if (
    !dirty ||
    (await message('标记未保存', dirty + ' 张照片保存失败。退出将丢失这些修改。', '放弃并退出', true))
  )
    window.ipc.postMessage('close');
};
window.onunhandledrejection = (e) => notify(errorText(e.reason), true);
importPhotos('pending');
