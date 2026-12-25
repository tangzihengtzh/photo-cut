// Line icons use a common 24 px optical grid.
const paths = {
  grid: 'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  crop: 'M6 2v14a2 2 0 0 0 2 2h14M2 6h14a2 2 0 0 1 2 2v14M10 14l4-4',
  corners: 'M8 3H3v5m13-5h5v5M3 16v5h5m8 0h5v-5M9 9h6v6H9z',
  quad: 'M4 8v9m3 3h9m3-3-2-10M7 5l7-1M2 3h4v4H2zM14 2h4v4h-4zM2 17h4v4H2zM17 17h4v4h-4z',
  import: 'M12 3v12m-5-5 5 5 5-5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4',
  export: 'M12 15V3M7 8l5-5 5 5M4 15v4a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-4',
  photo:
    'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2Zm-2 14 5-5 3 3 4-4 6 6M9 8a1 1 0 1 1-2 0 1 1 0 1 1 2 0',
  stack: 'M3 7h14v14H3zM7 3h14v14M3 17l4-4 3 3 3-3 4 4M7 10h.1',
  folder: 'M3 5a1 1 0 0 1 1-1h6l2 2h8a1 1 0 0 1 1 1v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM3 10h18',
  star: 'm12 2 3.1 6.4L22 9.5l-5 4.9 1.2 7-6.2-3.3-6.2 3.3 1.2-7-5-4.9 6.9-1.1Z',
  checked: 'M21 12a9 9 0 1 1-5-8M8 11l4 4 9-10',
  circle: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0',
  check: 'm4 12 5 5L20 6',
  down: 'm6 9 6 6 6-6',
  left: 'm15 6-6 6 6 6',
  right: 'm9 6 6 6-6 6',
  plus: 'M12 5v14M5 12h14',
  minus: 'M5 12h14',
  x: 'M6 6l12 12M18 6 6 18',
  undo: 'm8 4-5 5 5 5M3 9h11a6 6 0 0 1 0 12h-2',
  redo: 'm16 4 5 5-5 5m5-5H10a6 6 0 0 0 0 12h2',
  reset: 'M4 4v6h6m-6 0a8.5 8.5 0 1 1 .5 6',
  lines: 'M3 3h18v18H3zM3 9h18M3 15h18M9 3v18m6-18v18',
  eye: 'M2 12Q12-3 22 12 12 27 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  expand: 'M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5',
  copy: 'M9 9h12v12H9zM15 6V3H3v12h3',
  search: 'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6',
  keys: 'M2 5h20v14H2zM6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M9 15h6',
  film: 'M2 5h20v14H2zM7 5v14M17 5v14M2 10h5m-5 4h5m10-4h5m-5 4h5',
  sort: 'M3 6h10M3 11h7M3 16h4M17 4v16m-4-4 4 4 4-4',
  alert: 'M12 3 2 20h20ZM12 9v4m0 3h.1',
  disk: 'M3 3h14l4 4v14H3zM7 3v6h9V3M7 21v-7h10v7',
  trash: 'M3 6h18M9 6V3h6v3m-10 0 1 15h12l1-15m-9-6V10m4 5V10',
  panel: 'M3 4h18v16H3zM9 4v16',
};
function icon(name) {
  return '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="' + paths[name] + '"/></svg>';
}
document
  .querySelectorAll('[data-icon]')
  .forEach((el) => el.insertAdjacentHTML('afterbegin', icon(el.dataset.icon)));
