const TAURI = window.__TAURI__ || {};
const invoke = (TAURI.core && TAURI.core.invoke) ||
  (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke);
const listenApi = (TAURI.event && TAURI.event.listen) || null;
let eventsLive = false;
let bootErr = '';
let trayHidden = false;

const LABEL = { RUNNING: '运行中', WAITING_TOOL: '等工具', THINKING: '推理中', IDLE: '空闲', DONE: '已收工' };
const ORDER = { RUNNING: 0, WAITING_TOOL: 1, THINKING: 2, IDLE: 3, DONE: 4 };
const KIND = { desktop: '桌面版', cli: 'CLI' };

let data = null;
let filter = 'all';
let paused = false;

function esc(s) {
  return String(s == null ? '' : s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

// 体积 / 空闲：数值和单位之间不留空格（「266.6KB」「10分」「35秒」），表格列窄，省一点横向空间
function kb(b) {
  return b > 1048576 ? (b / 1048576).toFixed(1) + 'MB' : (b / 1024).toFixed(1) + 'KB';
}

function idleText(s) {
  if (s == null || s < 0) return '—';
  if (s < 60) return s + '秒';
  if (s < 3600) return Math.floor(s / 60) + '分';
  return (s / 3600).toFixed(1) + '小时';
}

let hintTimer = null;
let hintKind = null;
function showHint(html, ms, warn, kind) {
  const el = document.getElementById('hint');
  // 横幅插入/移除会改变上方内容高度，Chromium 的滚动锚定可能把页面顶走，这里保一次滚动位置
  const y = window.scrollY;
  el.innerHTML = html;
  el.className = 'hint' + (warn ? ' warn' : '');
  el.style.display = 'block';
  hintKind = kind || null;
  if (hintTimer) { clearTimeout(hintTimer); hintTimer = null; }
  if (ms) hintTimer = setTimeout(() => { el.style.display = 'none'; hintKind = null; }, ms);
  if (window.scrollY !== y) window.scrollTo(0, y);
}

function hideHint(kind) {
  const el = document.getElementById('hint');
  // 只清除指定类型的横幅，避免互相覆盖
  if (kind && hintKind && hintKind !== kind) return;
  const y = window.scrollY;
  el.style.display = 'none';
  hintKind = null;
  if (window.scrollY !== y) window.scrollTo(0, y);
}

/* ---------- 主题：浅色 / 深色 ---------- */

const THEME_KEY = 'dam.theme';
let theme = 'light';

function paintTheme(t) {
  theme = (t === 'dark') ? 'dark' : 'light';
  document.documentElement.classList.toggle('dark', theme === 'dark');
  // 图标显示的是「点一下会切到哪」：浅色下显示月亮，深色下显示太阳
  const btn = document.getElementById('theme-toggle');
  if (btn) btn.title = theme === 'dark' ? '切换到浅色' : '切换到深色';
  try { localStorage.setItem(THEME_KEY, theme); } catch (e) { }
}

async function applyTheme(t, persist) {
  paintTheme(t);
  try {
    if (persist) await invoke('save_theme', { theme });
    else await invoke('sync_theme', { theme });
  } catch (e) { /* 标题栏主题同步失败不影响页面主题 */ }
}

document.getElementById('theme-toggle').addEventListener('click', () => {
  applyTheme(theme === 'dark' ? 'light' : 'dark', true);
});

document.getElementById('about-btn').addEventListener('click', () => { openAbout(); });

/* ---------- 下次刷新倒计时（0.1 秒精度） ---------- */

let nextRefreshAt = 0;

function markNextRefresh(intervalSec) {
  const iv = Number(intervalSec) || 3;
  nextRefreshAt = Date.now() + iv * 1000;
}

function tickCountdown() {
  const b = document.getElementById('cd');
  const unit = document.getElementById('cd-unit');
  const wrap = document.getElementById('cd-wrap');
  if (!b) return;
  if (paused) {
    wrap.classList.add('paused');
    b.textContent = '暂停中';
    unit.textContent = '';
    return;
  }
  wrap.classList.remove('paused');
  unit.textContent = '秒';
  if (!data || !nextRefreshAt) { b.textContent = '--'; return; }
  const rem = (nextRefreshAt - Date.now()) / 1000;
  b.textContent = (rem > 0 ? rem : 0).toFixed(1);
}

/* ---------- 关于面板 ---------- */

const aboutEl = document.getElementById('about');

async function openAbout() {
  aboutEl.classList.add('show');
  const v = document.getElementById('about-version');
  try {
    const ver = await invoke('app_version');
    if (ver) v.textContent = 'v' + ver;
  } catch (e) { /* 拿不到版本号就保持占位 */ }
}

function closeAbout() {
  aboutEl.classList.remove('show');
}

document.getElementById('about-close').addEventListener('click', closeAbout);
document.getElementById('about-ok').addEventListener('click', closeAbout);
document.getElementById('about').addEventListener('click', ev => {
  if (ev.target === aboutEl) closeAbout();
});
document.getElementById('about-open').addEventListener('click', async () => {
  try { await invoke('open_project_url'); } catch (e) { }
});
document.getElementById('about-url').addEventListener('click', async () => {
  try { await invoke('open_project_url'); } catch (e) { }
});
document.addEventListener('keydown', ev => {
  if (ev.key === 'Escape' && aboutEl.classList.contains('show')) closeAbout();
});

/* ---------- 防止计算机进入休眠 / 睡眠 ---------- */

// 只在「本次运行」内有效：状态不落盘，程序一退出就回到未勾选。
// Rust 侧用 SetThreadExecutionState 向系统申请保持唤醒，属于运行时请求，
// 不写注册表也不改电源计划，所以取消勾选或退出程序后机器就是用户原来的设置。
const awakeInput = document.getElementById('keep-awake');
const awakeOpt = document.getElementById('keep-awake-opt');
const awakeNote = document.getElementById('keep-awake-note');

const AWAKE_TITLE = {
  on: '已开启：本程序运行期间系统不会进入休眠/睡眠。取消勾选或退出程序即自动恢复，不改动你的电源设置。',
  off: '勾选后本程序运行期间系统不会进入休眠/睡眠。只阻止系统睡眠，屏幕仍按系统设置熄灭；退出程序自动恢复。'
};

function paintAwake(on) {
  on = !!on;
  awakeInput.checked = on;
  awakeOpt.classList.toggle('on', on);
  awakeOpt.title = on ? AWAKE_TITLE.on : AWAKE_TITLE.off;
  awakeNote.textContent = on
    ? '已开启 · 退出程序后自动恢复系统原设置'
    : '仅在本程序运行期间生效，不修改系统电源设置';
}

awakeInput.addEventListener('change', async () => {
  const want = awakeInput.checked;
  awakeInput.disabled = true;
  try {
    const now = await invoke('keep_awake_set', { on: want });
    paintAwake(now === false ? false : want);
    if (want && now === false) showHint('系统未接受保持唤醒请求，本次勾选没有生效。', 5000, true, 'awake-err');
  } catch (err) {
    paintAwake(!want);
    showHint('设置「防止休眠」失败：' + (err && err.message ? err.message : err), 5000, true, 'awake-err');
  } finally {
    awakeInput.disabled = false;
  }
});

/* ---------- 提示栏上的按钮（恢复监控） ---------- */

document.getElementById('hint').addEventListener('click', async ev => {
  if (!ev.target.closest('#btn-resume')) return;
  const btn = ev.target.closest('#btn-resume');
  btn.disabled = true;
  btn.textContent = '恢复中…';
  try {
    await invoke('set_paused_cmd', { paused: false });
  } catch (err) {
    btn.disabled = false;
    btn.textContent = '恢复监控';
    showHint('恢复监控失败：' + (err && err.message ? err.message : err), 4000, true, 'resume-err');
  }
});

/* ---------- 来源筛选 + 「还没装」下载入口 ---------- */

const PAGE_FIRST = 10;   // 默认只显示最近 10 个 Agent
const PAGE_STEP = 30;    // 每点一次「显示更多记录」再多加载 30 个
let limit = PAGE_FIRST;

// 由 Rust 侧探测「豆包桌面版 / Doubao CLI 有没有装在机器上」，缺哪个才在来源行右侧出下载按钮
let installed = { desktop: true, cli: true };

async function refreshInstalled() {
  try {
    const s = await invoke('clients_installed');
    if (!s) return;
    installed = { desktop: s.desktop !== false, cli: s.cli !== false };
  } catch (e) {
    // 探测失败就当都装了，不打扰用户
    installed = { desktop: true, cli: true };
  }
  renderFilterBar();
}

function sourceCounts() {
  const m = new Map();
  for (const s of (data && data.sources) || []) {
    m.set(s.kind, (m.get(s.kind) || 0) + (s.agents || 0));
  }
  return m;
}

const DOWNLOAD_TEXT = { desktop: '下载豆包桌面版', cli: '下载 Doubao CLI' };
const DOWNLOAD_TITLE = {
  desktop: '本机未检测到豆包桌面版，点击在浏览器打开下载页',
  cli: '本机未检测到 Doubao CLI，点击在浏览器打开下载页'
};

// 右侧只在「缺哪个」变化时重绘：每 3 秒重写 innerHTML 会吞掉正在按下的点击
let dlSig = null;

function renderFilterBar() {
  const left = document.getElementById('fbar-left');
  const right = document.getElementById('dl-actions');
  if (!left || !right) return;

  const counts = sourceCounts();
  const kinds = [...counts.keys()].filter(k => counts.get(k) > 0);
  if (filter !== 'all' && !kinds.includes(filter)) filter = 'all';

  // 只有一种来源时不需要筛选，退化成一枚静态胶囊；两种以上才给「全部 / 桌面版 / CLI」
  let html = '<span class="lab">来源</span>';
  if (kinds.length >= 2) {
    const total = kinds.reduce((a, k) => a + counts.get(k), 0);
    const items = [{ k: 'all', n: total }].concat(kinds.map(k => ({ k, n: counts.get(k) })));
    html += items.map(it => {
      const name = it.k === 'all' ? '全部' : (KIND[it.k] || it.k);
      return '<button class="fpill' + (filter === it.k ? ' active' : '') + '" data-k="' + it.k + '">'
        + name + ' <span>' + it.n + '</span></button>';
    }).join('');
  } else if (kinds.length === 1) {
    html += '<span class="fsingle" title="只有一个数据源，无需筛选">'
      + (KIND[kinds[0]] || kinds[0]) + ' <span>' + counts.get(kinds[0]) + '</span></span>';
  }
  left.innerHTML = html;

  // 右侧：只提示「没装的那一个」
  const miss = [];
  if (!installed.desktop) miss.push('desktop');
  if (!installed.cli) miss.push('cli');
  const sig = miss.join(',');
  if (sig === dlSig) return;
  dlSig = sig;
  if (miss.length) {
    right.style.display = 'flex';
    right.innerHTML = miss.map(k =>
      '<button class="dlbtn" data-dl="' + k + '" title="' + esc(DOWNLOAD_TITLE[k]) + '">'
      + '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v10M8 10.5l4 4 4-4M5 19h14"/></svg>'
      + esc(DOWNLOAD_TEXT[k]) + '</button>'
    ).join('');
  } else {
    right.style.display = 'none';
    right.innerHTML = '';
  }
}

document.getElementById('filterbar').addEventListener('click', ev => {
  const dl = ev.target.closest('.dlbtn');
  if (dl) {
    dl.disabled = true;
    invoke('open_client_download', { which: dl.dataset.dl })
      .catch(() => { })
      .then(() => { setTimeout(() => { dl.disabled = false; }, 1200); });
    return;
  }
  const btn = ev.target.closest('.fpill');
  if (!btn) return;
  filter = btn.dataset.k;
  limit = PAGE_FIRST;               // 换来源时回到第一页
  invoke('save_filter', { filter }).catch(() => {});
  render();
});

/* ---------- 显示更多记录 ---------- */

function updateTableFoot(total) {
  const bar = document.getElementById('table-foot');
  const info = document.getElementById('tf-info');
  const btn = document.getElementById('btn-more');
  if (!bar) return;

  // 总量不超过一页，底栏整个不出现
  if (total <= PAGE_FIRST) { bar.style.display = 'none'; return; }

  bar.style.display = 'flex';
  const shown = Math.min(limit, total);
  if (shown < total) {
    info.textContent = '已显示 ' + shown + ' / ' + total + ' 条（未收工的排在前面）';
    btn.style.display = '';
    btn.textContent = '显示更多记录（再 ' + Math.min(PAGE_STEP, total - shown) + ' 条）';
  } else {
    info.textContent = '已显示全部 ' + total + ' 条';
    btn.style.display = 'none';
  }
}

document.getElementById('btn-more').addEventListener('click', () => {
  limit += PAGE_STEP;
  render();
});

/* ---------- 行展开：详情面板 ---------- */

// 记住哪些行是展开的（key = 来源|会话|Agent）。3 秒一次的重绘不能把用户展开的详情收回去
const expanded = new Set();

// 详情里的任务全文：status.json 里每行只带前 56 个字的摘要，展开时再向 Rust 要全文（读 assignment.md）
const fullTasks = new Map();    // key -> 全文
const fullPending = new Set();  // 正在请求的 key

async function loadFullTask(a) {
  const key = agentKey(a);
  if (!a.session || !a.agent || fullTasks.has(key) || fullPending.has(key)) return;
  fullPending.add(key);
  try {
    const t = await invoke('task_full', {
      sourceLabel: a.sourceLabel || '',
      session: a.session,
      agent: a.agent
    });
    fullTasks.set(key, (typeof t === 'string' && t) ? t : (a.task || ''));
  } catch (e) {
    fullTasks.set(key, a.task || '');   // 读不到就退回摘要，不要卡在「读取中」
  }
  fullPending.delete(key);
  if (expanded.has(key)) render();      // 拿到了就重绘一次，把摘要换成全文
}

function taskOf(a) {
  return fullTasks.get(agentKey(a)) || a.task || '';
}

function agentKey(a) {
  return (a.source || '') + '|' + (a.session || '') + '|' + (a.agent || '');
}

function detailFields(a) {
  return [
    ['来源', a.sourceLabel || KIND[a.source] || a.source || '—'],
    ['状态', LABEL[a.state] || a.state || '—'],
    ['Agent ID', a.agent || '—'],
    ['会话', a.session || '—'],
    ['角色', a.agentRole || a.role || '—'],
    ['创建', a.created || '—'],
    ['最近写入', a.lastWrite || '—'],
    ['空闲', idleText(a.idleSec)],
    ['记录数', String(a.records == null ? '—' : a.records)],
    ['体积', kb(a.bytes || 0)],
    ['增速', (a.rateKBps && a.rateKBps > 0) ? a.rateKBps.toFixed(1) + 'KB/s' : '—']
  ];
}

function detailText(a) {
  const lines = ['Agent: ' + (a.agent || '')];
  for (const pair of detailFields(a)) lines.push(pair[0] + ': ' + pair[1]);
  lines.push('任务: ' + (taskOf(a) || '（无输入记录）'));
  return lines.join('\n');
}

function detailRow(a, key) {
  const grid = detailFields(a).map(pair =>
    '<div class="ditem"><div class="dk">' + esc(pair[0]) + '</div><div class="dv">' + esc(pair[1]) + '</div></div>'
  ).join('');
  const task = taskOf(a);
  const loading = fullPending.has(key) && !fullTasks.has(key);
  return '<tr class="detail-row" data-for="' + esc(key) + '"><td colspan="9"><div class="detail">'
    + '<div class="dblock"><div class="dk">任务' + (loading ? '<span class="dload">读取完整任务…</span>' : '') + '</div><div class="dtask">'
    + (task ? esc(task) : '<span class="muted">（无输入记录）</span>') + '</div></div>'
    + '<div class="dgrid">' + grid + '</div>'
    + '<div class="dbtns">'
    + '<button class="cbtn" data-copy="task">复制任务</button>'
    + '<button class="cbtn" data-copy="agent">复制 Agent ID</button>'
    + '<button class="cbtn" data-copy="all">复制全部信息</button>'
    + '<button class="cbtn ghost" data-collapse="1">折叠</button>'
    + '</div></div></td></tr>';
}

async function copyText(text, btn) {
  let ok = false;
  try { await navigator.clipboard.writeText(text); ok = true; } catch (e) { }
  if (!ok && text) {
    // WebView2 里 navigator.clipboard 偶尔不可用，退回到老办法
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.top = '-1000px';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    try { ok = document.execCommand('copy'); } catch (e) { }
    ta.remove();
  }
  if (btn) {
    const old = btn.textContent;
    btn.textContent = ok ? '已复制' : '复制失败';
    btn.disabled = true;
    setTimeout(() => { btn.textContent = old; btn.disabled = false; }, 1100);
  }
  return ok;
}

function findAgent(key) {
  return visibleAgents().find(a => agentKey(a) === key) || null;
}

document.getElementById('rows').addEventListener('click', ev => {
  const cp = ev.target.closest('[data-copy]');
  if (cp) {
    const holder = cp.closest('.detail-row');
    const a = holder && findAgent(holder.dataset.for);
    if (!a) return;
    const what = cp.dataset.copy;
    const text = what === 'task' ? taskOf(a)
      : what === 'agent' ? (a.agent || '')
        : detailText(a);
    copyText(text, cp);
    return;
  }
  if (ev.target.closest('[data-collapse]')) {
    const holder = ev.target.closest('.detail-row');
    if (!holder) return;
    expanded.delete(holder.dataset.for);
    render();
    return;
  }
  const row = ev.target.closest('tr.row');
  if (!row || !row.dataset.key) return;
  const key = row.dataset.key;
  if (expanded.has(key)) expanded.delete(key); else expanded.add(key);
  render();
});

/* ---------- 渲染 ---------- */

function visibleAgents() {
  const all = (data && data.agents) || [];
  const list = filter === 'all' ? all.slice() : all.filter(a => a.source === filter);
  list.sort((a, b) => {
    const oa = ORDER[a.state] ?? 9, ob = ORDER[b.state] ?? 9;
    if (oa !== ob) return oa - ob;
    return (a.idleSec || 0) - (b.idleSec || 0);
  });
  return list;
}

function render() {
  if (!data) return;

  const dot = document.getElementById('dot');
  dot.className = 'dot' + (paused ? ' off' : '');

  // 暂停横幅以数据里的 paused 为准，事件丢失也不会不同步
  if (paused) {
    showHint('监控已暂停，数据停在 <b>' + (data.ts || '--') + '</b>。'
      + '<button class="hbtn" id="btn-resume" title="立即恢复采集">恢复监控</button>', 0, true, 'paused');
  } else if (hintKind === 'paused') {
    hideHint('paused');
  }

  document.getElementById('ts').textContent = data.ts || '--';
  document.getElementById('iv').textContent = data.interval || 3;
  document.getElementById('host').textContent = (data.machine && data.machine.host) || '--';
  document.getElementById('procs').textContent = (data.machine && data.machine.procs) || 0;
  document.getElementById('cpu').textContent = (data.machine && data.machine.cpuDelta) || 0;

  renderFilterBar();

  const list = visibleAgents();

  // 统计卡随筛选联动
  const agg = { total: list.length, running: 0, waiting_tool: 0, thinking: 0, idle: 0, done: 0 };
  for (const a of list) {
    if (a.state === 'RUNNING') agg.running++;
    else if (a.state === 'WAITING_TOOL') agg.waiting_tool++;
    else if (a.state === 'THINKING') agg.thinking++;
    else if (a.state === 'IDLE') agg.idle++;
    else agg.done++;
  }

  // 列表标题的活跃数同样跟随筛选（活跃 = 运行中 + 等工具 + 推理中）
  document.getElementById('trend').textContent =
    '活跃 ' + (agg.running + agg.waiting_tool + agg.thinking) + ' / ' + agg.total;
  document.getElementById('c-total').textContent = agg.total;
  document.getElementById('c-run').textContent = agg.running;
  document.getElementById('c-wait').textContent = agg.waiting_tool;
  document.getElementById('c-think').textContent = agg.thinking;
  document.getElementById('c-idle').textContent = agg.idle;
  document.getElementById('c-done').textContent = agg.done;

  const tb = document.getElementById('rows');

  if (!list.length) {
    const note = !data.sources || data.sources.length === 0
      ? (data.note || '尚未找到数据源。')
      : (filter === 'all' ? '当前没有 Agent 会话。' : '该来源下暂无 Agent。');
    tb.innerHTML = '<tr><td colspan="9" class="empty">' + esc(note) + '<br><code>' + esc(data.root || '未解析到根目录') + '</code></td></tr>';
    updateTableFoot(0);
    return;
  }

  // 只渲染前 limit 条：未收工的排前面，已收工的靠后（排序在 visibleAgents 里已定）
  const shown = list.slice(0, limit);

  tb.innerHTML = shown.map(a => {
    // 增速只显示文字（秒级读数变化快，条形图反而占地方、还容易被误读成比例）
    const rate = (a.rateKBps && a.rateKBps > 0)
      ? a.rateKBps.toFixed(1) + 'KB/s'
      : '<span class="muted">—</span>';
    const key = agentKey(a);
    const open = expanded.has(key);
    const cls = 'row' + (a.state === 'DONE' ? ' dim' : '') + (open ? ' open' : '');
    const kindName = KIND[a.source] || a.source;
    const row = '<tr class="' + cls + '" data-key="' + esc(key) + '" title="点一下展开详情">'
      + '<td><span class="pill s-' + a.state + '"><i></i>' + (LABEL[a.state] || a.state) + '</span></td>'
      + '<td class="agent"><span class="caret"></span>' + esc(a.agent) + (a.agentRole ? '<span class="role">' + esc(a.agentRole) + '</span>' : '') + '</td>'
      + '<td><span class="badge ' + esc(a.source) + '">' + esc(kindName) + '</span></td>'
      + '<td><span class="task" title="' + esc(a.task) + '">' + (a.task ? esc(a.task) : '<span class="muted">（无输入记录）</span>') + '</span></td>'
      + '<td class="num-col">' + (a.records || 0) + '</td>'
      + '<td class="num-col">' + kb(a.bytes || 0) + '</td>'
      + '<td class="num-col rate">' + rate + '</td>'
      + '<td class="num-col">' + esc(a.lastWrite || '—') + '</td>'
      + '<td class="num-col">' + idleText(a.idleSec) + '</td>'
      + '</tr>';
    return row + (open ? detailRow(a, key) : '');
  }).join('');

  // 展开着的行顺手把完整任务取回来（缓存住，取到后自己会重绘一次）
  for (const a of shown) {
    if (expanded.has(agentKey(a))) loadFullTask(a);
  }

  updateTableFoot(list.length);
}

/* ---------- 启动 ---------- */

async function pull() {
  try {
    const s = await invoke('get_status');
    if (!s) return;
    if (data && s.tick === data.tick && s.ts === data.ts && s.paused === data.paused) return;
    data = s;
    paused = !!(data && data.paused);
    markNextRefresh(data.interval);
    render();
  } catch (err) {
    if (!data) showHint('读取状态失败：' + (err && err.message ? err.message : err), 0, true);
  }
}

window.addEventListener('error', e => {
  if (!data) showHint('界面脚本错误：' + e.message, 0, true);
});
window.addEventListener('unhandledrejection', e => {
  if (!data) showHint('界面脚本错误：' + ((e.reason && e.reason.message) || e.reason), 0, true);
});

// 从托盘重新打开窗口时给一次提示（关闭窗口的瞬间用户看不到任何横幅）
// 说明：原生窗口的隐藏/显示不会触发 visibilitychange，因此靠 Rust 侧发的 shown 事件。

(async () => {
  // 主题以 window.json 为准（localStorage 只用于首屏免闪），并同步原生标题栏配色
  try {
    const t = (await invoke('load_theme')) || 'light';
    paintTheme(t);
    await invoke('sync_theme', { theme: t });
  } catch (e) {
    paintTheme(theme);
  }
  setInterval(tickCountdown, 100);

  // 「防止休眠」默认是关；这里读一次实际状态，页面重载时也不会显示错
  try { paintAwake(await invoke('keep_awake_state')); } catch (e) { paintAwake(false); }

  try {
    const saved = await invoke('load_filter');
    if (saved) filter = saved;
  } catch (e) { }

  try {
    const needHint = await invoke('take_tray_hint');
    if (needHint) {
      showHint('如果任务栏右下角看不到本程序，点 <b>^</b> 展开通知区，把图标拖到常驻区即可长期显示。', 0, true);
    }
  } catch (e) { }

  if (listenApi) {
    try {
      await listenApi('status', e => {
        data = e.payload;
        paused = !!(data && data.paused);
        markNextRefresh(data.interval);
        render();
      });
      await listenApi('paused', e => {
        paused = !!e.payload;
        if (data) data.paused = paused;
        render();
      });
      await listenApi('closing-to-tray', () => {
        // 窗口马上要隐藏，此刻的横幅用户看不到；等下次从托盘打开时再提示
        trayHidden = true;
      });
      await listenApi('shown', () => {
        if (!trayHidden) return;
        trayHidden = false;
        showHint('窗口已隐藏到托盘，程序仍在后台监控。右键托盘图标可「暂停监控」或「退出程序」。', 5000, false, 'tray');
        pull();
      });
      await listenApi('refresh', () => { pull(); });
      await listenApi('about', () => { openAbout(); });
      eventsLive = true;
    } catch (err) {
      bootErr = String((err && err.message) || err);
      // 事件通道不可用时退化为轮询
    }
  } else {
    bootErr = 'no event api';
  }

  await pull();
  // 启动时把滚动位置归位（之后的刷新不动用户的滚动）。
  // 首屏数据填充 + 底部吃豆人吸底会让 Chromium 的滚动锚定把页面顶到底部，所以下一帧再归一次
  window.scrollTo(0, 0);
  requestAnimationFrame(() => window.scrollTo(0, 0));
  // 事件丢失或窗口隐藏时的兜底：定时补拉
  setInterval(pull, 1500);
  // 「豆包桌面版 / CLI 装没装」变化很慢，20 秒扫一次足够（用户中途装了也能自己收起按钮）
  refreshInstalled();
  setInterval(refreshInstalled, 20000);
  document.title = '豆包 Agent 监控';
  if (!eventsLive) {
    // 事件通道不可用时静默退回轮询，不影响使用
    console.warn('[dam] event channel unavailable, fallback to polling:', bootErr);
  }
})();

/* ---------- 底部吃豆人：像素风，豆子从右往左走，靠近才张嘴吃掉（装饰，不占交互） ---------- */

(function pacStrip() {
  const cv = document.getElementById('pac');
  const strip = document.getElementById('pac-strip');
  if (!cv || !strip) return;
  const ctx = cv.getContext('2d');
  const REDUCE = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  // 像素风：整只吃豆人按 9×9 的格子拼，每格 CELL px（18px 直径，条高 20px）
  const CELL = 2;
  const GRID = 9;
  const R2 = 20.25;          // 圆判据：(GRID/2)^2
  const CX = (GRID - 1) / 2;
  const PAC_X = 16;          // 吃豆人圆心距左边
  const SPEED = 70;          // 豆子左移速度 px/s
  const MOUTH_MAX = 0.55;    // 完全张开时的半角（弧度，≈32°）：再大会把盘子吃成竖月牙
  const CHOMP = 0.34;        // 中距离「嚼」一开一合用多少秒
  const OPEN_FAR = 39;       // 豆子超过这个距离：闭嘴
  const OPEN_NEAR = 14;      // 豆子进到这个距离：一直张着嘴等吃
  const EAT_X = PAC_X + 6;   // 豆子中心越过这里就算被吃掉
  const PELLET_S = 5;        // 小豆子边长
  const PELLET_L = 8;        // 大豆子边长

  let W = 0, H = 0, cy = 0;
  let pac = '#f5b731', pelletC = '#aab6c6', eyeC = '#2a2110';

  let pellets = [];          // { x, big }
  let nextGap = 75;
  let t = 0;                 // 累计时间，用于嚼的相位
  let raf = 0, lastT = 0;

  function readColors() {
    const cs = getComputedStyle(document.documentElement);
    pac = (cs.getPropertyValue('--pac') || '').trim() || '#f5b731';
    pelletC = (cs.getPropertyValue('--pellet') || '').trim() || '#aab6c6';
    eyeC = (cs.getPropertyValue('--pac-eye') || '').trim() || '#2a2110';
  }

  function resize() {
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const r = strip.getBoundingClientRect();
    W = Math.max(160, Math.round(r.width));
    H = Math.max(16, Math.round(r.height));
    cv.width = Math.round(W * dpr);
    cv.height = Math.round(H * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingEnabled = false;
    cy = H / 2;
    draw();
  }

  function spawn(x) {
    pellets.push({ x: x, big: Math.random() < 0.32 });
    nextGap = 55 + Math.random() * 95;   // 间距减半 → 屏幕上的豆子数量大约翻倍
  }

  // 只有豆子靠近时才张嘴：近了直接张开等吃，中距离「嚼」几下，远处闭嘴
  function mouthHalf() {
    let near = Infinity;
    for (let i = 0; i < pellets.length; i++) {
      const d = pellets[i].x - PAC_X;
      if (d > 0 && d < near) near = d;
    }
    if (near > OPEN_FAR) return 0;
    if (near > OPEN_NEAR) {
      const k = 0.5 + 0.5 * Math.cos((t / CHOMP) * Math.PI * 2);
      return MOUTH_MAX * (0.30 + 0.70 * k);
    }
    return MOUTH_MAX;
  }

  // 像素格判定：半径内是身体，朝右的扇形缺口是嘴
  function drawPac() {
    const a = mouthHalf();
    const ox = Math.round(PAC_X - CX * CELL);
    const oy = Math.round(cy - CX * CELL);
    ctx.fillStyle = pac;
    for (let gy = 0; gy < GRID; gy++) {
      for (let gx = 0; gx < GRID; gx++) {
        const dx = gx - CX, dy = gy - CX;
        if (dx * dx + dy * dy > R2) continue;                 // 圆盘子
        if (a > 0 && dx > 0 && Math.abs(dy) <= Math.floor(dx * Math.tan(a) + 0.35)) continue;  // 嘴
        ctx.fillRect(ox + gx * CELL, oy + gy * CELL, CELL, CELL);
      }
    }
    // 眼睛：一颗像素格，压在张嘴缺口上方
    ctx.fillStyle = eyeC;
    ctx.fillRect(ox + 6 * CELL, oy + 1 * CELL, CELL, CELL);
  }

  function drawPellet(p) {
    const s = p.big ? PELLET_L : PELLET_S;
    ctx.fillStyle = pelletC;
    ctx.fillRect(Math.round(p.x - s / 2), Math.round(cy - s / 2), s, s);
  }

  function draw() {
    if (!W) return;
    ctx.clearRect(0, 0, W, H);
    for (let i = 0; i < pellets.length; i++) drawPellet(pellets[i]);
    drawPac();
  }

  function step(dt) {
    t += dt;
    for (let i = 0; i < pellets.length; i++) pellets[i].x -= SPEED * dt;
    pellets = pellets.filter(p => p.x > EAT_X);

    const last = pellets.length ? pellets[pellets.length - 1] : null;
    if (!last || W - last.x > nextGap) spawn(W + 20);
  }

  function frame(ts) {
    if (!lastT) lastT = ts;
    const dt = Math.min(0.05, (ts - lastT) / 1000);
    lastT = ts;
    step(dt);
    draw();
    raf = requestAnimationFrame(frame);
  }

  function start() {
    if (REDUCE || raf) return;
    readColors();
    if (!W) resize();
    lastT = 0;
    raf = requestAnimationFrame(frame);
  }

  function stop() {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  }

  // 首帧先摆静态画面（系统降级动画时也有内容）
  readColors();
  resize();
  if (!pellets.length) {
    pellets.push({ x: W * 0.45, big: false });
    pellets.push({ x: W * 0.62, big: true });
    pellets.push({ x: W * 0.8, big: false });
  }
  draw();

  if (!REDUCE) {
    start();
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) stop(); else start();
    });
    // canvas 不认 CSS 变量，换主题后要重取
    new MutationObserver(() => { readColors(); draw(); })
      .observe(document.documentElement, { attributes: true, attributeFilter: ['class'] });
    if (window.ResizeObserver) new ResizeObserver(() => resize()).observe(strip);
    else window.addEventListener('resize', resize);
  }
})();
