// Nyamote bridge window. Talks to the Rust side through Tauri's global API (no build step).
'use strict';

const tauri = window.__TAURI__;
const invoke = (cmd, args) => tauri.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
/** OyasumiVR and XSOverlay are Windows apps, so their switches are hidden on Linux. */
const LINUX = /Linux/.test(navigator.userAgent) && !/Android/.test(navigator.userAgent);
// Linux draws bundled web fonts softer than its own: there the window uses the desktop's fonts.
if (LINUX) document.documentElement.classList.add('linux');

const THEMES = [
  ['nyamote', 'Pink', '#ed79b5'],
  ['midnight', 'Midnight', '#6aa8ff'],
  ['violet', 'Violet', '#b39bff'],
  ['ember', 'Ember', '#ff8a4c'],
  ['mint', 'Mint', '#6fe0a6'],
  ['mono', 'Mono', '#ffffff'],
  ['daylight', 'Daylight', '#f6f7f9'],
];

let paired = false;
let status = null;

function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') node.className = v;
    else if (k.startsWith('on')) node.addEventListener(k.slice(2), v);
    // The CSP refuses style attributes, but not styles set from here.
    else if (k === 'style') node.style.cssText = v;
    else node.setAttribute(k, v);
  }
  // A screen reader doesn't read a placeholder everywhere.
  if (tag === 'input' && attrs.placeholder && !attrs['aria-label']) node.setAttribute('aria-label', attrs.placeholder);
  for (const c of children) if (c != null && c !== false) node.append(c);
  return node;
}

// --- redrawing without getting in the way ---------------------------------
// Live values come in all the time. A button that is replaced while the mouse is down on it never gets its click,
// so redraws wait for the release, though never long.

let held = null;
let openList = null;
const waiting = new Set();
/** True when `draw` has to wait; it is called after the click. */
const later = (draw) => held !== null && !!waiting.add(draw);
function letGo() {
  if (held === null) return;
  clearTimeout(held);
  held = null;
  // The click comes right after the release.
  setTimeout(() => { const all = [...waiting]; waiting.clear(); for (const draw of all) draw(); });
}
addEventListener('pointerdown', (e) => {
  clearTimeout(held);
  held = setTimeout(letGo, 1500);
  openList = e.target.closest?.('select') ?? null;
}, true);
for (const e of ['pointerup', 'pointercancel', 'blur']) addEventListener(e, (x) => { if (e !== 'blur' || x.target === window) letGo(); }, true);
addEventListener('keydown', (e) => { if (e.target.matches?.('select') && [' ', 'Enter', 'F4', 'ArrowDown', 'ArrowUp'].includes(e.key)) openList = e.target; }, true);
addEventListener('change', (e) => { if (e.target === openList) openList = null; e.target.typed = false; }, true);
addEventListener('focusout', (e) => { if (e.target === openList) openList = null; }, true);
addEventListener('input', (e) => { e.target.typed = true; }, true);
/** A list in `box` may be open: a redraw would close it. */
const listOpen = (box) => !!openList && box.contains(openList);

/** Redraws, and gives the keyboard its place back. */
function keepFocus(box, draw) {
  const all = () => [...box.querySelectorAll('button, select, input, textarea, summary, [tabindex]')], at = document.activeElement;
  const was = at !== box && box.contains(at) ? all().indexOf(at) : -1;
  draw();
  if (was < 0 || at.isConnected) return;
  const next = all()[was];
  if (next?.tagName !== at.tagName || next.type !== at.type) return;
  next.focus({ preventScroll: true });
  if (!next.matches('textarea, input[type="text"], input[type="number"], input[type="password"]')) return;
  if (at.typed) { next.value = at.value; next.typed = true; } else next.select();
}

/** Puts these in `box`, only when they look different or `key` (who they are for) does. */
function fill(box, nodes, key = '') {
  const now = JSON.stringify(key) + nodes.map((n) => n.outerHTML).join('');
  if (box.shown === now) return;
  box.shown = now;
  keepFocus(box, () => box.replaceChildren(...nodes));
}

function host(url) {
  try { return new URL(url).host; } catch { return url || '-'; }
}


// --- tabs -----------------------------------------------------------------

function showTab(name) {
  for (const b of document.querySelectorAll('#tabs button')) b.classList.toggle('on', b.dataset.tab === name);
  for (const s of document.querySelectorAll('main > .view')) s.hidden = s.id !== `tab-${name}`;
  menuIcons.open(name);
  if (name === 'help') loadReports();
  if (name === 'record') loadRecTargets();
  if (name === 'integrations') { renderInteg(); loadParams(); }
  if (name === 'stats') loadStats();
  if (name === 'preg') pregPage.render();
  if (name === 'vore') vorePage.open();
  if (name === 'body') bodyPage.open();
  if (name === 'stream') streamPage.open();
  consoleTab(name === 'help');
}
for (const b of document.querySelectorAll('#tabs button')) b.addEventListener('click', () => showTab(b.dataset.tab));

// --- themes ---------------------------------------------------------------

function applyTheme(id) {
  document.documentElement.dataset.theme = id;
  localStorage.setItem('theme', id);
  for (const b of document.querySelectorAll('.theme')) b.classList.toggle('on', b.dataset.id === id);
}
for (const [id, name, color] of THEMES) {
  const b = el('button', { class: 'theme', 'data-id': id, onclick: () => applyTheme(id) },
    el('span', { class: 'swatch' }), name);
  b.firstChild.style.background = color;
  $('themes').append(b);
}
applyTheme(localStorage.getItem('theme') || 'violet');

// --- render ---------------------------------------------------------------

function setStat(id, kind, text) {
  $(id).className = `stat ${kind}`;
  $(`${id}-text`).textContent = text;
}

// Time since this window started, shown on Home.
const started = Date.now();
function tickUptime() {
  const t = Math.floor((Date.now() - started) / 1000);
  const p = (n) => String(n).padStart(2, '0');
  $('uptime').textContent = `${p(Math.floor(t / 3600))}:${p(Math.floor(t / 60) % 60)}:${p(t % 60)}`;
}
tickUptime();
setInterval(tickUptime, 1000);

function vrchatText(v) {
  if (!v || v.via === 'not_found') return 'Not running';
  if (v.via === 'osc_query') return 'Online';
  return 'Online (files only)';
}

function hm(ms) {
  return new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

// The bridge does not say when a viewer joined or a notice came, so the window notes when it
// first saw each one.
const viewerSeen = new Map();
const noticeSeen = new Map();
function firstSeen(map, keys) {
  const now = Date.now();
  for (const k of keys) if (!map.has(k)) map.set(k, now);
  for (const k of [...map.keys()]) if (!keys.includes(k)) map.delete(k);
}

const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

// How long a block can last: minutes, or '' until the wearer unblocks them on the dashboard.
const BLOCK_TIMES = [['', 'Until I unblock them'], ['5', '5 minutes'], ['60', '1 hour'], ['1440', '1 day'], ['10080', '1 week'], ['43200', '30 days']];

function kickButtons(v, block) {
  return [
    el('button', { class: 'small', onclick: () => invoke('kick', { viewer: v.id, block: false }) }, 'Kick'),
    block && el('button', { class: 'small danger', onclick: async () => {
      const time = await ask('They are removed and can\'t open this panel for this long.', { title: `Block ${pregBook.who(v.name)}?`, ok: 'Block', danger: true, choices: BLOCK_TIMES });
      if (time !== false) invoke('kick', { viewer: v.id, block: true, minutes: Number(time) || null });
    } }, 'Block'),
  ];
}

function render() {
  if (!status) return;
  const s = status;
  $('pair-view').hidden = paired;
  $('main-view').hidden = !paired;
  $('tabs').hidden = !paired;
  $('share').hidden = !paired;
  $('find').hidden = !paired;
  $('side-user-name').hidden = !paired || !s.user;
  $('side-user-name').textContent = pregBook.who(s.user || '-');

  const suspended = s.link === 'suspended';
  if (s.link === 'connected') setStat('pill', 'ok', 'Online');
  else if (s.link === 'connecting') setStat('pill', 'warn', 'Connecting');
  else if (s.link === 'rejected') setStat('pill', 'bad', 'Pair again');
  else if (s.link === 'maintenance') setStat('pill', 'warn', 'Maintenance');
  else if (suspended) setStat('pill', 'bad', 'Suspended');
  else setStat('pill', 'bad', 'Not paired');
  const vrcFound = s.vrchat && s.vrchat.via !== 'not_found';
  setStat('st-vrchat', vrcFound ? 'ok' : 'bad', vrchatText(s.vrchat));
  const recording = s.record?.phase === 'recording';
  setStat('st-share', !paired ? '' : suspended ? 'bad' : recording ? 'warn' : s.sharing ? 'ok' : 'warn', !paired ? '-' : suspended ? 'Locked' : recording ? 'Paused' : s.sharing ? 'On' : 'Off');
  $('rejected').hidden = s.link !== 'rejected';
  $('suspended').hidden = !suspended;
  $('suspended-why').textContent = suspended && s.suspended?.reason ? `Reason: ${s.suspended.reason}` : '';
  renderMaintenance(s);

  // update
  $('update').hidden = !s.update;
  $('update-dot').hidden = !s.update;
  $('version-update').hidden = !s.update;
  $('side-update').hidden = !s.update;
  if (s.update) {
    $('update-version').textContent = s.update.version;
    $('update-current').textContent = $('version').textContent;
    $('side-update-text').textContent = `Update ${s.update.version}`;
  }

  const share = $('share');
  share.className = `share ${s.sharing ? 'sharing' : 'stopped'}`;
  $('share-title').textContent = s.sharing ? 'Stop sharing' : 'Start sharing';
  share.disabled = suspended;
  $('share-sub').textContent = suspended ? 'Locked while your account is suspended' : s.sharing ? 'Viewers can change your avatar' : 'Nobody can change your avatar';

  // share bar
  const n = s.viewers.length;
  menuIcons.people(n, s.sharing);
  $('sharebar').className = `card sharebar ${recording ? 'paused' : s.sharing ? 'on' : ''}`;
  $('hb-title').textContent = recording ? 'Paused while recording' : s.sharing ? 'Sharing' : 'Not sharing';
  $('hb-sub').textContent = recording ? 'Sharing comes back when you stop recording.'
    : s.sharing ? (n ? `${plural(n, 'person is', 'people are')} on your panels.` : 'Viewers can change your avatar. Nobody is on your panels yet.')
    : suspended ? 'Your account is suspended.' : 'Press Start sharing to let viewers in.';

  // avatar
  // Without one: the one worn last. Before that was kept, the Body page still knew its name.
  const av = avatarNow(), lastName = s.integrations?.body?.who?.[0];
  $('s-avatar').textContent = av?.name || (!s.avatar_id && lastName) || (av ? 'Unnamed avatar' : 'No avatar');
  $('s-last').hidden = !!s.avatar_id || !(av || lastName);
  $('s-avatar-id').textContent = av?.id || (vrcFound ? 'Waiting for VRChat' : 'VRChat is not running');
  $('s-avatar-id').title = av?.id || '';
  $('copy-id').hidden = !av;
  $('s-systems').replaceChildren(...(av?.systems ?? []).map((n) => el('span', { class: 'chip' }, n)));
  $('s-params').textContent = av ? String(av.param_count) : '-';
  const sleepOn = !!integ?.sleep?.enabled && !LINUX;
  $('sleep-row').hidden = !sleepOn;
  $('s-sleep').textContent = !s.integrations?.oyasumi ? 'OyasumiVR not running' : s.integrations.asleep ? 'Asleep' : 'Awake';
  $('s-sleep').className = s.integrations?.asleep ? 'warn' : '';
  const blocked = av?.blocked ?? [];
  $('s-blocked').textContent = av ? `${blocked.length}, see Help` : '-';
  renderSafety(s.safety ?? []);
  $('lock-row').hidden = !s.panel_lock;
  $('safe').checked = s.safe_mode;

  // asks
  const came = s.integrations?.preg?.asking && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Did they finish inside?'), ' No answer doesn\'t count.'),
    el('button', { class: 'small primary', onclick: () => preg({ do: 'came', yes: true }) }, 'Yes'),
    el('button', { class: 'small', onclick: () => preg({ do: 'came', yes: false }) }, 'No'));
  const parent = s.integrations?.preg?.unnamed && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Who is the other parent?'), ' The names of who was there wait on this PC until you answer.'),
    el('button', { class: 'small primary', onclick: () => $('preg-tab').click() }, 'Choose'),
    el('button', { class: 'small', onclick: () => preg({ do: 'forget' }) }, 'I don\'t know'));
  const mine = s.integrations?.preg?.asking_mine && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Did you finish inside someone?'), ' No answer doesn\'t count.'),
    el('button', { class: 'small primary', onclick: () => preg({ do: 'came', yes: true, mine: true }) }, 'Yes'),
    el('button', { class: 'small', onclick: () => preg({ do: 'came', yes: false, mine: true }) }, 'No'));
  const hears = s.integrations?.speech?.state?.is === 'listening' && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Listening for cumming'), integ?.speech.cum.plug ? ' Only on this PC, and only while someone is in you or you are in them.' : ' Only on this PC, and only while someone is in.'),
    el('button', { class: 'small', onclick: () => saveInteg((n) => { n.speech.cum.enabled = false; }) }, 'Turn off'));
  const size = s.integrations?.height, crowd = !!integ?.height.others && !size?.paused;
  const cap = s.integrations?.caption;
  const met = meetAsks(s);
  const caps = cap && ['listening', 'waiting'].includes(cap.state?.is) && !['no_vrchat', 'safety'].includes(cap.still) && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Live captions are on'), ' Everyone near you can read what you say.'),
    el('button', { class: 'small', onclick: () => saveInteg((n) => { n.chatbox.captions = false; }) }, 'Turn off'));
  const sizes = size?.state?.is === 'listening' && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Listening for Bigger and Smaller'),
      ` ${crowd ? (integ?.height.mic ? 'Your microphone and everyone you hear in VRChat.' : 'Everyone you hear in VRChat.') : 'Your microphone.'} Only on this PC.`),
    el('button', { class: 'small', onclick: () => saveInteg((n) => { if (crowd) n.height.others = false; else n.height.voice = false; }) }, crowd ? 'Stop listening to others' : 'Turn off'));
  const words = s.integrations?.kink?.ear?.is === 'listening' && el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, 'Listening for your trigger words'), ' Your microphone. Only on this PC.'),
    el('button', { class: 'small', onclick: () => saveInteg((n) => { n.adult.kink.words.on = false; }) }, 'Turn off'));
  fill($('asks'), [...[came, mine, parent, hears, sizes, words, caps].filter(Boolean), ...met, ...kinkCards.held(), ...kinkCards.feet(), ...vorePage.asks(), ...s.asks.map((a) => el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, pregBook.who(a.name)), ` wants to join ${a.panel}`),
    el('button', { class: 'small primary', onclick: () => invoke('answer_ask', { viewer: a.viewer, admit: true }) }, 'Let in'),
    el('button', { class: 'small', title: 'Next time they come in without asking', onclick: () => invoke('answer_ask', { viewer: a.viewer, admit: true, always: true }) }, 'Always'),
    el('button', { class: 'small', onclick: () => invoke('answer_ask', { viewer: a.viewer, admit: false }) }, 'No')))],
  [s.asks, s.integrations?.vore?.asks, s.integrations?.vore?.waits, s.integrations?.meet?.near, s.integrations?.meet?.asks, s.integrations?.patterns?.by, crowd, s.integrations?.kink?.bonds, kinkCards.feetSeen()]);

  // notices, newest first
  const nkeys = s.notices.map((x) => `${x.level}|${x.title}|${x.body}`);
  firstSeen(noticeSeen, nkeys);
  $('notices-empty').hidden = s.notices.length > 0;
  $('dismiss').hidden = s.notices.length === 0;
  $('notices').replaceChildren(...s.notices.map((x, i) => el('li', { class: `notice-${x.level}` },
    el('span', { class: 't mono dim' }, hm(noticeSeen.get(nkeys[i]))),
    el('span', { class: 'grow' }, el('b', {}, x.title), x.body ? ` ${x.body}` : ''))).reverse());

  // presets
  const online = s.link === 'connected';
  $('looks-for').textContent = online && s.looks.length ? `For ${s.avatar_name || 'this avatar'}` : '';
  $('looks-empty').hidden = online && s.looks.length > 0;
  $('looks-empty').textContent = online ? 'No presets for this avatar. Make them on the dashboard.' : 'Presets show here while the server is online.';
  fill($('looks'), (online ? s.looks : []).map((l) => el('button', { title: `Use ${l.name}`, onclick: () => invoke('use_look', { look: l.id }) },
    el('b', {}, l.name), el('span', { class: 'hint' }, l.panel))), s.looks);

  // viewers
  firstSeen(viewerSeen, s.viewers.map((v) => v.id));
  $('home-viewer-n').textContent = n ? `· ${n}` : '';
  $('home-viewers-empty').hidden = n > 0;
  const them = s.viewers.map((v) => [v.id, v.name]);
  fill($('home-viewers'), s.viewers.slice(0, 5).map((v) => el('li', {},
    el('span', { class: 'grow' }, el('b', {}, pregBook.who(v.name)), el('span', { class: 'hint' }, v.panel)),
    ...kickButtons(v, false))), them);
  $('viewers-n').textContent = n ? `· ${n}` : '';
  $('viewers-empty').hidden = n > 0;
  $('viewers-head').hidden = n === 0;
  fill($('viewers'), s.viewers.map((v) => el('li', { class: 'vrow' },
    el('b', { class: 'ellipsis' }, pregBook.who(v.name)),
    el('span', { class: 'dim ellipsis' }, v.panel),
    el('span', { class: 'dim mono' }, hm(viewerSeen.get(v.id))),
    el('span', { class: 'acts' }, ...kickButtons(v, true)))), them);
  const count = $('viewer-count');
  count.hidden = n === 0;
  count.textContent = String(n);

  // settings
  $('set-user').textContent = pregBook.who(s.user || '-');
  $('stream-mode').value = integ?.stream ?? 'off';
  $('set-device').textContent = s.device || '-';
  $('set-server').textContent = host(s.server_url);
  renderSync(s.sync);

  renderRecord();
  onStatusInteg();
  renderBlocked();
}

async function refresh() {
  const snap = await invoke('snapshot');
  paired = snap.paired;
  status = snap.status;
  integ = snap.integrations;
  integKey = '';
  $('version').textContent = snap.version;
  $('side-version').textContent = `v${snap.version}`;
  $('autostart').checked = snap.autostart;
  $('start-in-tray').checked = snap.start_in_tray;
  $('quit-on-close').checked = !snap.quit_on_close;
  $('set-osc').textContent = String(snap.ports.osc_in);
  $('set-query').textContent = String(snap.ports.oscquery);
  $('set-service').textContent = snap.ports.service;
  if (!$('pair-server').value && snap.status.server_url) $('pair-server').value = host(snap.status.server_url);
  render();
  renderInteg();
}

/** One switch per safety lock. Rebuilt only when the names change, so a click is not lost. */
let safetyKey = '';
function renderSafety(locks) {
  const box = $('safety-locks');
  const key = JSON.stringify(locks.map((l) => [l.n, l.name]));
  if (key !== safetyKey) {
    safetyKey = key;
    box.replaceChildren(...locks.map((l) => {
      const input = el('input', { type: 'checkbox', 'data-n': String(l.n),
        onchange: (e) => invoke('set_safety', { n: l.n, on: e.target.checked }) });
      return el('label', { class: 'row switch' },
        el('span', {}, l.name || `Safety ${l.n}`, el('span', { class: 'hint' }, 'Locks the controls tied to it on your panels.')),
        input, el('span', { class: 'knob' }));
    }));
  }
  for (const l of locks) {
    const input = box.querySelector(`input[data-n="${l.n}"]`);
    if (input) input.checked = l.on;
  }
}

// --- questions ------------------------------------------------------------

/** Asks in the window instead of the browser's confirm(). Resolves true or false. With
 *  `cancel: false` it is a notice with one button, in place of alert(). With `choices`
 *  ([value, label]) it resolves to the picked value; the first is picked to start with. */
function ask(text, { title = 'Are you sure?', ok = 'OK', danger = false, cancel = true, choices = null } = {}) {
  document.querySelector('.ask-scrim')?.dispatchEvent(new Event('cancel'));
  return new Promise((resolve) => {
    let scrim;
    const done = (answer) => {
      scrim.remove();
      document.removeEventListener('keydown', onKey, true);
      resolve(answer);
    };
    const onKey = (e) => {
      if (e.key === 'Escape') { e.preventDefault(); done(false); }
    };
    const pick = choices && el('select', { 'aria-label': title }, ...choices.map(([v, l]) => el('option', { value: v }, l)));
    const okBtn = el('button', { class: danger ? 'danger solid' : 'primary', onclick: () => done(pick ? pick.value : true) }, ok);
    scrim = el('div', { class: 'ask-scrim', onclick: (e) => { if (e.target === scrim) done(false); } },
      el('div', { class: 'card ask', role: 'dialog', 'aria-modal': 'true', 'aria-label': title },
        el('h2', {}, title),
        text && el('p', {}, text),
        pick,
        el('div', { class: 'acts' },
          cancel && el('button', { onclick: () => done(false) }, 'Cancel'),
          okBtn)));
    scrim.addEventListener('cancel', () => done(false));
    document.addEventListener('keydown', onKey, true);
    document.body.append(scrim);
    okBtn.focus();
  });
}

// --- actions --------------------------------------------------------------

$('find').addEventListener('click', () => finder.open());
$('share').addEventListener('click', () => invoke('set_sharing', { on: !status.sharing }));
$('safe').addEventListener('change', (e) => invoke('set_safe_mode', { on: e.target.checked }));
/** Fetch and install the new version. What was running stays running until the download is checked. */
$('update-now').addEventListener('click', async () => {
  if (!await ask('Nyamote installs it and starts again. Sharing stops for a moment.', { title: `Update to ${status.update.version}?`, ok: 'Update' })) return;
  const now = $('update-now');
  now.disabled = true;
  now.textContent = 'Downloading';
  try { await invoke('install_update'); } catch (err) { ask(String(err), { title: 'Could not update', cancel: false }); }
  now.disabled = false;
  now.textContent = 'Update now';
});
$('update-open').addEventListener('click', () => invoke('open_update').catch((err) => ask(String(err), { title: 'Could not open the download', cancel: false })));
$('dismiss').addEventListener('click', () => invoke('dismiss_notices'));
$('stream-mode').addEventListener('change', (e) => saveInteg((n) => { n.stream = e.target.value; }));
$('refetch').addEventListener('click', () => invoke('refetch'));
$('copy-id').addEventListener('click', async () => {
  if (!avId()) return;
  try {
    await navigator.clipboard.writeText(avId());
    $('copy-id').textContent = 'Copied';
    setTimeout(() => { $('copy-id').textContent = 'Copy'; }, 1500);
  } catch { /* the id stays selectable */ }
});
$('s-blocked').addEventListener('click', () => {
  showTab('help');
  document.getElementById('blocked-card')?.scrollIntoView({ block: 'start' });
});
$('all-viewers').addEventListener('click', () => showTab('viewers'));
$('open-console').addEventListener('click', () => showTab('help'));
$('side-update').addEventListener('click', () => showTab('settings'));
$('licenses').addEventListener('click', () => {
  const close = () => { scrim.remove(); document.removeEventListener('keydown', onKey, true); };
  const onKey = (e) => { if (e.key === 'Escape') close(); };
  const text = el('pre', { tabindex: '0', 'aria-label': 'Licences' }, 'Loading');
  invoke('licenses').then((t) => { text.textContent = t; }, (err) => { text.textContent = String(err); });
  const scrim = el('div', { class: 'ask-scrim', onclick: (e) => { if (e.target === scrim) close(); } },
    el('div', { class: 'card ask licenses', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Open-source licences' },
      el('h2', {}, 'Open-source licences'),
      text,
      el('div', { class: 'acts' }, el('button', { onclick: close }, 'Close'))));
  document.addEventListener('keydown', onKey, true);
  document.body.append(scrim);
});
$('open-source').addEventListener('click', () => invoke('open_source').catch((err) => ask(String(err), { title: 'Could not open the source', cancel: false })));
if (LINUX) $('autostart-label').textContent = 'Start on sign-in';
$('autostart').addEventListener('change', async (e) => {
  try { e.target.checked = await invoke('set_autostart', { on: e.target.checked }); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: LINUX ? 'Could not change start on sign-in' : 'Could not change start with Windows', cancel: false }); }
});
$('start-steamvr').addEventListener('change', (e) => {
  const on = e.target.checked;
  inTurn(async () => {
    const next = structuredClone(integ);
    next.steamvr.enabled = on;
    try { integ = await invoke('set_integrations', { integrations: next }); }
    catch (err) { e.target.checked = !on; ask(String(err), { title: 'Could not change start with SteamVR', cancel: false }); }
    renderInteg();
  });
});
/** The copy of the stats on the website. */
function renderSync(s) {
  const time = (ms) => new Date(ms).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
  $('sync-on').checked = !!s?.on;
  $('sync-ask').hidden = !s?.ask;
  if (s?.ask) $('sync-from').textContent = `The website has a copy from ${s.ask[0]}, ${time(s.ask[1])}`;
  const text = !s ? '' : s.error ? s.error : !s.on || s.ask ? '' : s.busy ? 'Syncing…' : s.at ? `Last synced ${time(s.at)}` : 'Waiting for the server';
  $('sync-row').hidden = !text;
  $('sync-state').textContent = text;
  $('sync-state').className = s?.error ? 'warn' : 'dim';
}
$('sync-on').addEventListener('change', async (e) => {
  const on = e.target.checked;
  // The box follows what the bridge says.
  e.target.checked = !on;
  if (on && !(await ask('Your account keeps your SPS stats, pregnancy, vore, kinks and Body page, also the names in them. You can delete the copy on the website.', { title: 'Sync to the website?', ok: 'Turn on' }))) return;
  invoke('set_sync', { on });
});
for (const [id, website] of [['sync-pc', false], ['sync-site', true]]) {
  $(id).addEventListener('click', () => invoke('pick_sync', { website }));
}
$('start-in-tray').addEventListener('change', async (e) => {
  try { e.target.checked = await invoke('set_start_in_tray', { on: e.target.checked }); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: 'Could not change start in tray', cancel: false }); }
});
$('quit-on-close').addEventListener('change', async (e) => {
  try { e.target.checked = !(await invoke('set_quit_on_close', { on: !e.target.checked })); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: 'Could not change what closing does', cancel: false }); }
});
$('unpair').addEventListener('click', async () => {
  if (!(await ask('Viewers can\'t reach this PC until you pair again.', { title: 'Unpair this PC?', ok: 'Unpair', danger: true }))) return;
  await invoke('unpair');
  await refresh();
});

$('pair-code').addEventListener('input', (e) => { e.target.value = e.target.value.toUpperCase(); });
$('pair-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const button = $('pair-button');
  const error = $('pair-error');
  error.hidden = true;
  button.disabled = true;
  button.textContent = 'Pairing';
  try {
    await invoke('pair_device', { server: $('pair-server').value.trim(), code: $('pair-code').value });
    $('pair-code').value = '';
    await refresh();
    showTab('home');
  } catch (err) {
    error.textContent = String(err);
    error.hidden = false;
  } finally {
    button.disabled = false;
    button.textContent = 'Pair';
  }
});

// --- integrations ---------------------------------------------------------
// The settings come from Rust (`snapshot.integrations`, then each save's reply). The page is
// rebuilt only when they change, so typing is not interrupted by status updates.

let integ = null;
let integKey = '';

function showIntegError(err) {
  $('integ-error').textContent = err ? String(err) : '';
  $('integ-error').hidden = !err;
}

// One after the other: each change starts from what the one before it saved.
let saving = Promise.resolve();
const inTurn = (run) => (saving = saving.then(run).catch(showIntegError));

const saveInteg = (change) => inTurn(async () => {
  try {
    const next = structuredClone(integ);
    change(next);
    integ = await invoke('set_integrations', { integrations: next });
    showIntegError(null);
  } catch (err) { showIntegError(err); }
  renderInteg();
});

const integCall = (cmd, args) => inTurn(async () => {
  try {
    integ = await invoke(cmd, args);
    showIntegError(null);
  } catch (err) { showIntegError(err); }
  renderInteg();
});

/** Says what a button does when you point at it. */
function tip(button, text) {
  button.title = text;
  return button;
}

/** A row's name. `[name, hint]` puts a short line under it, for names that need one. */
function rowName(title) {
  const [name, hint] = [title].flat();
  return [name, el('span', { class: 'dim' }, name, hint ? el('span', { class: 'hint' }, hint) : '')];
}

function toggle(title, hint, on, set) {
  const input = el('input', { type: 'checkbox', onchange: (e) => saveInteg((i) => set(i, e.target.checked)) });
  input.checked = on;
  return el('label', { class: 'row switch' },
    el('span', {}, title, hint ? el('span', { class: 'hint' }, hint) : ''), input, el('span', { class: 'knob' }));
}

function textRow(title, value, set, attrs = {}) {
  const [name, label] = rowName(title);
  const input = el('input', { type: 'text', spellcheck: 'false', 'aria-label': name, ...attrs,
    onchange: (e) => saveInteg((i) => set(i, e.target.value.trim())) });
  input.value = value ?? '';
  return el('div', { class: 'row' }, label, input);
}

function numberRow(title, value, min, max, set, unit = '') {
  const [name, label] = rowName(title);
  const input = el('input', { type: 'number', min: String(min), max: String(max), 'aria-label': name,
    onchange: (e) => {
      const n = Math.round(Number(e.target.value));
      // Emptied: it stays what it was, instead of the smallest.
      if (!e.target.value || !Number.isFinite(n)) return renderInteg();
      saveInteg((i) => set(i, Math.min(max, Math.max(min, n))));
    } });
  input.value = String(value);
  return el('div', { class: 'row' }, label,
    el('span', { class: 'num' }, input, unit ? el('span', { class: 'dim' }, unit) : ''));
}

function selectRow(title, value, options, set) {
  const [name, label] = rowName(title);
  const select = el('select', { 'aria-label': name, onchange: (e) => saveInteg((i) => set(i, e.target.value)) },
    ...options.map(([v, label]) => el('option', { value: v }, label)));
  select.value = value;
  return el('div', { class: 'row' }, label, select);
}

function liveRow(title, id) {
  const [, label] = rowName(title);
  return el('div', { class: 'row' }, label, el('span', { id, class: 'ellipsis' }, '-'));
}

function card(...rows) {
  return el('div', { class: 'card rows' }, ...rows.filter(Boolean));
}

const folds = new Map();
/** What only matters when Nyamote didn't find something by itself. Folded, unless it is needed (`need`) or was opened. */
function advanced(key, need, ...rows) {
  const box = el('details', { class: 'adv' }, el('summary', { onclick: () => folds.set(key, !box.open) }, 'Advanced'), ...rows.filter(Boolean));
  box.open = folds.get(key) ?? !!need;
  return box;
}

/** A card that never folds. */
function flat(c) {
  c.classList.add('flat');
  return c;
}

/** The cards of an integration with each part's settings folded under its switch or title. The first card stays as it is,
 *  and so does what needs attention or must be quick to reach (`warn`, `keep`). */
function folded(group, cards) {
  return cards.filter(Boolean).map((c, n) => {
    const [head, ...rest] = c.children;
    if (!n || c.classList.contains('flat')) return c;
    const name = head.querySelector('span')?.firstChild?.textContent || head.firstChild.textContent, key = `${group}-${name}`;
    // Just switched on: show what there is to set.
    head.addEventListener('change', (e) => { if (e.target.checked) folds.set(key, true); }, true);
    const inside = rest.filter((r) => !r.matches('.warn, .keep') && (r.matches('details') || !r.querySelector('.warn')));
    if (inside.length < 2) return c;
    const box = el('details', { class: 'adv part' }, el('summary', { 'aria-label': `${name} settings`, onclick: () => folds.set(key, !box.open) }, 'Settings'), ...inside);
    box.open = folds.get(key) ?? false;
    c.append(box);
    return c;
  });
}


/** The Pulsoid token: saved sealed on this PC, never shown again. */
function pulsoidRows(hr) {
  const tokenInput = el('input', { type: 'password', placeholder: 'Pulsoid token', autocomplete: 'off' });
  return [
    el('div', { class: 'row field' },
      el('span', { class: 'dim' }, hr.pulsoid_token != null ? 'Token saved' : 'No token'),
      el('span', { class: 'num' }, tokenInput,
        el('button', { class: 'small', onclick: () => tokenInput.value.trim() && integCall('set_pulsoid_token', { token: tokenInput.value.trim() }) }, 'Save'),
        hr.pulsoid_token != null && el('button', { class: 'small danger', onclick: () => integCall('set_pulsoid_token', { token: '' }) }, 'Forget'))),
    el('div', { class: 'row' },
      el('span', { class: 'hint' }, 'Make one at pulsoid.net/ui/keys with the data:heart_rate:read scope. Needs Pulsoid BRO or its trial. Stays on this PC.'),
      el('button', { class: 'small', onclick: () => invoke('open_pulsoid_keys').catch(showIntegError) }, 'Get token')),
  ];
}

/** The HypeRate device ID and API key. The key is saved sealed on this PC, never shown again. */
function hyperateRows(hr) {
  const key = el('input', { type: 'password', placeholder: 'API key', autocomplete: 'off', 'aria-label': 'HypeRate API key' });
  return [
    textRow('Device ID', hr.hyperate_id, (n, v) => { n.heart_rate.hyperate_id = v; }, { placeholder: 'Shown in the HypeRate app' }),
    el('div', { class: 'row field' },
      el('span', { class: 'dim' }, hr.hyperate_key != null ? 'Key saved' : 'No key'),
      el('span', { class: 'num' }, key,
        el('button', { class: 'small', onclick: () => key.value.trim() && integCall('set_hyperate_key', { key: key.value.trim() }) }, 'Save'),
        hr.hyperate_key != null && el('button', { class: 'small danger', onclick: () => integCall('set_hyperate_key', { key: '' }) }, 'Forget'))),
    el('div', { class: 'row' },
      el('span', { class: 'hint' }, 'HypeRate gives out keys on request. Stays on this PC.'),
      el('button', { class: 'small', onclick: () => invoke('open_hyperate_keys').catch(showIntegError) }, 'Get key')),
  ];
}

// --- parameter picker -------------------------------------------------------
// The parameters of the avatar worn now or last, asked from the bridge (never the server) when Integrations opens,
// when the avatar changes while it is open, and when the picker opens.

const PICK_SHOWN = 200;
let avatarParams = []; // { name, kind, writable, sensor }
let paramsKey = '';
const avatarKey = () => JSON.stringify([avId(), avatarNow()?.param_count ?? 0]);

async function loadParams() {
  paramsKey = avatarKey();
  try { avatarParams = await invoke('avatar_params') ?? []; } catch { avatarParams = []; }
  // Redraw for the "not on this avatar" notes, unless the wearer is typing in the pane.
  if (!$('integ-detail').contains(document.activeElement)) renderInteg();
}

/** Opens the list. Resolves the picked name, '' for "find it automatically", or null when closed. */
async function pickParam({ title, value = '', auto = '', none = false, fits = () => true, sensor = null, skip = [] }) {
  await loadParams();
  document.querySelector('.ask-scrim')?.dispatchEvent(new Event('cancel'));
  const all = avatarParams.filter((p) => fits(p) && (p.name === value || !skip.includes(p.name)));
  if (sensor) all.sort((a, b) => (b.sensor === sensor) - (a.sensor === sensor));
  return new Promise((resolve) => {
    const done = (answer) => {
      scrim.remove();
      document.removeEventListener('keydown', onKey, true);
      resolve(answer);
    };
    const onKey = (e) => { if (e.key === 'Escape') { e.preventDefault(); done(null); } };
    const list = el('div', { class: 'pick-list' });
    const search = el('input', { type: 'text', spellcheck: 'false', maxlength: '128', placeholder: 'Search, or type a name', 'aria-label': 'Search parameters',
      oninput: () => draw(),
      onkeydown: (e) => {
        if (e.key === 'Enter' && search.value.trim()) { e.preventDefault(); list.querySelector('button')?.click(); }
      } });
    const row = (name, note, answer, on) => el('button', { class: on ? 'on' : '', onclick: () => done(answer) },
      el('span', { class: 'mono' }, name), note && el('span', { class: 'hint' }, note));
    const draw = () => {
      const typed = search.value.trim();
      const q = typed.toLowerCase();
      const found = all.filter((p) => p.name.toLowerCase().includes(q));
      const known = avatarParams.some((p) => p.name === typed);
      list.replaceChildren(...[
        auto && !q && row(auto, 'Automatic', '', !value),
        none && !q && row('Nothing', 'Leave it alone', NOTHING, value === NOTHING),
        ...found.slice(0, PICK_SHOWN).map((p) => row(p.name, `${sensor && p.sensor === sensor ? 'Suggested · ' : ''}${p.kind}`, p.name, p.name === value)),
        found.length > PICK_SHOWN && el('p', { class: 'hint' }, `${found.length - PICK_SHOWN} more. Search to find them.`),
        typed && !known && row(`Use "${typed}"`, avId() ? 'Not on this avatar' : '', typed, false),
        !found.length && !typed && el('p', { class: 'hint' }, avId() ? 'No parameters on this avatar fit.' : 'Put on an avatar to see its parameters, or type a name.'),
        !found.length && typed && known && el('p', { class: 'hint' }, 'That parameter can\'t be used here.'),
      ].filter(Boolean));
    };
    const scrim = el('div', { class: 'ask-scrim', onclick: (e) => { if (e.target === scrim) done(null); } },
      el('div', { class: 'card ask pick', role: 'dialog', 'aria-modal': 'true', 'aria-label': title },
        el('h2', {}, title),
        avId() && el('p', {}, `${none ? 'Only for' : 'Parameters on'} ${avatarNow().name || (status.avatar_id ? 'the avatar you wear' : 'the avatar you wore last')}`),
        search, list,
        el('div', { class: 'acts' }, el('button', { onclick: () => done(null) }, 'Cancel'))));
    scrim.addEventListener('cancel', () => done(null));
    document.addEventListener('keydown', onKey, true);
    document.body.append(scrim);
    draw();
    search.focus();
  });
}

/** One of the avatars the website knows, as { id, name }, or null when closed. Asked only when this opens. */
function pickAvatar(title, skip = []) {
  document.querySelector('.ask-scrim')?.dispatchEvent(new Event('cancel'));
  return new Promise((resolve) => {
    let all = null, wrong = '';
    const done = (answer) => {
      scrim.remove();
      document.removeEventListener('keydown', onKey, true);
      resolve(answer);
    };
    const onKey = (e) => { if (e.key === 'Escape') { e.preventDefault(); done(null); } };
    const list = el('div', { class: 'pick-list' });
    const search = el('input', { type: 'text', spellcheck: 'false', maxlength: '128', placeholder: 'Search', 'aria-label': 'Search avatars', oninput: () => draw(),
      onkeydown: (e) => { if (e.key === 'Enter' && search.value.trim()) { e.preventDefault(); list.querySelector('button')?.click(); } } });
    const note = (text) => el('p', { class: 'hint' }, text);
    const draw = () => {
      if (!all) return list.replaceChildren(note(wrong || 'Loading'));
      const q = search.value.trim().toLowerCase(), found = all.filter((a) => a.name.toLowerCase().includes(q));
      list.replaceChildren(...found.slice(0, PICK_SHOWN).map((a) => el('button', { onclick: () => done(a) }, el('span', {}, a.name || 'Unnamed avatar'), a.id === status?.avatar_id && el('span', { class: 'hint' }, 'You wear it now'))),
        ...(found.length > PICK_SHOWN ? [note(`${found.length - PICK_SHOWN} more. Search to find them.`)] : []),
        ...(found.length ? [] : [note(q ? 'No avatar has that name.' : skip.length ? 'All your avatars are here already.' : 'No avatars on the website yet.')]));
    };
    const scrim = el('div', { class: 'ask-scrim', onclick: (e) => { if (e.target === scrim) done(null); } },
      el('div', { class: 'card ask pick', role: 'dialog', 'aria-modal': 'true', 'aria-label': title },
        el('h2', {}, title), el('p', {}, 'Your avatars on the website'), search, list,
        el('div', { class: 'acts' }, el('button', { onclick: () => done(null) }, 'Cancel'))));
    scrim.addEventListener('cancel', () => done(null));
    document.addEventListener('keydown', onKey, true);
    document.body.append(scrim);
    draw();
    search.focus();
    invoke('site_avatars').then((x) => { all = x.filter((a) => !skip.includes(a.id)); }, (err) => { wrong = String(err); }).then(draw);
  });
}

/** What someone picks when nothing fits. The same in `picks.rs`. */
const NOTHING = '-';

/** What is picked for `key` on the avatar shown. `all` is from before each avatar had its own. */
const pickOf = (i, key, all) => i.picks?.[avId()]?.[key] ?? all ?? '';

/** The button that shows the chosen parameter and opens the list. */
function pickButton(value, empty, opts, set) {
  const text = value === NOTHING ? 'Nothing' : value || empty;
  return el('button', { class: `small pick-btn${value && value !== NOTHING ? ' mono' : ''}`, title: text, onclick: async () => {
    const name = await pickParam({ ...opts, value });
    if (name !== null && name !== value) set(name);
  } }, text);
}

/** Why a chosen parameter does nothing right now, or ''. */
function paramNote(name) {
  return name && avId() && avatarParams.length && !avatarParams.some((p) => p.name === name) ? notOn() : '';
}

const HR_SHOW = [
  ['bpm', 'Beats per minute (int)'],
  ['ones', 'Ones digit (int)'],
  ['tens', 'Tens digit (int)'],
  ['hundreds', 'Hundreds digit (int)'],
  ['percent', '0 to 255 bpm as 0 to 1 (float)'],
  ['signed', '0 to 255 bpm as -1 to 1 (float)'],
  ['beat', 'Flips on each beat (bool)'],
  ['connected', 'Monitor connected (bool)'],
];
const MAX_HR_PARAMS = 16;

const KIND_WORD = { bool: 'a bool', int: 'an int', float: 'a float' };
const hrKind = (show) => ({ percent: 'float', signed: 'float', beat: 'bool', connected: 'bool' })[show] ?? 'int';
/** Keeps `show` when it fits the parameter's type, else the usual one for that type. */
function hrShowFor(name, show) {
  const kind = avatarParams.find((p) => p.name === name)?.kind;
  return !kind || kind === hrKind(show) ? show : { int: 'bpm', float: 'percent', bool: 'beat' }[kind];
}

/** The wearer's own avatar parameters for the heart rate, one row each. */
function hrParamRows(list) {
  const opts = { title: 'Heart rate parameter', fits: (p) => p.writable, skip: list.map((p) => p.name) };
  const rows = list.map((p, idx) => {
    const name = pickButton(p.name ?? '', 'Pick a parameter', opts, (v) => saveInteg((n) => {
      n.heart_rate.custom[idx] = { name: v, show: hrShowFor(v, p.show ?? 'bpm') };
    }));
    const kind = avatarParams.find((x) => x.name === p.name)?.kind;
    const note = paramNote(p.name) || (kind && kind !== hrKind(p.show ?? 'bpm') ? `This parameter is ${KIND_WORD[kind]}. Pick a value marked (${kind}).` : '');
    const show = el('select', { onchange: (e) => saveInteg((n) => { n.heart_rate.custom[idx].show = e.target.value; }) },
      ...HR_SHOW.map(([v, label]) => el('option', { value: v }, label)));
    show.value = p.show ?? 'bpm';
    return el('div', { class: 'row hr-param' },
      el('span', { class: 'num' }, name,
        el('button', { class: 'small danger', onclick: () => saveInteg((n) => { n.heart_rate.custom.splice(idx, 1); }) }, 'Remove')),
      show, note && el('span', { class: 'hint warn' }, note));
  });
  return [
    el('div', { class: 'row' },
      el('span', {}, 'Your own parameters', el('span', { class: 'hint' }, 'Written only if the avatar has them.')),
      list.length < MAX_HR_PARAMS && el('button', { class: 'small', onclick: async () => {
        const name = await pickParam(opts);
        if (name) saveInteg((n) => { n.heart_rate.custom = [...(n.heart_rate.custom ?? []), { name, show: hrShowFor(name, 'bpm') }]; });
      } }, 'Add parameter')),
    ...rows,
  ];
}

/** One shocker's limits. `range` is the service's [min, max] length in ms. */
function shockerCard(title, hint, c, set, range, extra) {
  return el('div', { class: 'card rows sub' },
    toggle(title, hint, c.exposed, set('exposed')),
    c.exposed && toggle('Allow shock', 'Not only vibrate and beep.', c.shock_enabled, set('shock_enabled')),
    c.exposed && numberRow('Max strength', c.max_intensity, 1, 100, set('max_intensity'), '%'),
    c.exposed && numberRow('Max length', c.max_duration_ms, range[0], range[1], set('max_duration_ms'), 'ms'),
    c.exposed && numberRow(['Cooldown', 'Shortest wait between two.'], c.cooldown_ms ?? 1000, 0, 60000, set('cooldown_ms'), 'ms'),
    extra);
}

function renderPiShock(ps) {
  const keyInput = el('input', { type: 'password', placeholder: 'API key', autocomplete: 'off' });
  const codeInput = el('input', { type: 'password', placeholder: 'Share code', autocomplete: 'off' });
  const nameInput = el('input', { type: 'text', placeholder: 'Name', spellcheck: 'false' });
  const add = () => {
    if (!codeInput.value.trim()) return;
    integCall('add_pishock_shocker', { code: codeInput.value.trim(), name: nameInput.value.trim() });
  };
  const shockers = ps.enabled ? Object.entries(ps.shockers).map(([id, p]) => {
    const set = (f) => (n, v) => { n.adult.pishock.shockers[id].caps[f] = v; };
    return shockerCard(p.caps.name || `PiShock ${id}`, p.code != null ? 'Show on your panels.' : 'No share code. Remove it and add it again.',
      p.caps, set, [1000, 15000],
      el('div', { class: 'row foot' }, el('span', { class: 'dim' }, 'Lengths are whole seconds.'),
        el('button', { class: 'small danger', onclick: async () => {
          if (await ask('Its share code is forgotten.', { title: `Remove ${p.caps.name || 'this shocker'}?`, ok: 'Remove', danger: true })) saveInteg((n) => { delete n.adult.pishock.shockers[id]; });
        } }, 'Remove')));
  }) : [];
  return [
    card(
      toggle('PiShock', 'Your API key and share codes stay on this PC.', ps.enabled, (n, v) => { n.adult.pishock.enabled = v; }),
      ps.enabled && textRow('Username', ps.username, (n, v) => { n.adult.pishock.username = v; }, { placeholder: 'PiShock.com username' }),
      ps.enabled && el('div', { class: 'row field' },
        el('span', { class: 'dim' }, ps.apikey != null ? 'Key saved' : 'No key'),
        el('span', { class: 'num' }, keyInput,
          el('button', { class: 'small', onclick: () => keyInput.value.trim() && integCall('set_pishock_key', { apikey: keyInput.value.trim() }) }, 'Save'),
          ps.apikey != null && el('button', { class: 'small danger', onclick: () => integCall('set_pishock_key', { apikey: '' }) }, 'Forget'))),
      ps.enabled && Object.keys(ps.shockers).length < 16 && el('div', { class: 'row field' },
        el('span', { class: 'dim' }, 'Add a shocker'),
        el('span', { class: 'num' }, codeInput, nameInput, el('button', { class: 'small', onclick: add }, 'Add')))),
    ...shockers,
  ];
}

// Each integration: a tile in the list and, when picked, its settings in the side pane.
// `state` gives the tile's dot and line: ok, warn (needs attention) or off.

const toysOf = (live, prefix) => (live.toys ?? []).filter((t) => t.id.startsWith(prefix));
const counterLive = (live, kind) => (live.counters ?? []).find((c) => c.kind === kind);
/** What to say about something that isn't there: with nothing worn, no avatar is missing it. */
/** The avatar worn now, or else the one worn last: to show, and to set things up. What moves the avatar needs status.avatar_id. */
const avatarNow = () => (status?.avatar_id
  ? { id: status.avatar_id, name: status.avatar_name, param_count: status.param_count, systems: status.systems, blocked: status.blocked } : status?.last_avatar ?? null);
const avId = () => avatarNow()?.id ?? null;
const notOn = () => (status?.avatar_id ? 'Not on the avatar you wear.' : 'Not on the avatar you wore last.');

const unworn = (text) => (status?.avatar_id ? text : 'Waiting for VRChat');

function counterState(cfg, live, kind) {
  if (!cfg.enabled) return ['off', 'Off'];
  const c = counterLive(live, kind);
  return c?.source ? ['ok', `${c.session} this session`] : ['warn', unworn('No sensor on this avatar')];
}

/** What XSOverlay can tell, for the integrations that are on. `quiet`: off until the wearer wants it. Same ids as `Topic` in the bridge. */
const XS_TOPICS = [
  { id: 'join', name: 'Join requests', hint: 'Someone asks to use your panel', when: () => true },
  { id: 'visit', name: 'Visitors', hint: 'Someone opens your panel', quiet: true, when: () => true },
  { id: 'pregnancy', name: 'Pregnancy', hint: 'Pregnant, week 12 and 28, labor, birth', when: (i) => i.adult.pregnancy.enabled },
  { id: 'kicks', name: 'Kicks', hint: 'Every time the belly moves', quiet: true, when: (i) => i.adult.pregnancy.enabled },
  { id: 'speech', name: 'Cumming', hint: 'A phrase that counted, or why not', when: (i) => i.speech.enabled && cumUsed(i) },
  { id: 'sps', name: 'SPS stats', hint: 'Thrusts, time and records after a session', when: (i) => i.adult.sps.enabled },
  { id: 'vore', name: 'Vore', hint: 'Eaten, let out, digested, and who asks', when: (i) => i.adult.vore.enabled },
  { id: 'kinks', name: 'Kinks', hint: 'What viewers do on your Kinks card', when: (i) => !!i.adult.kink?.enabled },
  { id: 'shocks', name: 'Shocks', hint: 'What a viewer sent to your shocker', when: (i) => i.adult.openshock.enabled || i.adult.pishock.enabled || i.adult.shock_button.enabled },
  { id: 'toys', name: 'Toys', hint: 'Connected, disconnected, viewers start using them', when: (i) => i.adult.toys.enabled || i.adult.lovense.enabled },
  { id: 'estim', name: 'E-stim', hint: 'Connected, disconnected, low battery, viewers start using it', when: (i) => i.adult.coyote.enabled },
  { id: 'vest', name: 'Haptic vest', hint: 'Connected, disconnected, viewers start touching it', when: (i) => i.vest.enabled },
  { id: 'locks', name: 'Locks', hint: 'Viewers changed the time on your lock', when: (i) => i.adult.chaster.enabled || i.adult.emlalock.enabled },
  { id: 'heart_rate', name: 'Heart rate', hint: 'Monitor connected or lost', when: (i) => i.heart_rate.enabled },
  { id: 'music', name: 'Music', hint: 'Every new song', quiet: true, when: (i) => i.music.enabled },
  { id: 'sleep', name: 'Sleep', hint: 'Asleep or awake, without a sound', when: (i) => i.sleep.enabled },
  { id: 'leash', name: 'Leash', hint: 'Someone pulls your leash', quiet: true, when: (i) => i.leash.enabled },
  { id: 'counters', name: 'Counters', hint: 'Headpats, boops and thrusts at 10, 25, 50, 100 and every 100', when: (i) => i.counters.headpat.enabled || i.counters.boop.enabled || i.adult.thrust.enabled },
];

/** What is missing before the vest works. */
function vestText(v, live) {
  if (live.vest === 'ready') return 'Connected';
  if (v.kind === 'owo') return 'Looking for the OWO app';
  return live.vest === 'no_vest' ? 'No vest in bHaptics Player' : 'bHaptics Player is not running';
}

function vestCards(i, live) {
  const v = i.vest, set = (key) => (n, x) => { n.vest[key] = x; };
  const main = card(
    toggle('Haptic vest', 'Viewers can touch it on panels with the Haptic vest switch on.', v.enabled, set('enabled')),
    v.enabled && selectRow('Vest', v.kind, [['bhaptics', 'bHaptics (TactSuit)'], ['owo', 'OWO Skin']], (n, x) => {
      n.vest.kind = x;
      // An OWO uses electric pulses, so these need their yes again.
      if (x === 'owo') n.vest.close = n.height.spurt_vest = false;
    }),
    v.enabled && v.kind === 'owo' && textRow('Address', v.owo_address, set('owo_address'), { placeholder: 'Found by itself' }),
    v.enabled && numberRow('Max strength', v.max_level, 0, 100, set('max_level'), '%'),
    v.enabled && v.kind === 'owo' && el('p', { class: 'hint warn foot-note' }, 'Electric pulses. Calibrate it in the OWO app first, and start low.'),
    v.enabled && liveRow('Status', 'live-vest'),
    v.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'A short touch on your chest'),
      el('button', { class: 'small', ...(live.vest === 'ready' ? {} : { disabled: '' }), onclick: () => invoke('vest_test').catch(showIntegError) }, 'Try it')));
  if (!v.enabled) return [main];
  const needs = (on, what) => on ? '' : ` Needs ${what}.`;
  // Electric pulses that come by themselves need one clear yes.
  const owo = v.kind === 'owo', others = !owo || v.owo_others;
  const pulses = (title, hint, key, ask1) => {
    const input = el('input', { type: 'checkbox', onchange: async (e) => {
      const on = e.target.checked;
      if (on && !await ask('Electric pulses, at any moment. Safety mode stops it.', { title: ask1, ok: 'Turn on', danger: true })) return renderInteg();
      await saveInteg((n) => { n.vest[key] = on; });
    } });
    input.checked = v[key];
    return el('label', { class: 'row switch' }, el('span', {}, title, el('span', { class: 'hint' }, hint)), input, el('span', { class: 'knob' }));
  };
  return [main, card(el('div', { class: 'row head' }, 'Also feel'),
    owo ? pulses('Kicks', `Contractions too, in your belly.${needs(i.adult.pregnancy.enabled, 'Pregnancy')}`, 'owo_kicks', 'Let kicks set off your vest?')
      : toggle('Kicks', `Contractions too, in your belly.${needs(i.adult.pregnancy.enabled, 'Pregnancy')}`, v.kicks, set('kicks')),
    toggle('My heartbeat', `On your chest.${needs(i.heart_rate.enabled, 'Heart Rate')}`, v.heart, set('heart')),
    owo && pulses('Avatar touches', 'Pick which ones after you turn it on.', 'owo_others', 'Let other avatars set off your vest?'),
    others && toggle('Headpats and boops', `On your shoulders and chest.${needs(i.counters.headpat.enabled || i.counters.boop.enabled, 'a headpat or boop counter')}`, v.touches, set('touches')),
    others && toggle('SPS depth', `Low in your belly.${needs(i.adult.sps.enabled || i.adult.thrust.enabled, 'SPS stats')}`, v.deep, set('deep')),
    owo ? pulses('Close to finishing', `Heavy pulses low down.${needs(i.adult.sps.enabled || i.adult.arousal?.enabled, 'SPS stats or Z Arousal')}`, 'close', 'Let getting close set off your vest?')
      : toggle('Close to finishing', `Heavy pulses low down.${needs(i.adult.sps.enabled || i.adult.arousal?.enabled, 'SPS stats or Z Arousal')}`, v.close, set('close')),
    others && toggle('Vore struggles', `In your belly.${needs(i.adult.vore.enabled, 'Vore')}`, i.adult.vore.vest, (n, x) => { n.adult.vore.vest = x; }),
    others && toggle('Hugs', `From avatars nearby, all around you.${needs(i.nearby.enabled, 'Avatar Comms')}`, i.nearby.hug, (n, x) => { n.nearby.hug = x; }),
    owo ? pulses('Kinks', `Pumps, treats and being locked up.${needs(i.adult.kink?.enabled, 'Kinks')}`, 'owo_kinks', 'Let viewers set off your vest with Kinks?')
      : toggle('Kinks', `Pumps, treats and being locked up.${needs(i.adult.kink?.enabled, 'Kinks')}`, v.kinks, set('kinks')),
    v.kind === 'bhaptics' && el('p', { class: 'hint foot-note' }, 'Touches in VRChat come from bHaptics Player itself.'))];
}

/** The preset for the night belongs to the avatar worn now. */
function sleepLook(s, look) {
  const av = avId();
  if (!av) { s.look = look; return; }
  s.looks = { ...s.looks };
  if (look) s.looks[av] = look; else { delete s.looks[av]; s.look = null; }
}

/** The page for the wrist: any overlay app can pin its window to a hand. */
function wristCard(x) {
  const copy = async (e) => {
    const b = e.currentTarget;
    try { await navigator.clipboard.writeText(await invoke('wrist_address', { fresh: false })); b.textContent = 'Copied'; } catch { b.textContent = 'Could not copy'; }
    setTimeout(() => { b.textContent = 'Copy address'; }, 1500);
  };
  return card(
    toggle('Wrist page', 'A small page with sharing, presets and join requests.', x.wrist, (n, v) => { n.xsoverlay.wrist = v; }),
    x.wrist && status?.wrist === false && el('div', { class: 'row warn' }, 'Another program uses its port. Close it, then switch this off and on.'),
    x.wrist && el('div', { class: 'row field' }, el('span', { class: 'hint' }, 'Open it, then pin that window to your wrist in XSOverlay.'),
      el('span', { class: 'num' },
        el('button', { class: 'small', onclick: () => invoke('open_wrist').catch(showIntegError) }, 'Open'),
        el('button', { class: 'small', onclick: copy }, 'Copy address'))),
    x.wrist && el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Works on this PC only. Someone knows the address?'),
      el('button', { class: 'small', onclick: () => invoke('wrist_address', { fresh: true }).catch(showIntegError) }, 'New address')));
}

const INTEGS = [
  { id: 'streaming', name: 'Streaming', group: 'info',
    on: (i) => !!i.streaming?.enabled,
    state: streamPage.state,
    cards: streamPage.cards },
  { id: 'music', name: 'Media Detection', group: 'info',
    on: (i) => i.music.enabled,
    state: (i, live) => !i.music.enabled ? ['off', 'Off'] : ['ok', live.track ? [live.track.title, live.track.artist].filter(Boolean).join(' - ') : 'Nothing playing'],
    cards: (i) => [card(
      toggle('Media Detection', LINUX ? 'Shows the song you play on your panels.' : 'Shows the song you play on your panels', i.music.enabled, (n, v) => { n.music.enabled = v; }),
      i.music.enabled && toggle('Include Spotify', 'What you play in the Spotify app.',
        i.music.allow_spotify ?? true, (n, v) => { n.music.allow_spotify = v; }),
      i.music.enabled && toggle('Include Browsers', 'What you play on a website.',
        i.music.allow_browsers, (n, v) => { n.music.allow_browsers = v; }),
      i.music.enabled && liveRow('Playing', 'live-track'))] },
  { id: 'heart_rate', name: 'Heart Rate', group: 'avatar',
    on: (i) => i.heart_rate.enabled,
    state: (i, live) => {
      if (!i.heart_rate.enabled) return ['off', 'Off'];
      if (i.heart_rate.source === 'pulsoid' && i.heart_rate.pulsoid_token == null) return ['warn', 'No Pulsoid token'];
      if (i.heart_rate.source === 'hyperate' && i.heart_rate.hyperate_key == null) return ['warn', 'No HypeRate key'];
      if (i.heart_rate.source === 'hyperate' && !i.heart_rate.hyperate_id) return ['warn', 'No device ID'];
      return live.heart_rate ? ['ok', `${live.heart_rate} bpm`] : ['warn', 'Not connected'];
    },
    cards: (i) => [card(
      toggle('Heart Rate', 'From a Bluetooth strap or watch, Pulsoid or HypeRate', i.heart_rate.enabled, (n, v) => { n.heart_rate.enabled = v; }),
      i.heart_rate.enabled && selectRow('Source', i.heart_rate.source ?? 'bluetooth',
        [['bluetooth', 'Bluetooth'], ['pulsoid', 'Pulsoid'], ['hyperate', 'HypeRate']], (n, v) => { n.heart_rate.source = v; }),
      ...(i.heart_rate.enabled && i.heart_rate.source === 'pulsoid' ? pulsoidRows(i.heart_rate) : []),
      ...(i.heart_rate.enabled && i.heart_rate.source === 'hyperate' ? hyperateRows(i.heart_rate) : []),
      i.heart_rate.enabled && (i.heart_rate.source ?? 'bluetooth') === 'bluetooth' && textRow('Device name', i.heart_rate.device, (n, v) => { n.heart_rate.device = v; }, { placeholder: 'First one found' }),
      i.heart_rate.enabled && toggle('Send to avatar', 'Writes the common heart rate parameters',
        i.heart_rate.avatar_params, (n, v) => { n.heart_rate.avatar_params = v; }),
      ...(i.heart_rate.enabled ? hrParamRows(i.heart_rate.custom ?? []) : []),
      i.heart_rate.enabled && liveRow('Heart rate', 'live-bpm'))] },
  { id: 'xsoverlay', name: 'XSOverlay', group: 'headset', windows: true,
    on: (i) => i.xsoverlay.enabled,
    state: (i) => i.xsoverlay.enabled ? ['ok', 'Shows your news in VR'] : ['off', 'Off'],
    cards: (i) => [
      card(
        toggle('XSOverlay', 'Shows notifications in XSOverlay. Warnings always show.', i.xsoverlay.enabled, (n, v) => { n.xsoverlay.enabled = v; }),
        i.xsoverlay.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'See if it works'),
          el('button', { class: 'small', onclick: () => invoke('test_overlay').catch(showIntegError) }, 'Test'))),
      wristCard(i.xsoverlay),
      i.xsoverlay.enabled && card(
        ...XS_TOPICS.filter((t) => t.when(i)).map((t) => toggle(t.name, t.hint, i.xsoverlay.topics?.[t.id] ?? !t.quiet,
          (n, v) => { n.xsoverlay.topics = { ...n.xsoverlay.topics, [t.id]: v }; })),
        el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Turn on more integrations to see their notifications here.'))),
    ].filter(Boolean) },
  { id: 'sleep', name: 'Oyasumi Sleep', group: 'headset', windows: true,
    on: (i) => i.sleep.enabled,
    state: (i, live) => !i.sleep.enabled ? ['off', 'Off'] : !live.oyasumi ? ['warn', 'OyasumiVR not running'] : ['ok', live.asleep ? 'Asleep' : 'Awake'],
    cards: (i) => [card(
      toggle('Oyasumi Sleep', 'Follows OyasumiVR\'s sleep mode on its own', i.sleep.enabled, (n, v) => { n.sleep.enabled = v; }),
      i.sleep.enabled && toggle('Show on panels', 'Viewers see your Awake or Asleep status', i.sleep.show_on_panel, (n, v) => { n.sleep.show_on_panel = v; }),
      i.sleep.enabled && selectRow('When asleep', i.sleep.on_sleep,
        [['stop', 'Stop sharing'], ['look', 'Use a preset'], ['nothing', 'Do nothing']], (n, v) => { n.sleep.on_sleep = v; }),
      i.sleep.enabled && i.sleep.on_sleep === 'look' && selectRow('Preset', String(i.sleep.looks?.[avId()] ?? i.sleep.look ?? ''),
        [['', 'Pick a preset'], ...(status?.looks ?? []).map((l) => [String(l.id), `${l.name} (${l.panel})`])],
        (n, v) => { sleepLook(n.sleep, v ? Number(v) : null); }),
      i.sleep.enabled && i.sleep.on_sleep === 'look' && el('p', { class: 'hint foot-note' }, 'Each avatar keeps its own.'),
      i.sleep.enabled && i.sleep.on_sleep === 'stop' && toggle('Resume on wake', 'You share again when you wake up.', i.sleep.resume_on_wake, (n, v) => { n.sleep.resume_on_wake = v; }),
      i.sleep.enabled && liveRow('Oyasumi\'s Status', 'live-asleep'))] },
  { id: 'leash', name: 'OSCLeash', group: 'avatar',
    on: (i) => i.leash.enabled,
    state: (i, live) => !i.leash.enabled ? ['off', 'Off'] : status?.avatar_id && !live.leash && !live.apps?.oscleash ? ['warn', 'No leash on this avatar'] : ['ok', live.apps?.oscleash ? (live.leashed ? 'Pulled by OSCLeash' : 'The OSCLeash app walks you') : live.leashed ? 'Pulling' : 'Ready'],
    cards: (i, live) => [card(
      toggle('OSCLeash', 'No OSCLeash app needed. If it runs, it walks you instead :3',
        i.leash.enabled, (n, v) => { n.leash.enabled = v; }),
      i.leash.enabled && numberRow('Top speed', i.leash.strength, 1, 100, (n, v) => { n.leash.strength = v; }, '%'),
      i.leash.enabled && numberRow(['Slack', 'How far the leash stretches before you walk.'], i.leash.deadzone, 0, 90, (n, v) => { n.leash.deadzone = v; }, '%'),
      i.leash.enabled && numberRow(['Run past', 'You run when it stretches further.'], i.leash.run ?? 70, 1, 100, (n, v) => { n.leash.run = v; }, '%'),
      i.leash.enabled && liveRow('Status', 'live-leash'),
      i.leash.enabled && advanced('leash', avId() && !live.leash,
        foundRow('Leash', { key: 'leash', all: i.leash.param, found: live.leash, title: 'Which leash pulls you', fits: (p) => p.kind === 'bool' && p.name.endsWith('_IsGrabbed') })))] },
  { id: 'height', name: 'Height', group: 'avatar',
    on: (i) => i.height.enabled,
    state: (i, live) => {
      if (!i.height.enabled) return ['off', 'Off'];
      const h = live.height ?? {};
      return h.meters ? ['ok', `${meters(h.meters)} m`] : ['warn', 'Waiting for VRChat'];
    },
    cards: heightCards },
  { id: 'speech', name: 'Speech recognition', group: 'info',
    on: (i) => i.speech.enabled,
    state: (i, live) => {
      if (!i.speech.enabled) return ['off', 'Off'];
      const packs = [live.speech?.pack, i.speech.second && i.speech.second !== i.speech.lang && live.speech?.pack2].filter(Boolean);
      const coming = packs.find((p) => p.is === 'downloading');
      if (coming) return ['ok', packText(coming)];
      if (!packs.length || packs.some((p) => p.is !== 'ready')) return ['warn', 'Needs the language pack'];
      if (!i.height.voice && !cumUsed(i) && !(i.chatbox.enabled && i.chatbox.captions) && !(i.adult.kink?.enabled && i.adult.kink.words.on)) return ['warn', 'Not used yet'];
      return ['ok', live.height?.state?.is === 'listening' || live.caption?.state?.is === 'listening' || live.kink?.ear?.is === 'listening' || live.speech?.state?.is === 'listening' ? 'Listening' : 'Ready'];
    },
    cards: voiceCards },
  { id: 'chatbox', name: 'Chatbox', group: 'info',
    on: (i) => i.chatbox.enabled,
    state: (i) => {
      if (!i.chatbox.enabled) return ['off', 'Off'];
      const { sps, vore, pregnancy: { enabled, plan } } = i.adult, preg = enabled && plan.run;
      const n = [i.speech.enabled && i.chatbox.captions, i.chatbox.changes, sps.enabled && sps.chatbox, vore.enabled && vore.chatbox, preg && plan.chat_events, preg && plan.chat_week].filter(Boolean).length;
      return n ? ['ok', plural(n, 'line on', 'lines on')] : ['warn', 'Not used yet'];
    },
    cards: chatboxCards },
  { id: 'counters', name: 'Counters', group: 'avatar',
    on: (i) => i.counters.headpat.enabled || i.counters.boop.enabled,
    state: (i, live) => {
      const on = [['headpat', 'headpat', 'headpats'], ['boop', 'boop', 'boops']].filter(([k]) => i.counters[k].enabled);
      if (!on.length) return ['off', 'Off'];
      const found = on.map(([k, one, many]) => [counterLive(live, k), one, many]).filter(([c]) => c?.source);
      return found.length ? ['ok', found.map(([c, one, many]) => count(c.session, one, many)).join(', ')] : ['warn', unworn('No sensor on this avatar')];
    },
    cards: (i, live) => [
      counterCard('headpat', 'Headpats', 'Counts them from a sensor on your avatar.', i.counters.headpat, (n) => n.counters.headpat, live),
      counterCard('boop', 'Boops', 'Counts them from a sensor on your avatar.', i.counters.boop, (n) => n.counters.boop, live)] },
  { id: 'vest', name: 'Haptic vest', group: 'avatar',
    on: (i) => i.vest.enabled,
    state: (i, live) => !i.vest.enabled ? ['off', 'Off'] : live.vest === 'ready' ? ['ok', 'Connected'] : ['warn', vestText(i.vest, live)],
    cards: vestCards },

  { id: 'robot', name: 'Robot support', group: 'avatar',
    on: (i) => !!i.robot?.enabled,
    state: robotState,
    cards: robotCards },

  { id: 'sweat', name: 'Sweat', group: 'avatar',
    on: (i) => !!i.sweat?.enabled,
    state: sweatPage.state,
    cards: sweatPage.cards },

  { id: 'nearby', name: 'Avatar Comms', group: 'avatar',
    on: (i) => i.nearby.enabled,
    state: (i, live) => !i.nearby.enabled ? ['off', 'Off'] : live.nearby?.ready ? ['ok', 'Ready'] : ['warn', status?.avatar_id ? 'Not on this avatar' : 'Waiting for VRChat'],
    cards: (i) => {
      const n = i.nearby, set = (f) => (s, v) => { s.nearby[f] = v; };
      const main = card(toggle('Avatar Comms', 'Your avatar talks to other Nyamote avatars.', n.enabled, set('enabled')),
        n.enabled && el('p', { class: 'hint foot-note' }, 'Needs "Talk to other avatars" from our Unity package, on both avatars.'));
      if (!n.enabled) return [main];
      return [main,
        card(toggle('Vore', 'You both know who got eaten, let out or digested.', n.vore, set('vore')),
          n.vore && toggle('Digest me', 'You get digested at the end, instead of let out.', n.digest, set('digest')),
          n.vore && !(i.adult.vore.enabled && i.adult.vore.eaten.on) && openRow('vore', false, 'Vore')),
        card(toggle('Finishing inside', `How much and your species go to them, and theirs to you.${i.adult.sps.enabled ? '' : ' Needs SPS stats.'}`, n.finish, set('finish'))),
        ...(n.finish ? [carryCard(i)] : []),
        card(toggle('Tell my name', 'Anyone close with a matching avatar could read it.', n.name, set('name')),
          el('p', { class: 'hint foot-note' }, 'Only when you eat someone, get eaten or have sex.'),
          i.adult.pregnancy.enabled && i.adult.pregnancy.plan.people ? null : el('p', { class: 'hint foot-note' }, 'To know theirs, turn on "Save who was there" in Pregnancy.')),
        card(toggle('Belly touches', 'A hand on your belly gets a little kick, from week 16.', n.belly, set('belly')),
          el('p', { class: 'hint foot-note' }, 'Any avatar can fake these. None moves a shocker, and only Toy patterns moves a toy.'))].flatMap((c, at) => (at === 0 ? [c, meetCard(i), linkCard(i), closeCard(i), autoCard(i), i.nearby.meet && panelsCard(), patternCard(i), kinkCards.nearCard(i)].filter(Boolean) : [c]));
    } },
  // NSFW
  { id: 'openshock', name: 'OpenShock', adult: true,
    on: (i) => i.adult.openshock.enabled,
    state: (i, live) => {
      const os = i.adult.openshock;
      if (!os.enabled) return ['off', 'Off'];
      if (os.token == null) return ['warn', 'No token'];
      const n = (live.shockers_found ?? []).length;
      return n ? ['ok', plural(n, 'shocker', 'shockers')] : ['warn', 'Looking for shockers'];
    },
    cards: openShockCards },
  { id: 'pishock', name: 'PiShock', adult: true,
    on: (i) => i.adult.pishock.enabled,
    state: (i) => {
      const ps = i.adult.pishock;
      if (!ps.enabled) return ['off', 'Off'];
      if (ps.apikey == null) return ['warn', 'No API key'];
      const n = Object.keys(ps.shockers).length;
      return n ? ['ok', plural(n, 'shocker', 'shockers')] : ['warn', 'No shockers added'];
    },
    cards: (i) => renderPiShock(i.adult.pishock) },
  { id: 'chaster', name: 'Chaster', adult: true,
    on: (i) => i.adult.chaster.enabled,
    state: (i, live) => lockState('chaster', i.adult.chaster.enabled, i.adult.chaster.token != null, 'No token', live),
    cards: (i, live) => lockCards('chaster', i, live) },
  { id: 'emlalock', name: 'Emlalock', adult: true,
    on: (i) => i.adult.emlalock.enabled,
    state: (i, live) => lockState('emlalock', i.adult.emlalock.enabled, i.adult.emlalock.apikey != null && !!i.adult.emlalock.user_id, 'No user id or key', live),
    cards: (i, live) => lockCards('emlalock', i, live) },
  { id: 'intiface', name: 'Intiface', adult: true,
    on: (i) => i.adult.toys.enabled,
    state: (i, live) => {
      if (!i.adult.toys.enabled) return ['off', 'Off'];
      const n = toysOf(live, 'bp:').length;
      return n ? ['ok', plural(n, 'toy', 'toys')] : ['warn', 'No toys found'];
    },
    cards: (i, live) => [card(
      toggle('Intiface', 'Toys connected through Intiface Central.', i.adult.toys.enabled, (n, v) => { n.adult.toys.enabled = v; }),
      i.adult.toys.enabled && textRow('Address', i.adult.toys.intiface_url, (n, v) => { n.adult.toys.intiface_url = v || 'ws://127.0.0.1:12345'; }),
      i.adult.toys.enabled && numberRow('Max level', i.adult.toys.max_level, 0, 100, (n, v) => { n.adult.toys.max_level = v; }, '%'),
      i.adult.toys.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Toys'), el('span', { class: 'ellipsis' }, toysOf(live, 'bp:').map((t) => t.name).join(', ') || 'None found')))] },
  { id: 'lovense', name: 'Lovense', adult: true,
    on: (i) => i.adult.lovense.enabled,
    state: (i, live) => {
      if (!i.adult.lovense.enabled) return ['off', 'Off'];
      const n = toysOf(live, 'lv:').length;
      return n ? ['ok', plural(n, 'toy', 'toys')] : ['warn', 'No toys found'];
    },
    cards: (i, live) => [card(
      toggle('Lovense', 'Toys connected to Lovense Remote on this network (Game Mode).', i.adult.lovense.enabled, (n, v) => { n.adult.lovense.enabled = v; }),
      i.adult.lovense.enabled && textRow('Address', i.adult.lovense.url, (n, v) => { n.adult.lovense.url = v || 'http://127.0.0.1:20010'; }),
      i.adult.lovense.enabled && numberRow('Max level', i.adult.lovense.max_level, 0, 100, (n, v) => { n.adult.lovense.max_level = v; }, '%'),
      i.adult.lovense.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Toys'), el('span', { class: 'ellipsis' }, toysOf(live, 'lv:').map((t) => t.name).join(', ') || 'None found')))] },
  { id: 'coyote', name: 'DG-LAB Coyote', adult: true,
    on: (i) => i.adult.coyote.enabled,
    state: (i, live) => !i.adult.coyote.enabled ? ['off', 'Off'] : live.estim ? ['ok', 'Connected'] : ['warn', 'Looking for the box'],
    cards: (i) => {
      const a = i.adult;
      return [card(
        toggle('DG-LAB Coyote', 'Coyote 3.0 or 2.0. Never above your max. 0 hides a channel.',
          a.coyote.enabled, (n, v) => { n.adult.coyote.enabled = v; }),
        ...(a.coyote.enabled ? [0, 1].flatMap((c) => [
          textRow([`Name ${'AB'[c]}`, `What viewers see for channel ${'AB'[c]}.`], a.coyote.labels[c], (n, v) => { n.adult.coyote.labels[c] = v.slice(0, 32) || 'AB'[c]; }),
          numberRow([`Max ${'AB'[c]}`, `Channel ${'AB'[c]} never goes above it.`], a.coyote.max[c], 0, 200, (n, v) => { n.adult.coyote.max[c] = v; }, '/ 200'),
        ]) : []),
        a.coyote.enabled && liveRow('Status', 'live-coyote'))];
    } },
  { id: 'shock_button', name: 'VRC Shock Button', adult: true, group: 'avatar',
    on: (i) => i.adult.shock_button.enabled,
    state: (i, live) => !i.adult.shock_button.enabled ? ['off', 'Off'] : live.apps?.shock_button ? ['ok', 'Running'] : ['warn', 'Not running'],
    cards: (i) => [card(
      toggle('VRC Shock Button', 'Requires the VRC Shock Button asset and osc',
        i.adult.shock_button.enabled, (n, v) => { n.adult.shock_button.enabled = v; }),
      i.adult.shock_button.enabled && numberRow(['Cooldown', 'Wait between two presses.'], i.adult.shock_button.cooldown_s, 3, 600, (n, v) => { n.adult.shock_button.cooldown_s = v; }, 's'),
      i.adult.shock_button.enabled && liveRow('Status', 'live-shock-button'))] },
  { id: 'sps', name: 'SPS stats', adult: true, group: 'avatar',
    on: (i) => i.adult.sps.enabled || i.adult.thrust.enabled,
    state: (i, live) => {
      if (!i.adult.sps.enabled) return counterState(i.adult.thrust, live, 'thrust');
      const s = live.sps ?? {};
      if (!s.zones || !status?.avatar_id) return ['warn', unworn('No SPS on this avatar')];
      return ['ok', s.session ? `${count(s.session[0], 'thrust', 'thrusts')} this session` : plural(s.zones, 'zone', 'zones')];
    },
    cards: (i, live) => folded('sps', spsCards(i, live)) },
  { id: 'pregnancy', name: 'Pregnancy', adult: true, group: 'avatar',
    on: (i) => i.adult.pregnancy.enabled,
    state: (i, live) => {
      if (!i.adult.pregnancy.enabled) return ['off', 'Off'];
      const p = live.pregnancy ?? live.preg?.kept;
      return p ? ['ok', pregText(p)] : ['warn', unworn('Not on this avatar')];
    },
    cards: (i, live) => folded('pregnancy', pregnancyCards(i, live)) },
  { id: 'arousal', name: 'Z Arousal', adult: true, group: 'avatar',
    on: (i) => !!i.adult.arousal?.enabled,
    state: (i, live) => !i.adult.arousal?.enabled ? ['off', 'Off'] : live.arousal?.found ? ['ok', arousalText(live.arousal)] : ['warn', status?.avatar_id ? 'Not on this avatar' : 'Waiting for VRChat'],
    cards: arousalCards },
  { id: 'musk', name: 'Musk', adult: true, group: 'avatar',
    on: (i) => !!i.adult.musk?.enabled,
    state: muskPage.state,
    cards: muskPage.cards },
  { id: 'vore', name: 'Vore', adult: true, group: 'avatar',
    on: (i) => i.adult.vore.enabled,
    state: vorePage.state,
    cards: (i, live) => folded('vore', vorePage.cards(i, live)) },
  { id: 'kink', name: 'Kinks', adult: true, group: 'avatar',
    on: (i) => !!i.adult.kink?.enabled,
    state: kinkCards.state,
    cards: (i, live) => folded('kink', kinkCards.cards(i, live)) },
].filter((x) => !(LINUX && x.windows));

// A group without integrations on this system gets no filter.
const FILTERS = [['all', 'All'], ['on', 'On'], ['attention', 'Needs attention'], ['headset', 'Headset'], ['avatar', 'Avatar'], ['info', 'Info']]
  .filter(([id]) => ['all', 'on', 'attention'].includes(id) || INTEGS.some((x) => x.group === id));
let integFilter = 'all';
let integSel = 'music';
const tileEls = new Map();

function integListed(x, live) {
  if (integFilter === 'all') return true;
  if (integFilter === 'on') return x.on(integ);
  if (integFilter === 'attention') return x.state(integ, live)[0] === 'warn';
  return x.group === integFilter;
}

/** Listed, or being set up under Needs attention: that one stays after its problem is solved, until another
 *  filter is picked or it is turned off. */
function integShown(x, live) {
  return integListed(x, live) || (integFilter === 'attention' && x.id === integSel && x.on(integ));
}

for (const [id, label] of FILTERS) {
  $('integ-filters').append(el('button', { 'data-f': id, onclick: () => {
    integFilter = id;
    // The pane follows the filter: the pick stays if it is listed, else the first one listed.
    const live = status?.integrations ?? {};
    const listed = integ ? INTEGS.filter((x) => integListed(x, live)) : [];
    integSel = (listed.find((x) => x.id === integSel) ?? listed[0])?.id ?? null;
    renderInteg();
  } }, label));
}

function openShockCards(i, live) {
  const os = i.adult.openshock;
  const listed = new Set((live.shockers_found ?? []).map(([id]) => id));
  const found = new Map((live.shockers_found ?? []).map(([id, name]) => [id, name]));
  for (const [id, caps] of Object.entries(os.shockers)) if (!found.has(id)) found.set(id, caps.name);
  const tokenInput = el('input', { type: 'password', placeholder: 'API token', autocomplete: 'off' });
  const shockers = os.enabled ? [...found].map(([id, name]) => {
    const c = os.shockers[id] ?? { name, exposed: false, shock_enabled: false, max_intensity: 25, max_duration_ms: 1000, cooldown_ms: 1000 };
    const set = (f) => (n, v) => { n.adult.openshock.shockers[id] = { ...c, name: name || c.name, [f]: v }; };
    // Only once the account has answered: until then nothing is listed yet.
    const gone = listed.size > 0 && !listed.has(id);
    return shockerCard(name || id, gone ? 'Not on your OpenShock account any more, so hidden from panels.' : 'Show on your panels.',
      c, set, [300, 30000]);
  }) : [];
  return [
    card(
      toggle('OpenShock', 'Your token stays on this PC', os.enabled, (n, v) => { n.adult.openshock.enabled = v; }),
      os.enabled && el('div', { class: 'row field' },
        el('span', { class: 'dim' }, os.token != null ? 'Token saved' : 'No token'),
        el('span', { class: 'num' }, tokenInput,
          el('button', { class: 'small', onclick: () => tokenInput.value.trim() && integCall('set_openshock_token', { token: tokenInput.value.trim() }) }, 'Save'),
          os.token != null && el('button', { class: 'small danger', onclick: () => integCall('set_openshock_token', { token: '' }) }, 'Forget'))),
      os.enabled && textRow('Server', os.api_url, (n, v) => { n.adult.openshock.api_url = v || 'https://api.openshock.app'; }),
      os.enabled && os.token != null && found.size === 0 && el('div', { class: 'row dim' }, 'Looking for shockers')),
    ...shockers,
  ];
}

function lockState(service, on, ready, missing, live) {
  if (!on) return ['off', 'Off'];
  if (!ready) return ['warn', missing];
  const n = (live.locks ?? []).filter((l) => l.service === service).length;
  return n ? ['ok', plural(n, 'lock', 'locks')] : ['warn', 'No active lock'];
}

/** The wearer opens their own Chaster lock, then sees the combination once. */
async function unlockLock(l, emergency) {
  const sure = emergency
    ? await ask('Your lock ends for good. Chaster tells your keyholder, if you have one.', { title: 'Emergency unlock?', ok: 'Unlock now', danger: true })
    : await ask('This ends your session on Chaster.', { title: 'Unlock now?', ok: 'Unlock' });
  if (!sure) return;
  let r;
  try { r = await invoke('unlock_lock', { id: l.id, emergency }); }
  catch (err) {
    if (await ask(`${err} Try on Chaster itself. In an emergency, use your spare key or cut it off.`, { title: 'It did not unlock', ok: 'Open Chaster' })) invoke('open_chaster_locks').catch(showIntegError);
    return;
  }
  if (r.code) await ask(`Your combination: ${r.code}`, { title: 'Unlocked', ok: 'Done', cancel: false });
  else if (await ask(r.picture ? 'Your combination is a picture. See it on Chaster.' : 'If your lock has a combination, see it on Chaster.', { title: 'Unlocked', ok: 'Open Chaster' })) {
    invoke('open_chaster_locks').catch(showIntegError);
  }
}

/** Under an active lock: the way out it has. */
function unlockRow(l) {
  const ready = l.ready || (l.ends_at && l.ends_at * 1000 <= Date.now());
  const text = l.service === 'emlalock' ? 'Emlalock only lets you unlock on its own site.'
    : ready ? 'Your lock can be opened.'
      : l.emergency ? 'Need out? Ends the lock at once. Only you can press this.'
        : 'This lock has no emergency unlock. You choose that when making it.';
  return el('div', { class: 'row' }, el('span', { class: 'dim' }, text),
    l.service === 'chaster' && ready && el('button', { class: 'small', onclick: () => unlockLock(l, false) }, 'Unlock'),
    l.service === 'chaster' && !l.ready && l.emergency && el('button', { class: 'small danger', onclick: () => unlockLock(l, true) }, 'Emergency unlock'));
}

/** Chaster or Emlalock: the key, the active locks and what viewers may do. */
function lockCards(service, i, live) {
  const s = i.adult[service], chaster = service === 'chaster', name = chaster ? 'Chaster' : 'Emlalock';
  const saved = (chaster ? s.token : s.apikey) != null, key = chaster ? 'Token' : 'API key';
  const input = el('input', { type: 'password', placeholder: key, autocomplete: 'off', 'aria-label': `${name} ${key}` });
  const rule = (f) => (n, v) => { n.adult[service].rules[f] = v; };
  const locks = (live.locks ?? []).filter((l) => l.service === service);
  const about = (l) => [l.frozen ? 'frozen' : l.ends_at ? `until ${when(l.ends_at)}` : 'timer hidden', l.test && 'test lock'].filter(Boolean).join(', ');
  const cards = [card(
    toggle(name, `Viewers can add time to your ${name} lock, never open it.`, s.enabled, (n, v) => { n.adult[service].enabled = v; }),
    s.enabled && !chaster && textRow('User id', s.user_id, (n, v) => { n.adult.emlalock.user_id = v; }),
    s.enabled && el('div', { class: 'row field' },
      el('span', { class: 'dim' }, saved ? `${key} saved` : `No ${key === 'Token' ? 'token' : key}`),
      el('span', { class: 'num' }, input,
        el('button', { class: 'small', onclick: () => input.value.trim() && integCall('set_lock_key', { service, key: input.value.trim() }) }, 'Save'),
        saved && el('button', { class: 'small danger', onclick: () => integCall('set_lock_key', { service, key: '' }) }, 'Forget'))),
    s.enabled && el('div', { class: 'row' },
      el('span', { class: 'dim' }, chaster ? 'Make an application there, then a token for yourself in its Tokens tab.' : 'Both are in your Emlalock settings, under API.'),
      el('button', { class: 'small', onclick: () => invoke('open_lock_keys', { service }).catch(showIntegError) }, `Open ${name}`)),
    ...(s.enabled && saved ? (locks.length ? locks : [null]).flatMap((l) => [el('div', { class: 'row' },
      el('span', { class: 'dim ellipsis' }, l ? l.title || 'Your session' : 'Active now'), el('span', { class: 'ellipsis' }, l ? about(l) : 'No active lock')), l && unlockRow(l)]) : []))];
  if (!s.enabled) return cards;
  const r = s.rules;
  cards.push(card(el('div', { class: 'row head' }, 'What viewers can do'),
    textRow(['Shown as', 'Its name on your panels.'], r.name, rule('name'), { placeholder: name, maxlength: '40' }),
    toggle('Show time left', 'A timer hidden from you stays hidden.', r.show_time, rule('show_time')),
    numberRow('Most per press', r.max_min, 0, 1440, rule('max_min'), 'min'),
    numberRow(['Most per 24 hours', 'All viewers together.'], r.day_min, 0, 10080, rule('day_min'), 'min'),
    numberRow(['Cooldown', 'Wait between two presses.'], r.cooldown_s, 10, 3600, rule('cooldown_s'), 's'),
    chaster && toggle('Take time off', 'Viewers can too, if your lock\'s permissions let you.', r.allow_remove, rule('allow_remove')),
    el('p', { class: 'hint foot-note' }, 'Start low: added time may be impossible to undo. Safety mode does not open your lock. Always keep a spare key or cutting tool.')));
  return cards;
}

/** What the settings pane is built from besides the settings. */
function integShape(live) {
  return JSON.stringify([live.body?.who, live.body?.cock, live.vest, live.shockers_found ?? [], (live.toys ?? []).map((t) => t.id), live.locks ?? [], integSel === 'pregnancy' && pregShape(live),
    integSel === 'speech' && speechShape(live), integSel === 'height' && [live.height?.jackal, live.height?.jackal_speed, live.height?.jackal_fine, avId(), (status?.looks ?? []).map((l) => l.id)], ['counters', 'sps'].includes(integSel) && [status?.avatar_id, avId(), (live.counters ?? []).map((c) => c.source)], integSel === 'robot' && [live.robot?.robot, live.robot?.light, live.robot?.color, avId()], integSel === 'leash' && [live.leash, avId()], integSel === 'arousal' && [live.arousal?.param, avId()], integSel === 'sweat' && sweatPage.shape(live), integSel === 'musk' && muskPage.shape(live), integSel === 'sps' && [live.arousal?.found, live.sps?.effect, live.sps?.throb, live.sps?.erect, live.sps?.condom, status?.avatar_id, live.body?.suggest, live.body?.balls?.[0]],
    integSel === 'vore' && [live.vore?.me_sensor, live.vore?.found, avId(), (live.vore?.ways ?? []).map((w) => [w.slider, w.sensor, w.tell])],
    integSel === 'kink' && kinkCards.shape(live)]);
}

/** An integration's icon: its app's own logo, or our drawing. */
function integIcon(id) {
  if (INTEG_LOGOS.includes(id)) return el('img', { class: 'il', src: `logos/${id}.png`, alt: '' });
  if (!INTEG_ICONS[id]) return null;
  const box = document.createElement('span');
  box.innerHTML = `<svg class="ii" viewBox="0 0 24 24" aria-hidden="true">${INTEG_ICONS[id]}</svg>`;
  return box.firstChild;
}

/** The list of tiles and the picked integration's settings. Rebuilt when the settings, the pick,
 *  the shockers and toys found, or the pregnancy's buttons change; status updates only touch the tiles' text. */
function renderInteg() {
  if (!integ || later(renderInteg)) return;
  keepFocus($('tab-integrations'), drawInteg);
  vorePage.draw();
  streamPage.draw(true);
  bodyPage.draw(true);
}

function drawInteg() {
  const live = status?.integrations ?? {};
  integKey = integShape(live);
  tileEls.clear();
  const tile = (x) => {
    const b = el('button', { class: 'tile', onclick: () => { integSel = x.id; renderInteg(); } },
      el('span', { class: 'top' }, integIcon(x.id), el('b', {}, x.name)),
      el('span', { class: 'st' }, el('span', { class: 'dot' }), el('span', {}, '')));
    tileEls.set(x.id, b);
    return b;
  };
  $('integ-tiles').replaceChildren(...INTEGS.filter((x) => !x.adult).map(tile));
  $('adult-tiles').replaceChildren(...INTEGS.filter((x) => x.adult).map(tile));
  // An integration that isn't listed doesn't keep its settings on the page.
  const sel = INTEGS.find((x) => x.id === integSel && integShown(x, live));
  $('integ-detail').replaceChildren(...(sel ? clashes.into(sel.id, sel.cards(integ, live)) : []));
  $('stats-tab').hidden = !integ.adult.sps.enabled && !statsSized();
  $('preg-tab').hidden = !integ.adult.pregnancy.enabled;
  $('start-steamvr').checked = integ.steamvr.enabled;
  $('sleep-row').hidden = LINUX || !integ.sleep.enabled;
  renderTiles();
  renderLive();
}

function renderTiles() {
  if (!integ) return;
  const live = status?.integrations ?? {};
  let attention = 0;
  let shown = 0;
  let adultShown = 0;
  for (const x of INTEGS) {
    const b = tileEls.get(x.id);
    if (!b) continue;
    const [kind, text] = x.state(integ, live);
    if (kind === 'warn') attention++;
    b.className = `tile ${kind}${x.id === integSel ? ' on' : ''}`;
    const line = b.querySelector('.st span:last-child');
    if (line.textContent !== text) line.textContent = text;
    line.title = text;
    const visible = integShown(x, live);
    b.hidden = !visible;
    if (visible) { shown++; if (x.adult) adultShown++; }
  }
  $('adult-h').hidden = adultShown === 0;
  $('integ-none').hidden = shown > 0;
  for (const f of $('integ-filters').children) f.classList.toggle('on', f.dataset.f === integFilter);
  const c = $('integ-count');
  c.hidden = attention === 0;
  c.textContent = String(attention);
}

function onStatusInteg() {
  vorePage.draw();
  streamPage.draw();
  bodyPage.draw();
  const live = status?.integrations ?? {};
  const key = integShape(live);
  if (!$('tab-integrations').hidden && paramsKey !== avatarKey()) loadParams();
  // A redraw would throw away what is being typed; it waits until the field is left.
  const typing = $('integ-detail').contains(document.activeElement) && document.activeElement.matches('textarea, input[type="text"], input[type="number"], input[type="password"]');
  if (key !== integKey && !typing && !listOpen($('integ-detail'))) renderInteg();
  else { renderTiles(); renderLive(); }
  renderStatsLive();
  pregPage.render();
}
$('preg-anime').addEventListener('change', async (e) => {
  await saveInteg((n) => { n.adult.pregnancy.cutaway = !e.target.checked; });
  pregPage.render();
});
const wombColor = async (v) => {
  await saveInteg((n) => { n.adult.pregnancy.womb_color = v; });
  pregPage.render();
};
$('preg-color').addEventListener('change', (e) => wombColor(e.target.value));
$('preg-color-reset').addEventListener('click', () => { $('preg-color').blur(); wombColor(''); });
$('preg-settings').addEventListener('click', () => { goTo('pregnancy'); showTab('integrations'); });
// Late enough that a click on a button of the pane still lands.
$('integ-detail').addEventListener('focusout', () => setTimeout(onStatusInteg, 300));

/** A counter: on or off, what it counted, a reset, and the parameter it reads (empty: found by name). */
function counterCard(kind, title, hint, cfg, at, live) {
  return card(
    toggle(title, hint, cfg.enabled, (n, v) => { at(n).enabled = v; }),
    cfg.enabled && liveRow('Counted', `live-counter-${kind}`),
    cfg.enabled && kind === 'headpat' && el('div', { id: 'live-pats', class: 'rows' }),
    cfg.enabled && el('div', { class: 'row' },
      el('span', { class: 'hint' }, 'Reset also clears your total on Nyamote.'),
      el('button', { class: 'small danger', onclick: async () => {
        if (await ask('Your total on Nyamote goes back to zero too.', { title: `Reset ${title.toLowerCase()}?`, ok: 'Reset', danger: true })) {
          invoke('reset_counter', { kind }).catch(showIntegError);
        }
      } }, 'Reset')),
    cfg.enabled && advanced(`counter-${kind}`, status?.avatar_id && !counterLive(live, kind)?.source,
      foundRow('Parameter', { key: kind, all: cfg.param, found: counterLive(live, kind)?.source, title: `Parameter for ${title.toLowerCase()}`, sensor: kind,
        auto: kind === 'thrust' ? 'Find it on the avatar (or SPS)' : 'Find it on the avatar' })));
}

// --- SPS stats --------------------------------------------------------------

const num = new Intl.NumberFormat();
const count = (n, one, many) => `${num.format(n)} ${n === 1 ? one : many}`;

const SPS_SHOW = [
  ['now', 'Right now', 'Depth and pace, live.'], ['session', 'This session', ''], ['today', 'Today and last 7 days', ''], ['total', 'All time', ''],
  ['records', 'Records', ''], ['split', 'Solo and with others', ''], ['zones', 'Zones', 'By their names on your avatar.'],
];

/** SPS stats is on, and they have a cock on the avatar worn now or last: by their figure on the Body page, or found on it. */
const spsCock = (i) => !!i?.adult.sps.enabled && !!status?.integrations?.body?.cock;

/** The same for a pussy. */
const spsPussy = (i) => !!i?.adult.sps.enabled && !!status?.integrations?.body?.pussy;

function spsCards(i, live) {
  const s = i.adult.sps, cock = spsCock(i);
  const counter = counterCard('thrust', 'Thrust counter', 'Your total, on panels with the Thrust counter widget on.', i.adult.thrust, (n) => n.adult.thrust, live);
  const cards = [card(
    toggle('SPS stats', 'Sessions, thrusts, depth and pace. Kept on this PC.', s.enabled, (n, v) => { n.adult.sps.enabled = v; }),
    s.enabled && numberRow(['Ends after', 'A session, once nothing touches you.'], s.idle_min, 1, 60, (n, v) => { n.adult.sps.idle_min = v; }, 'min'),
    s.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Your numbers'), el('button', { class: 'small', onclick: () => showTab('stats') }, 'Open Stats')))];
  if (!s.enabled) return i.adult.thrust.enabled ? [...cards, counter] : cards;
  cards.push(card(el('div', { class: 'row head' }, 'What viewers see'),
    ...SPS_SHOW.map(([k, title, hint]) => toggle(title, hint, s.show[k], (n, v) => { n.adult.sps.show[k] = v; })),
    el('p', { class: 'hint foot-note' }, 'Only on panels with the SPS stats widget on.')), counter);
  cards.push(card(toggle('Count partners', 'Only a number, on your Stats page.', s.partners, (n, v) => { n.adult.sps.partners = v; }),
    s.partners && numberRow(['Counts after', 'How long someone has to be in contact.'], s.partner_s, 5, 600, (n, v) => { n.adult.sps.partner_s = v; }, 's'),
    s.partners && toggle('Rhythm check', 'Holes that move together count as one partner.', s.rhythm, (n, v) => { n.adult.sps.rhythm = v; }),
    s.partners && el('p', { class: 'hint foot-note' }, 'Each hole or plug in use counts as one. It can be wrong.')));
  cards.push(card(el('div', { class: 'row' }, el('span', {}, 'Finishing', el('span', { class: 'hint' }, cock ? 'Counts how often you finish, and how much.' : 'For a Male or Both figure.')),
    el('button', { class: 'small', onclick: () => showTab('body') }, 'Open Body')),
    cock && toggle('Less each time', 'You fill up again while you rest.', s.recover, (n, v) => { n.adult.sps.recover = v; }),
    cock && (s.recover || s.reacts?.empty) && numberRow(['Refill takes', 'From empty to full.'], s.recover_min, 5, 600, (n, v) => { n.adult.sps.recover_min = v; }, 'min'),
    cock && cumRow(i, 'SPS stats'),
    cock && el('p', { class: 'hint foot-note' }, `${pregPage.volume(nums().ml)} each time at 1.6 m, more when taller. It's a guess.`)));
  if (cock) cards.push(effectCard(i, status?.integrations?.sps?.effect), flat(reactCard(i, status?.integrations?.sps ?? {})));
  if (cock) cards.push(card(speciesRow(i, 'Changes how much you cum.')));
  cards.push(chatboxLink('Thrusts, time and more during a session.'));
  return cards;
}

/** The avatar's own cum effect, such as Thicc Water. */
function effectCard(i, found) {
  const c = i.adult.sps.effect, set = (f) => (n, v) => { n.adult.sps.effect[f] = v; };
  return card(toggle('Cum effect', 'Starts Thicc Water, or another toggle, when you finish.', c.on, set('on')),
    c.on && goneNote('cum', c.param, found),
    c.on && numberRow(['Lasts', 'How long the effect stays on.'], c.secs, 1, 60, set('secs'), 's'),
    c.on && cumRow(i, 'Cum effect'),
    c.on && toggle('By movement', 'A guess from how you move. It can be wrong.', c.auto, set('auto')),
    c.on && toggle('From my menu', 'Starting it there counts as one time, during a session.', c.count, set('count')),
    c.on && advanced('effect', avId() && !found,
      foundRow('Toggle', { key: 'cum', all: c.param, found, title: 'Toggle of the cum effect', auto: 'Find Thicc Water', fits: (p) => p.kind === 'bool' && p.writable })));
}

/** A row to pick a parameter for this avatar, with what was found by itself. `key`: what it is for, see `picks.rs`. */
function foundRow(name, { key, all, found, ...opts }) {
  const id = avId(), value = pickOf(integ, key, all);
  const btn = pickButton(value, found ? `Automatic: ${found}` : id ? 'Automatic: none found' : 'Wear an avatar first', { auto: 'Find it on the avatar', none: true, ...opts }, (v) => saveInteg((n) => {
    const mine = { ...n.picks?.[id] };
    // An empty one stands against the one for all avatars.
    if (v || all) mine[key] = v.slice(0, 128); else delete mine[key];
    n.picks = { ...n.picks, [id]: mine };
    if (!Object.keys(mine).length) delete n.picks[id];
  }));
  btn.disabled = !id;
  const [title, hint] = [name].flat();
  return el('div', { class: 'row' }, el('span', { class: hint ? '' : 'dim' }, title, hint && el('span', { class: 'hint' }, hint)), btn);
}

/** Says that what was picked isn't on this avatar. */
function goneNote(key, all, found) {
  const own = pickOf(integ, key, all);
  return own && own !== NOTHING && !found && avId() && el('p', { class: 'hint warn foot-note' }, notOn());
}

/** What the cock does by itself: throb, and fill a condom. */
function reactCard(i, live) {
  const r = i.adult.sps.reacts ?? {}, set = (f) => (n, v) => { n.adult.sps.reacts = { ...n.adult.sps.reacts, [f]: v }; };
  const moves = (p) => p.kind !== 'int' && p.writable;
  return card(toggle('Get hard', 'While someone touches or uses you, or a viewer runs your toy.', !!r.hard, set('hard')),
    r.hard && goneNote('hard', r.hard_param, live.erect),
    r.hard && el('p', { class: 'hint foot-note' }, i.adult.arousal?.enabled && status?.integrations?.arousal?.found ? 'Z Arousal does this by itself on this avatar.' : 'Soft again after a minute of nothing.'),
    toggle('Throb', 'When you get close: a guess from how long and fast someone rides you.', !!r.throb, set('throb')),
    r.throb && goneNote('throb', r.throb_param, live.throb),
    r.throb && el('p', { class: 'hint foot-note' }, 'Turn it off in your avatar\'s menu first.'),
    toggle('Condom fills', 'By how much you cum, while your avatar wears one.', !!r.condom, set('condom')),
    r.condom && goneNote('condom', r.condom_param, live.condom),
    r.condom && numberRow(['Full after', 'How often you finish in it.'], r.loads ?? 3, 1, 20, set('loads'), 'times'),
    r.condom && el('p', { class: 'hint foot-note' }, 'A bigger load fills it sooner.'),
    toggle('Balls empty', 'Smaller with each rope, back while you rest.', !!r.empty, set('empty')),
    r.empty && avId() && live.empties == null && el('p', { class: 'hint warn foot-note' }, 'No balls slider found. You can pick one under Body.'),
    r.empty && live.empties === 0 && el('p', { class: 'hint warn foot-note' }, 'Your balls slider is at 0, so nothing can shrink.'),
    r.empty && numberRow(['Empty size', 'How big they still are, of your own size.'], r.empty_size ?? 0, 0, 90, set('empty_size'), '%'),
    (r.hard || r.throb || r.condom) && advanced('react', avId() && ((r.hard && !live.erect) || (r.throb && !live.throb) || (r.condom && !live.condom)),
      r.hard && foundRow('Erection', { key: 'hard', all: r.hard_param, found: live.erect, title: 'Slider or toggle that makes it hard', fits: moves }),
      r.throb && foundRow('Throb', { key: 'throb', all: r.throb_param, found: live.throb, title: 'What makes it throb', fits: moves }),
      r.condom && foundRow('Condom', { key: 'condom', all: r.condom_param, found: live.condom, title: 'What fills the condom', fits: moves })));
}

function robotCards(i, live) {
  const r = i.robot ?? {}, l = live.robot ?? {}, set = (f) => (n, v) => { n.robot = { ...n.robot, [f]: v }; };
  const slider = (p) => p.kind === 'float' && p.writable;
  const main = card(toggle('Robot support', 'Your robot\'s lights follow you. Works best with Torinyan\'s robots.', !!r.enabled, set('enabled')),
    r.enabled && avId() && !l.robot && speciesRow(i, 'Only works on a robot. Is this one? Pick that species.'),
    r.enabled && advanced('robot', l.robot && !l.light,
      foundRow('Light', { key: 'light', all: r.light_param, found: l.light, title: 'Slider for the light', fits: slider }),
      foundRow('Color', { key: 'color', all: r.color_param, found: l.color, title: 'Slider for the color', fits: slider })));
  if (!r.enabled) return [main];
  const needs = (on, what) => (on ? '' : ` Needs ${what}.`);
  const a = i.adult;
  return [main, card(
    toggle('Heart rate', `The lights pulse with your heart.${needs(i.heart_rate.enabled, 'Heart Rate')}`, r.heart, set('heart')),
    toggle('Toys', `Brighter while viewers use your toy.${needs(a.toys.enabled || a.lovense.enabled, 'a toy')}`, r.toys, set('toys')),
    toggle('SPS depth', `Brighter the deeper it is.${needs(a.sps.enabled || a.thrust.enabled, 'SPS stats')}`, r.depth, set('depth')),
    a.arousal?.enabled && toggle('Arousal', 'Brighter as you get closer.', r.arousal ?? true, set('arousal')),
    toggle('Viewers', 'A short blink when someone changes something on your panel.', r.blink, set('blink')),
    toggle('Color too', 'It drifts away from your own color as you heat up.', r.color, set('color')),
    el('p', { class: 'hint foot-note' }, 'Your own light and color come back after.')),
  card(toggle('Robot words', 'Your pregnancy says "Compiling" and "Unit deployed" on a robot.', r.words, set('words')),
    el('p', { class: 'hint foot-note' }, 'Here, in VR and in the chatbox, not on your panels.'))];
}

const arousalText = (a) => (!a?.found ? unworn('Not on this avatar') : `${a.pct}% aroused${a.locked ? ', locked' : ''}`);

/** The Z Arousal Framework, an add-on on the avatar. */
function arousalCards(i) {
  const z = i.adult.arousal ?? {}, a = i.adult, set = (f) => (n, v) => { n.adult.arousal = { ...n.adult.arousal, [f]: v }; };
  const main = card(toggle('Z Arousal', 'Works with the Z Arousal Framework on your avatar.', !!z.enabled, set('enabled')), z.enabled && liveRow('Now', 'live-arousal'),
    z.enabled && advanced('arousal', avId() && !status?.integrations?.arousal?.found,
      foundRow('Arousal', { key: 'arousal', all: z.param, found: status?.integrations?.arousal?.param, title: 'Slider for how aroused you are', fits: (p) => p.kind === 'float' && p.writable })),
    z.enabled && el('p', { class: 'hint foot-note' }, '"Throb" in SPS stats and Robot support follow it too.'));
  if (!z.enabled) return [main];
  const needs = (on, what) => (on ? '' : ` Needs ${what}.`), cock = spsCock(i);
  return [main,
    card(toggle('Count climaxes', `As you finishing, during a session.${needs(cock, 'SPS stats and a cock on the Body page')}`, z.count, set('count')),
      toggle('Climax too', `When you finish and Nyamote notices or hears it.${needs(cock, 'SPS stats and a cock on the Body page')}`, z.finish, set('finish')),
      toggle('Calm down', 'Back to zero, a few seconds after.', z.calm, set('calm'))),
    card(toggle('From SPS', `Every hole and plug, not only the ones with its sensors.${needs(a.sps.enabled || a.thrust.enabled, 'SPS stats')}`, z.depth, set('depth')),
      toggle('From toys', `While viewers use your toy, up to 90%.${needs(a.toys.enabled || a.lovense.enabled, 'a toy')}`, z.toys, set('toys')),
      el('p', { class: 'hint foot-note' }, 'Its lock in your avatar\'s menu always wins.'))];
}

function robotState(i, live) {
  const l = live.robot ?? {};
  if (!i.robot?.enabled) return ['off', 'Off'];
  if (!status?.avatar_id) return ['warn', 'Waiting for VRChat'];
  if (!l.robot) return ['warn', 'Not a robot'];
  if (!l.light && !l.color) return ['warn', 'No light slider found'];
  return ['ok', l.on ? 'Lights follow you' : 'Ready'];
}

// The names, and whether they leave eggs; as in species.rs. How much each one comes isn't shown.
const SPECIES = {
  humanoid: ['Humanoid'], canine: ['Canine'], feline: ['Feline'], equine: ['Equine'], bovine: ['Bovine'], rabbit: ['Rabbit'],
  reptile: ['Reptile'], dragon: ['Dragon'], avian: ['Avian'], aquatic: ['Aquatic'], insectoid: ['Insectoid', true], robot: ['Robot'],
  alien: ['Alien'], demon: ['Demon'], slime: ['Slime'],
};
const speciesOptions = (unset) => [...(unset ? [['', 'Not picked']] : []), ...Object.entries(SPECIES).map(([k, [name]]) => [k, name])];
/** The ones that usually lay eggs when pregnant. */
const LAYS = ['insectoid', 'reptile', 'dragon', 'avian'];

const NEW_BODY = { species: null, eggs: null, balls: true, balls_param: '', sliders: {}, build: 'auto', hyper: false, pussy: [], cocks: {}, model: true, lively: true };

/** What one avatar is, to edit. What its parts look like only shows for the one worn now. */
function bodyRows(i, live, cock, id, name, worn) {
  const b = i.adult.bodies[id], body = live.body ?? {}, found = worn ? body.suggest ?? [] : [];
  const edit = (f) => (n, v) => { const x = n.adult.bodies[id] = { ...NEW_BODY, ...n.adult.bodies[id], name }; f(x, v); };
  return [
    selectRow(name, b?.species ?? '', speciesOptions(!b?.species), edit((x, v) => { x.species = v || null; })),
    found.length > 1 && el('div', { class: 'row' }, el('span', {}, 'Which one are you?', el('span', { class: 'hint' }, 'Your avatar has parts of several.'))),
    ...found.map(([k, from]) => el('div', { class: 'row' },
      el('span', {}, found.length > 1 ? SPECIES[k][0] : `Looks like ${SPECIES[k][0].toLowerCase()}`, el('span', { class: 'hint' }, `From "${from}"`)),
      el('button', { class: 'small', onclick: () => saveInteg((n) => edit((x) => { x.species = k; })(n)) }, 'Use it'))),
    cock && b?.species && toggle('Eggs too', `You leave ${nums().eggs.join(' to ')} eggs each time, with the cum.`, b.eggs ?? !!SPECIES[b.species][1], edit((x, v) => { x.eggs = v; })),
    cock && toggle('Balls size', `Changes how much. Follows your avatar's slider, up to ${nums().balls}x as much.`, b?.balls ?? true, edit((x, v) => { x.balls = v; })),
  ];
}

/** Adds an avatar to the list, and gives back its id. */
async function addBody() {
  const a = await pickAvatar('Pick an avatar', [status?.avatar_id, ...Object.keys(integ.adult.bodies)].filter(Boolean));
  if (a) await saveInteg((n) => { n.adult.bodies[a.id] ??= { ...NEW_BODY, name: a.name }; });
  return a?.id;
}

/** What the avatar worn now or last is, and the way to the page where that is picked. */
function speciesRow(i, hint) {
  const [name, own] = status?.integrations?.body?.who ?? ['', null];
  return el('div', { class: 'row' }, el('span', {}, 'Species', el('span', { class: 'hint' }, hint)),
    el('span', { class: 'num' }, el('span', { class: 'dim' }, own ? SPECIES[own][0] : 'Not picked', name && el('span', { class: 'hint ellipsis who', title: name }, name)), el('button', { class: 'small', onclick: () => showTab('body') }, 'Open Body')));
}

/** How far an achievement is, while it isn't earned. */
function awardStep(a) {
  const s = a.at ? null : a.step;
  if (!s) return null;
  const bar = el('span', {});
  bar.style.width = `${Math.min(100, s.have / s.need * 100)}%`;
  const n = (x) => x.toLocaleString();
  return el('div', { class: 'step' },
    el('div', { class: 'meter', role: 'progressbar', 'aria-label': a.name, 'aria-valuemin': '0', 'aria-valuemax': String(s.need), 'aria-valuenow': String(s.have) }, bar),
    el('span', { class: 'hint' }, `${n(s.have)} / ${n(s.need)}${s.unit ? ` ${s.unit}` : ''}`));
}

/** 12 ml, 8 eggs */
/** The numbers behind amounts and chances, for texts. The server may send others. */
const NUMS = { ml: 125, eggs: [4, 12], chances: [2, 12, 30, 60], sire: 30, balls: 3, boost: 3, heat_rest: 2 };
const nums = () => status?.integrations?.nums ?? NUMS;

function shotText(s, eggs = status?.integrations?.body?.eggs) {
  return s.shot ? `About ${pregPage.volume(s.shot)}${eggs ? ` and ${nums().eggs.join(' to ')} eggs` : ''}` : '-';
}

/** 0.95 m tall, equine, balls 2x, 63% full */
function shotWhy(live) {
  const s = live.sps ?? {}, b = live.body ?? {}, [name] = SPECIES[b.species ?? 'humanoid'];
  if (!s.shot) return '';
  return [s.tall ? `${num.format(s.tall)} m tall` : 'height not known yet', name.toLowerCase(),
    b.balls?.[1] > 0 && `balls ${num.format(1 + (nums().balls - 1) * b.balls[1] / 100)}x`, live.vore?.boost > 0 && `digested ${nums().boost}x`, s.full < 100 && `${s.full}% full`].filter(Boolean).join(', ');
}

/** 45 s, 12 min, 3 h 5 min */
function span(ms) {
  const s = Math.floor(ms / 1000), m = Math.floor(s / 60);
  return s < 60 ? `${s} s` : m < 60 ? `${m} min` : `${num.format(Math.floor(m / 60))} h ${m % 60} min`;
}
const pct = (d) => `${Math.round(d * 100)}%`;

let statsAt = 0;
let statsKey = '';
let statsBusy = false;

/** The whole book, asked from the bridge while the page is open and something changed. */
async function loadStats() {
  if (statsBusy) return;
  statsBusy = true;
  statsAt = Date.now();
  statsKey = spsKey();
  try { drawStats(await invoke('sps_stats')); showError('stats-error', null); }
  catch (err) { showError('stats-error', err); }
  statsBusy = false;
  renderStatsLive();
}

const spsKey = () => { const s = status?.integrations?.sps ?? {}; return JSON.stringify([s.rev, s.session]); };

const STATS_VIEWS = [['overview', 'Overview'], ['parts', 'Parts'], ['sessions', 'Sessions'], ['records', 'Records'], ['size', 'Size']];
/** The Kinks that count something for the Size view. */
const statsSized = () => !!integ?.adult.kink?.enabled && ['grow', 'steps', 'feet', 'worship'].some((p) => integ.adult.kink[p].on);
const STATS_TIMES = [['today', 'Today', 1], ['week', '7 days', 7], ['total', 'All time', 14]];
let statsView = 'overview';
let statsTime = 'total';
let statsOpen = null;
let statsBook = null;

function renderStatsLive() {
  const sps = !!integ?.adult.sps.enabled, on = sps || statsSized();
  $('stats-tab').hidden = !on;
  if ($('tab-stats').hidden) return;
  if (!on) return showTab('integrations');
  $('stats-title').textContent = sps ? 'SPS stats' : 'Size stats';
  const s = status?.integrations?.sps ?? {};
  // Only while there is a session.
  $('stats-live').hidden = !sps || !s.session || statsView !== 'overview';
  if (s.session) {
    const [thrusts, secs] = s.session, part = (x, unit) => el('span', {}, el('b', {}, x), unit && el('span', { class: 'hint' }, unit));
    $('stats-live').classList.toggle('on', !!s.active);
    $('stats-live').replaceChildren(el('span', { class: 'who' }, el('span', { class: 'dot' }), s.active ? 'Active now' : 'Session paused'),
      part(num.format(thrusts), thrusts === 1 ? 'thrust' : 'thrusts'),
      part(secs >= 3600 ? new Date(secs * 1000).toISOString().slice(11, 19) : `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`),
      part(String(s.pace ?? 0), 'a minute'), part(`${s.depth ?? 0}%`, 'deep'));
  }
  const zones = s.zones ? `${plural(s.zones, 'zone', 'zones')} on ${status.avatar_id ? 'this avatar' : 'the avatar you wore last'}.` : `${unworn('No SPS on this avatar')}.`;
  $('stats-foot').textContent = { overview: zones, parts: `${zones} Depth is a share of the plug's length.`, sessions: 'The last 100 are kept.', records: '', size: 'A giant is 3 m or more, tiny is 50 cm or less.' }[statsView];
  const shot = $('stats-shot');
  if (shot) shot.textContent = s.shot ? `${shotText(s)} ${s.cocks?.length ? 'at once' : 'each time'} as you are now (${SPECIES[status.integrations.body?.species ?? 'humanoid'][0].toLowerCase()})` : '';
  // Time as a giant goes on without anything new happening.
  if (spsKey() !== statsKey && Date.now() - statsAt > 2000 || statsView === 'size' && Date.now() - statsAt > 5000) loadStats();
}

function statsTable(at, head, rows, empty) {
  (typeof at === 'string' ? $(at) : at).replaceChildren(...(rows.length
    ? [el('table', {}, el('thead', {}, el('tr', {}, ...head.map((h) => el('th', {}, h)))), el('tbody', {}, ...rows.map((r) => el('tr', {}, ...r.map((c) => el('td', { title: c }, c))))))]
    : [el('p', { class: 'empty-s' }, empty)]));
}

function drawStats(v) {
  statsBook = v;
  // A redraw must not take the keyboard's place away.
  const held = document.activeElement?.closest('#tab-stats') && document.activeElement.dataset.key;
  const pick = (id, list, now, set) => $(id).replaceChildren(...list.map(([key, name]) => el('button', { class: key === now ? 'on' : '', 'aria-pressed': String(key === now), 'data-key': key,
    onclick: () => { set(key); drawStats(statsBook); renderStatsLive(); } }, name)));
  const views = STATS_VIEWS.filter(([k]) => k === 'size' ? v.size : integ?.adult.sps.enabled);
  if (views.length && !views.some(([k]) => k === statsView)) statsView = views[0][0];
  pick('stats-views', views, statsView, (x) => { statsView = x; });
  pick('stats-time', STATS_TIMES, statsTime, (x) => { statsTime = x; });
  // Sessions and records are always of all time.
  $('stats-time').hidden = !['overview', 'parts'].includes(statsView);
  $('stats-reset').hidden = !['records', 'size'].includes(statsView);
  $('stats-view').replaceChildren(...{ overview: statsOverview, parts: statsParts, sessions: statsSessions, records: statsRecords, size: statsSize }[statsView](v).filter(Boolean));
  if (held) document.querySelector(`#tab-stats [data-key="${CSS.escape(held)}"]`)?.focus();
}

const statsNone = () => ({ today: 'Nothing today.', week: 'Nothing in the last 7 days.', total: 'Nothing yet.' }[statsTime]);

function statsOverview(v) {
  const s = v[statsTime], partners = integ?.adult.sps.partners || v.total.partners > 0;
  const most = Math.max(1, ...v.days.map(([, d]) => d.thrusts)), counted = STATS_TIMES.find(([k]) => k === statsTime)[2];
  const day = (d) => new Date(`${d}T12:00`).toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
  const note = el('span', { class: 'hint' }, 'Last 14 days');
  const bars = v.days.map(([d, x], n) => {
    const text = `${day(d)}: ${count(x.thrusts, 'thrust', 'thrusts')}, ${span(x.ms)}`;
    const show = () => { note.textContent = text; }, hide = () => { note.textContent = 'Last 14 days'; };
    return el('div', { class: `bar${n < 14 - counted ? ' off' : ''}`, tabindex: '0', role: 'img', 'aria-label': text, 'data-key': d, onmouseenter: show, onmouseleave: hide, onfocus: show, onblur: hide },
      el('span', { class: 'fill', style: `height: ${x.thrusts ? Math.max(3, Math.round(x.thrusts / most * 106)) : 0}px` }), el('span', { class: 'lbl' }, n % 2 ? String(Number(d.slice(8))) : ''));
  });
  const side = (title, times, amount, words, sub) => el('section', { class: 'card pad' }, el('div', { class: 'ch' }, title),
    times ? el('b', { class: 'stats-ml' }, pregPage.volume(amount)) : el('p', { class: 'empty-s' }, statsNone()), times > 0 && el('div', { class: 'hint' }, words), sub);
  const gave = (spsCock(integ) || v.total.came > 0) && side('You gave', s.came, s.ml, `${count(s.came, 'time', 'times')}${s.eggs ? ` · ${count(s.eggs, 'egg', 'eggs')}` : ''}`, el('div', { id: 'stats-shot', class: 'hint' }));
  const took = (spsPussy(integ) || v.total.creampies > 0) && side('You took', s.creampies, s.taken, count(s.creampies, 'creampie', 'creampies'));
  return [el('section', { class: 'card pad stats-hero' },
    el('div', {}, el('b', { class: 'stats-big' }, num.format(s.thrusts)), el('div', { class: 'hint' }, s.thrusts === 1 ? 'thrust' : 'thrusts'),
      el('div', { class: 'hint sub' }, `${span(s.ms)} · ${count(s.sessions, 'session', 'sessions')}`, partners && el('br'), partners && count(s.partners, 'partner', 'partners'))),
    el('div', { class: 'stats-chart' }, note, el('div', { class: 'bars' }, ...bars))),
  (gave || took) && el('div', { class: `stats-two${gave && took ? '' : ' one'}` }, gave, took)];
}

/** just now, 12 min ago, 3 h ago, 5 days ago */
function usedAgo(at) {
  const h = Math.floor((Date.now() - at) / 36e5);
  return Date.now() - at < 9e4 ? 'just now' : h < 1 ? `${span(Date.now() - at)} ago` : h < 24 ? `${h} h ago` : `${count(Math.floor(h / 24), 'day', 'days')} ago`;
}

/** One row for each hole and plug: how much it was used in this time, and the rest on a click. */
function statsParts(v) {
  const cocks = new Set(v.cocks.map(([n]) => n)), used = v.zones.map((z) => [z, z[statsTime]]).filter(([, s]) => s.ms || s.came || s.creampies)
    .sort(([, a], [, b]) => b.thrusts - a.thrusts || b.ms - a.ms), most = Math.max(1, ...used.map(([, s]) => s.thrusts));
  if (!used.length) return [el('section', { class: 'card pad' }, el('p', { class: 'empty-s' }, statsNone()))];
  return [el('section', { class: 'card stats-parts' }, ...used.map(([z, s], n) => {
    const key = `${z.kind}:${z.name}`, open = statsOpen === key, plug = z.kind === 'plug';
    const facts = [['Deepest', pct(s.deepest)], ['Average depth', pct(s.ms ? s.depth_ms / s.ms : 0)], ['Fastest', s.pace ? `${s.pace} a minute` : '-'], ['Longest stay', s.stay_ms ? span(s.stay_ms) : '-'],
      ['Sessions', num.format(s.sessions)], s.came > 0 && ['Cum', pregPage.volume(s.ml)], s.eggs > 0 && ['Eggs', num.format(s.eggs)], s.creampies > 0 && ['Taken', pregPage.volume(s.taken)]].filter(Boolean);
    return el('div', { class: 'part' },
      el('button', { 'aria-expanded': String(open), ...(open && { 'aria-controls': `stats-part-${n}` }), 'data-key': key, onclick: () => { statsOpen = open ? null : key; drawStats(statsBook); } },
        el('span', { class: 'name' }, el('b', { title: z.name }, z.name), el('span', { class: 'hint' }, [plug && !cocks.has(z.name) && 'Plug', z.total.last ? `Used ${usedAgo(z.total.last)}` : 'Not used yet'].filter(Boolean).join(' · '))),
        el('span', { class: 'meter' }, el('span', { style: `width: ${s.thrusts / most * 100}%` })),
        el('span', { class: 'n' }, num.format(s.thrusts), el('span', { class: 'hint' }, s.thrusts === 1 ? 'thrust' : 'thrusts')),
        el('span', { class: 't' }, span(s.ms)),
        el('span', { class: 'hint end' }, s.came ? `Came ${count(s.came, 'time', 'times')}` : s.creampies ? count(s.creampies, 'creampie', 'creampies') : ''),
        el('span', { class: 'arrow', 'aria-hidden': 'true' })),
      open && el('div', { id: `stats-part-${n}`, class: 'facts' }, ...facts.map(([k, x]) => el('div', {}, el('span', { class: 'hint' }, k), x))));
  }))];
}

function statsSessions(v) {
  const started = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit' });
  const box = el('section', { class: 'card pad stat-table tall' });
  statsTable(box, ['Started', 'Length', 'Thrusts', 'Fastest', 'Depth', 'Parts'],
    v.sessions.map(([s, avg]) => [started.format(s.start), span(s.end - s.start), num.format(s.thrusts), `${s.fastest} a minute`, pct(avg), s.zones.map((z) => z.name).join(', ')]), 'Your sessions show up here once they end.');
  return [box];
}

function statsRecords(v) {
  const r = v.records, t = v.total;
  return [el('section', { class: 'card pad stats-records' }, ...[
    ['Longest session', span(r.longest_ms)], ['Most thrusts in a session', num.format(r.most_thrusts)], ['Fastest pace', `${r.fastest} a minute`],
    ['Deepest', pct(t.deepest)], ['Average depth', pct(v.average)], ['With others', count(t.thrusts - t.solo, 'thrust', 'thrusts')], ['Solo', count(t.solo, 'thrust', 'thrusts')],
    t.stay_ms > 0 && ['Longest stay', span(t.stay_ms)], t.fullest > 0 && ['Most taken in a session', pregPage.volume(t.fullest)], t.both_ms > 0 && ['Both holes at once', span(t.both_ms)],
    t.cocks_ms > 0 && ['Two cocks at once', span(t.cocks_ms)], t.pair_ms > 0 && ['In two people at once', span(t.pair_ms)],
    v.synced > 0 && ['Finished together', count(v.synced, 'time', 'times')], v.synced_most > 2 && ['Most at once', `${v.synced_most} people`],
  ].filter(Boolean).map(([k, x]) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, k), el('span', {}, x))))];
}

/** How big and small they were, and what feet did. */
function statsSize(v) {
  const s = v.size;
  if (!s) return [];
  const m = (x) => !x ? '-' : x < 1 ? `${Math.round(x * 100)} cm` : `${x.toFixed(2)} m`;
  return [el('section', { class: 'card pad stats-records' }, ...[
    ['Tallest', m(s.tallest)], ['Smallest', m(s.smallest)], ['As a giant', span(s.giant_ms)], ['Tiny', span(s.tiny_ms)], ['Steps grown', num.format(s.grown)],
    s.stages > 0 && ['Stages reached', num.format(s.stages)], s.spurts > 0 && ['Growth spurts', num.format(s.spurts)],
    s.steps > 0 && ['Footsteps felt', num.format(s.steps)], s.stomped > 0 && ['Got stomped', count(s.stomped, 'time', 'times')], s.trapped_ms > 0 && ['Longest under a foot', span(s.trapped_ms)],
    s.stomping > 0 && ['Stomped others', count(s.stomping, 'time', 'times')], s.feet_ms > 0 && ['Your feet rubbed', span(s.feet_ms)], s.footjob_ms > 0 && ['Footjobs', span(s.footjob_ms)], s.worship_ms > 0 && ['Worshipping', span(s.worship_ms)],
    s.orders > 0 && ['Orders followed', num.format(s.orders)], s.laughs > 0 && ['Laughed', count(s.laughs, 'time', 'times')], s.soles_ms > 0 && ['Viewers at your feet', span(s.soles_ms)],
  ].filter(Boolean).map(([k, x]) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, k), el('span', {}, x)))),
  el('div', { class: 'awards' }, ...[...s.list].sort((a, b) => !!b.at - !!a.at).map((a) => el('div', { class: a.at ? 'got' : '' },
    el('img', { src: `awards/size_${a.id}.webp`, width: '64', height: '64', alt: '', loading: 'lazy' }),
    el('div', {}, el('b', {}, a.name), el('span', { class: 'hint' }, a.hint), awardStep(a) ?? el('span', { class: 'hint' }, a.at ? new Date(a.at).toLocaleDateString(undefined, { dateStyle: 'medium' }) : 'Not yet')))))];
}

$('stats-reset').addEventListener('click', async () => {
  if (statsView === 'size') {
    if (await ask('Every number and achievement here is deleted for good.', { title: 'Reset your size stats?', ok: 'Reset', danger: true })) {
      try { await invoke('kink', { cmd: { do: 'reset_size' } }); await loadStats(); } catch (err) { showError('stats-error', err); }
    }
    return;
  }
  if (await ask('Every session, total and record is deleted for good.', { title: 'Reset your SPS stats?', ok: 'Reset', danger: true })) {
    try { await invoke('reset_sps'); await loadStats(); } catch (err) { showError('stats-error', err); }
  }
});

// --- pregnancy --------------------------------------------------------------

const LENGTHS = [[60, '1 hour'], [1440, '1 day'], [2400, '40 hours (1 h a week)'], [10080, '1 week'], [43200, '1 month'], [57600, '40 days (1 a week)'], [403200, '40 weeks (real time)']];
const LABOR = ['', 'Early labor', 'Water broke', 'Pushing', 'Born'];

/** Short: it has to fit a tile. The Pregnancy page tells the rest. */
function pregText(p) {
  if (p.labor) return p.eggs && p.labor > 2 ? (p.labor === 3 ? 'Laying' : 'Laid') : LABOR[p.labor];
  if (p.pregnant) {
    const kids = p.children ? `, ${plural(p.children, p.eggs ? 'egg' : 'baby', p.eggs ? 'eggs' : 'babies')}` : '';
    return `${p.week10 != null ? `Week ${Math.floor(p.week10 / 10)}` : 'Pregnant'}${p.paused ? ', paused' : kids}`;
  }
  if (p.waiting) return 'Waiting to find out';
  if (p.clutch) return `${plural(p.clutch, 'egg', 'eggs')} kept warm`;
  return 'Not pregnant';
}

function pregBy(live) {
  const v = live.preg ?? {};
  if (v.companion) return 'Pregnancy OSC';
  if (v.running) return 'Nyamote';
  return v.system ? 'The avatar' : v.kept ? 'Nyamote' : unworn('Nobody');
}

const preg = (cmd) => invoke('pregnancy', { cmd }).catch(showIntegError);

/** Which buttons fit now: rebuilt only when this changes, so typing is never interrupted. */
function pregShape(live) {
  const p = live?.pregnancy, v = live?.preg ?? {};
  return JSON.stringify([!!p?.pregnant, !!p?.paused, !!p?.waiting, !!p?.labor, p?.clutch ?? 0, v.system, v.companion, v.running, v.buttons, v.hiding, v.holes, live?.ogb, live?.streaming, avId(), live?.body?.suggest, p?.week10 >= 370]);
}

function pregnancyCards(i, live) {
  const c = i.adult.pregnancy, plan = c.plan ?? {};
  const set = (key, num) => (n, v) => { n.adult.pregnancy.plan[key] = num ? Number(v) : v; };
  const p = live.pregnancy ?? {}, v = live.preg ?? {};
  const btn = (text, cmd, danger, question) => el('button', { class: danger ? 'small danger' : 'small', onclick: async () => {
    if (!question || await ask(question[1], { title: question[0], ok: text, danger })) preg(cmd);
  } }, text);
  const cards = [card(
    toggle('Pregnancy', 'A growing belly, and a womb card on your panels.',
      c.enabled, (n, on) => { n.adult.pregnancy.enabled = on; }),
    c.enabled && liveRow('Status', 'live-pregnancy'),
    c.enabled && liveRow('Run by', 'live-preg-by'),
    c.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Pictures and numbers'), el('button', { class: 'small', onclick: () => showTab('preg') }, 'Open Pregnancy')),
    c.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Does everything work?'), el('button', { class: 'small', onclick: () => { showTab('preg'); pregBook.open('check'); } }, 'Check setup')),
    c.enabled && toggle('Use Nyamote', 'No other app needed. If Pregnancy OSC runs, it takes over.', plan.run, set('run')),
    c.enabled && toggle('Follow Pregnancy OSC', 'While it runs, its journal, births and kicks count here too.', plan.with_app, set('with_app')))];
  if (!c.enabled) return cards;

  const now = [];
  if (v.companion) {
    if (v.buttons) {
      if (!p.pregnant) now.push(tip(btn('Start', { do: 'start', week: 0 }), 'Get pregnant now, from week 0.'));
      else now.push(tip(btn('Pause / resume', { do: 'pause' }), 'Time stands still while paused.'), p.week10 >= 370 && btn('Start labor', { do: 'labor' }), btn('Stop', { do: 'stop' }, true, ['Stop the pregnancy?', 'It ends as if it never happened.']));
    } else now.push(el('span', { class: 'dim' }, 'Add App Controls to your avatar to control it from here.'));
  } else if (v.running) {
    if (p.pregnant) {
      now.push(btn(p.paused ? 'Resume' : 'Pause', { do: 'pause' }),
        !p.labor && btn('Start labor', { do: 'labor' }, false, ['Start labor now?', 'It goes on by itself from there.']),
        btn(p.eggs ? 'Lay the eggs' : 'Give birth', { do: 'birth' }, false, [p.eggs ? 'Lay the eggs now?' : 'Give birth now?', 'This ends the pregnancy.']),
        btn('Stop', { do: 'stop' }, true, ['Stop the pregnancy?', 'It ends as if it never happened.']));
    } else if (p.waiting) {
      now.push(btn('Find out now', { do: 'find_out' }), tip(btn('Used protection', { do: 'protected' }), 'This try doesn\'t count.'));
    } else now.push(tip(btn('Start', { do: 'start', week: 0 }), 'Get pregnant now, from week 0.'));
    if (p.clutch) now.push(btn('Hatch now', { do: 'hatch' }));
  }
  if (now.length || v.hiding) {
    const jump = v.running && p.pregnant && !p.labor;
    const week = el('input', { type: 'number', min: '0', max: '42', 'aria-label': 'Week' });
    week.value = String(Math.floor((p.week10 ?? 0) / 10));
    cards.push(flat(card(el('div', { class: 'row head' }, 'Now'), now.length > 0 && el('div', { class: 'row wrap' }, ...now.filter(Boolean)),
      v.hiding && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Your belly is hidden in this public instance.'), btn('Show here', { do: 'show_here' })),
      jump && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Jump to week'), el('span', { class: 'num' }, week,
        el('button', { class: 'small', onclick: () => preg({ do: 'jump', week: Math.min(42, Math.max(0, Math.round(Number(week.value)) || 0)) }) }, 'Go'))))));
  }
  cards.push(card(speciesRow(i, 'Your next babies and eggs will look like it.')));
  cards.push(sireCard(plan, set));
  cards.push(card(cumRow(i, 'Pregnancy'), el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Phrases and what it heard are in Speech recognition.'),
    el('button', { class: 'small', onclick: () => goTo('speech') }, 'Open'))));
  if (!plan.run) {
    if (v.companion && plan.with_app) cards.push(...feelCards(i, live, plan, set), chatboxLink('Kicks, labor, birth and the week.'));
    return cards;
  }

  const known = LENGTHS.some(([m]) => m === plan.length_min);
  cards.push(card(el('div', { class: 'row head' }, 'Pregnancy'),
    selectRow('Length', String(plan.length_min), [...LENGTHS.map(([m, t]) => [String(m), t]), ...(known ? [] : [[String(plan.length_min), `${plan.length_min} minutes`]])],
      (n, m) => { set('length_min', true)(n, m); if (p.pregnant && v.running) preg({ do: 'length', minutes: Number(m) }); }),
    toggle('One per avatar', 'Each avatar has its own pregnancy.', plan.per_avatar, set('per_avatar')),
    toggle('Extra size', 'With more babies, and when overdue. Needs Bigger Belly on the avatar.', plan.grow_extra, set('grow_extra')),
    toggle('Eggs', !plan.eggs && LAYS.includes(live.body?.species) ? `Eggs are laid, then hatch. ${SPECIES[live.body.species][0]}s usually lay them.` : 'Eggs are laid, then hatch.', plan.eggs, set('eggs')),
    plan.eggs && selectRow(['Hatch after', 'How long the eggs lie there.'], String(plan.hatch_h), [['1', '1 hour'], ['24', '1 day'], ['72', '3 days'], ['168', '1 week']], set('hatch_h', true))));
  cards.push(groupsCard(plan));
  cards.push(card(el('div', { class: 'row head' }, 'Getting pregnant'),
    toggle('From SPS', 'Someone finishing inside counts as a try.', plan.sps, set('sps')),
    plan.sps && liveRow(['Sockets', 'They can get you pregnant.'], 'live-preg-sockets'),
    plan.sps && selectRow(['They finish', 'When someone is done inside.'], plan.came, [['auto', 'Count it automatically'], ['ask', 'Ask me'], plan.came === 'param' && ['param', 'My parameter']].filter(Boolean), set('came')),
    plan.sps && plan.came !== 'param' && selectRow(['Noticed by', 'How Nyamote can tell.'], plan.guess, [['ending', 'How it ends'], ['hold', 'Deep for a while']], set('guess')),
    plan.sps && plan.came !== 'param' && el('p', { class: 'hint foot-note' }, plan.guess === 'hold' ? 'Counts once per session.' : 'Looks for thrusts, then deep and still, then out.'),
    plan.sps && plan.came !== 'param' && numberRow(['How deep', 'How far in they have to be.'], plan.depth, 5, 100, set('depth'), '%'),
    plan.sps && plan.came !== 'param' && plan.guess === 'hold' && numberRow(['How long', 'How long they have to stay that deep.'], plan.hold_s, 1, 600, set('hold_s'), 's'),
    plan.sps && selectRow(['Chance', 'Of getting pregnant, each time.'], plan.chance, [['cycle', `From my cycle (${Math.min(...nums().chances)}–${Math.max(...nums().chances)}%)`], ['hours', 'Hours I pick'], ['always', 'Always'], ['never', 'Never']], set('chance')),
    plan.sps && plan.chance === 'hours' && timeRow('Fertile from', plan.fertile_from, set('fertile_from', true)),
    plan.sps && plan.chance === 'hours' && timeRow('Until', plan.fertile_to, set('fertile_to', true)),
    plan.sps && plan.chance === 'hours' && el('p', { class: 'hint foot-note' }, `${nums().chances[3]}% in these hours, ${nums().chances[0]}% outside them.`),
    plan.sps && selectRow(['Result after', 'When you find out if you are.'], String(plan.wait_min), [['0', '5% of the length'], ['10', '10 minutes'], ['60', '1 hour'], ['1440', '1 day']], set('wait_min', true)),
    (plan.sps || plan.sire) && peopleRow(plan, set),
    plan.sps && advanced('preg', v.holes?.length && !v.holes.some((h) => h.counts),
      toggle('Any socket', 'Not only sockets named like a vagina.', plan.any_socket, set('any_socket')),
      ...holeRows(v),
      el('div', { class: 'row' }, el('span', { class: 'grow' }, el('b', {}, 'My parameter'),
        el('span', { class: 'hint' }, paramNote(plan.came_param) || 'A toggle on your avatar that counts right away.')),
        pickButton(plan.came_param, 'None', { title: 'They came inside', auto: 'None' }, (x) => saveInteg((n) => set('came_param')(n, x.slice(0, 128))))),
      (plan.came_param || plan.came === 'param') && toggle('Only this', 'Nyamote stops guessing.', plan.came === 'param', (n, on) => set('came')(n, on ? 'param' : 'ask')))));
  const join = plan.join ?? {}, joins = (key) => (n, on) => { n.adult.pregnancy.plan.join = { ...n.adult.pregnancy.plan.join, [key]: on }; };
  cards.push(card(el('div', { class: 'row head' }, 'Viewers join in'),
    toggle('Belly pats', 'The baby kicks back. Never moves a shocker or toy.', join.pat, joins('pat')),
    toggle('Guesses', 'How many, and which day. You hear who was right at the birth.', join.guess, joins('guess')),
    toggle('Name votes', 'They pick from names you wrote.', join.vote, joins('vote')),
    el('p', { class: 'hint foot-note' }, 'On panels with the Womb card.')));
  cards.push(card(el('div', { class: 'row head' }, 'Labor'),
    selectRow('Starts', plan.labor, [['surprise', 'Surprise, week 37–42'], ['due', 'On the due date'], ['manual', 'When I say']], set('labor')),
    numberRow('Takes', plan.labor_min, 1, 1440, set('labor_min'), 'min')));
  cards.push(card(el('div', { class: 'row head' }, 'Comfort and privacy'),
    toggle('Hide in public', 'In public instances the belly is hidden and labor waits.', plan.hide_public, set('hide_public')),
    toggle('Keep switches', 'Keeps Hide Belly and Fetal Sounds the same everywhere.', plan.follow, set('follow')),
    toggle('Show other parent', 'Everyone who can open the panel sees the name you picked.', plan.show_partner, set('show_partner'))));
  cards.push(...feelCards(i, live, plan, set, v.running && tip(btn('Try it', { do: 'kick' }), 'One kick, to feel how strong it is.')));
  cards.push(chatboxLink('Kicks, labor, birth and the week.'));
  return cards;
}

/** Minutes of the day as a time field. */
function timeRow(title, minutes, set) {
  const pad = (n) => String(n).padStart(2, '0');
  const input = el('input', { type: 'time', 'aria-label': title, onchange: (e) => {
    const [h, m] = e.target.value.split(':').map(Number);
    if (e.target.value) saveInteg((n) => set(n, h * 60 + m));
    else renderInteg();
  } });
  input.value = `${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`;
  return el('div', { class: 'row' }, el('span', { class: 'dim' }, title), input);
}

/** Each socket of the avatar worn now or last: counts or not, until the wearer goes back to the usual rule. */
function holeRows(v) {
  const id = avId(), holes = v.holes ?? [];
  if (!id || !holes.length) return [];
  const rows = holes.map((h) => toggle(h.name, h.picked ? 'Your pick' : '', h.counts, (n, on) => {
    const all = n.adult.pregnancy.plan.holes;
    all[id] = { ...all[id], [h.name]: on };
  }));
  if (holes.some((h) => h.picked)) rows.push(el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Your picks are for this avatar.'),
    el('button', { class: 'small', onclick: () => saveInteg((n) => { delete n.adult.pregnancy.plan.holes[id]; }), title: 'Nyamote decides again if it counts.' }, 'Reset')));
  return rows;
}

const peopleRow = (plan, set) => toggle('Save who was there', 'Saves who was in your instance, from VRChat\'s log. Erased once you pick the other parent, never sent.', plan.people, set('people'));

function sireCard(plan, set) {
  return card(el('div', { class: 'row head' }, 'Getting others pregnant'),
    toggle('I can get others pregnant', `When your plug finishes in someone: ${nums().sire}% chance each time.`, plan.sire, set('sire')),
    plan.sire && !plan.run && selectRow(['You finish', 'When you are done inside.'], plan.came === 'param' ? 'auto' : plan.came, [['auto', 'Count it automatically'], ['ask', 'Ask me']], set('came')),
    plan.sire && !plan.run && peopleRow(plan, set),
    plan.sire && plan.run && plan.came === 'param' && el('p', { class: 'hint foot-note' }, 'With "Only this" on for your parameter, use the button on the Pregnancy page.'));
}

/** Avatars that share one pregnancy, apart from all the others. */
function groupsCard(plan) {
  const id = avId(), name = avatarNow()?.name || 'Unnamed avatar', groups = plan.groups ?? [];
  const edit = (f) => saveInteg((n) => f(n.adult.pregnancy.plan.groups, n));
  const mine = groups.findIndex((g) => id in g.avatars);
  const rows = groups.map((g, k) => {
    const title = el('input', { type: 'text', maxlength: '40', spellcheck: 'false', 'aria-label': 'Name of the group', onchange: (e) => edit((gs) => { gs[k].name = e.target.value.trim() || 'Group'; }) });
    title.value = g.name;
    return el('div', { class: 'group' },
      el('div', { class: 'row' }, title, el('button', { class: 'small danger', onclick: async () => {
        if (await ask('The group\'s pregnancy ends. Its avatars go back to their own or the shared one.', { title: `Delete ${g.name}?`, ok: 'Delete', danger: true })) edit((gs) => { gs.splice(k, 1); });
      } }, 'Delete')),
      ...Object.entries(g.avatars).map(([a, n]) => el('div', { class: 'row' }, el('span', { class: 'ellipsis' }, n, a === id && el('span', { class: 'hint' }, status.avatar_id ? 'You wear it now' : 'You wore it last')),
        el('button', { class: 'small', onclick: () => edit((gs) => { delete gs[k].avatars[a]; }) }, 'Take out'))),
      id && mine !== k && el('div', { class: 'row' }, el('span', { class: 'dim ellipsis' }, name), el('button', { class: 'small', onclick: () => edit((gs) => {
        gs.forEach((x) => { delete x.avatars[id]; });
        gs[k].avatars[id] = name;
      }) }, 'Add this avatar')),
      el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Another avatar'), el('button', { class: 'small', onclick: async () => {
        const a = await pickAvatar(`Add to ${g.name}`, Object.keys(g.avatars));
        if (a) edit((gs) => {
          const to = gs.find((x) => x.id === g.id);
          if (!to) return;
          gs.forEach((x) => { delete x.avatars[a.id]; });
          to.avatars[a.id] = a.name;
        });
      } }, 'Pick')));
  });
  return card(el('div', { class: 'row head' }, 'Avatar groups', groups.length < 20 && el('button', { class: 'small', onclick: () => { folds.set('pregnancy-Avatar groups', true); edit((gs) => {
    gs.push({ id: crypto.randomUUID(), name: `Group ${gs.length + 1}`, avatars: id && mine < 0 ? { [id]: name } : {} });
  }); } }, 'New group')), ...rows,
    el('p', { class: 'hint foot-note' }, 'Avatars in a group share one pregnancy.'));
}

/** Kicks, contractions and births on the wearer's own devices. */
function feelCards(i, live, plan, set, tryIt) {
  const s = plan.shock, sset = (key, num) => (n, v) => { n.adult.pregnancy.plan.shock[key] = num ? Number(v) : v; };
  const any = (x) => x.kicks || x.contractions || x.birth;
  const os = i.adult.openshock, ps = i.adult.pishock;
  const list = [
    ...(os.enabled && os.token != null ? [...new Map([...Object.entries(os.shockers).map(([id, c]) => [id, c.name || id]), ...(live.shockers_found ?? [])])].map(([id, name]) => [id, name, os.shockers[id], (n) => n.adult.openshock.shockers, id, [300, 30000]]) : []),
    ...(ps.enabled && ps.apikey != null ? Object.entries(ps.shockers).filter(([, p]) => p.code != null).map(([id, p]) => [`ps:${id}`, p.caps.name || `PiShock ${id}`, p.caps, (n) => n.adult.pishock.shockers, id, [1000, 15000]]) : []),
  ];
  // A real shock from the belly needs one clear yes.
  const sure = async (next) => {
    const now = any(s) && s.how === 'shock' && s.shockers.length, then = any(next) && next.how === 'shock' && next.shockers.length;
    return now && (s.app || !next.app) || !then || ask('Real shocks, at any moment. Safety mode stops it.', { title: 'Let your belly shock you?', ok: 'Turn on', danger: true });
  };
  const change = async (f) => {
    const next = structuredClone(s);
    f(next);
    if (await sure(next)) await saveInteg((n) => { f(n.adult.pregnancy.plan.shock); });
    else renderInteg();
  };
  const flip = (title, hint, key) => {
    const input = el('input', { type: 'checkbox', onchange: (e) => { const on = e.target.checked; change((x) => { x[key] = on; }); } });
    input.checked = s[key];
    return el('label', { class: 'row switch' }, el('span', {}, title, hint && el('span', { class: 'hint' }, hint)), input, el('span', { class: 'knob' }));
  };
  const how = el('select', { onchange: (e) => { const x = e.target.value; change((n) => { n.how = x; }); } }, ...[['vibrate', 'Vibrate'], ['shock', 'Shock'], ['beep', 'Beep']].map(([v, t]) => el('option', { value: v }, t)));
  how.value = s.how;
  const pick = ([id, name, caps, where, key, range]) => {
    const on = s.shockers.includes(id), own = caps ?? { name, exposed: false, shock_enabled: false, max_intensity: 25, max_duration_ms: 1000, cooldown_ms: 1000 };
    const cap = (f) => (n, v) => { const x = where(n)[key]; (x.caps ?? x)[f] = v; };
    const input = el('input', { type: 'checkbox', onchange: async (e) => {
      const yes = e.target.checked, shockers = yes ? [...s.shockers, id] : s.shockers.filter((x) => x !== id);
      if (!await sure({ ...s, shockers })) return renderInteg();
      await saveInteg((n) => {
        n.adult.pregnancy.plan.shock.shockers = shockers;
        // One the wearer never set up yet: the usual limits, and hidden from panels.
        if (yes && !where(n)[key]) where(n)[key] = own;
      });
    } });
    input.checked = on;
    return [el('label', { class: 'row switch' }, el('span', {}, name, el('span', { class: 'hint' }, on ? `At most ${own.max_intensity}% for ${own.max_duration_ms / 1000} s` : 'Not used')), input, el('span', { class: 'knob' })),
      // The ones on panels have these under OpenShock or PiShock.
      on && !own.exposed && numberRow('Max strength', own.max_intensity, 1, 100, cap('max_intensity'), '%'),
      on && !own.exposed && numberRow('Max length', own.max_duration_ms, range[0], range[1], cap('max_duration_ms'), 'ms')];
  };
  return [
    card(el('div', { class: 'row head' }, 'Feel it', tryIt),
      numberRow(['Toys', 'How strong they buzz with kicks and labor.'], plan.feel, 0, 100, set('feel'), '%'),
      !LINUX && numberRow(['VR controllers', 'The same, in your hands.'], plan.feel_vr, 0, 100, set('feel_vr'), '%'),
      numberRow(['OscGoesBrrr', 'The same, for toys it runs.'], plan.feel_ogb, 0, 100, set('feel_ogb'), '%'),
      plan.feel_ogb > 0 && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'OscGoesBrrr'), el('span', {}, live.ogb ? 'Found' : 'Not running')),
      el('p', { class: 'hint foot-note' }, `0 is off. Toys never go above their max.${plan.feel_ogb > 0 ? ' In OscGoesBrrr, add a VRC Avatar Parameter link named Nyamote/Belly.' : ''}${live.preg?.companion ? ' If Pregnancy OSC moves your toys too, turn it off in one of them.' : ''}`)),
    card(el('div', { class: 'row head' }, 'Shockers'),
      list.length === 0 ? el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Set up OpenShock or PiShock first.'), el('button', { class: 'small', onclick: () => goTo('openshock') }, 'Open OpenShock')) : null,
      list.length > 0 && flip('Kicks', 'Weaker for little kicks. At most every 20 seconds.', 'kicks'),
      list.length > 0 && flip('Contractions', 'Stronger as labor goes on.', 'contractions'),
      list.length > 0 && flip('Birth', 'Once, at full strength.', 'birth'),
      list.length > 0 && any(s) && flip('From Pregnancy OSC too', 'Leave off if that app moves your shockers itself.', 'app'),
      ...(list.length > 0 && any(s) ? [
        el('div', { class: 'row' }, el('span', { class: 'dim' }, 'What it does'), how),
        numberRow(['Kick strength', 'For the biggest kicks.'], s.strength, 1, 100, sset('strength', true), '%'),
        numberRow('Length', s.ms, 300, 15000, sset('ms', true), 'ms'),
        el('div', { class: 'row head' }, 'With these'), ...list.flatMap(pick)] : []),
      list.length > 0 && el('p', { class: 'hint foot-note' }, 'Can shock even with Allow shock off. Safety mode, a safety trigger or the panel lock stops it. Stopping sharing does not.'))];
}

const goTo = (id) => { integFilter = 'all'; integSel = id; renderInteg(); };
const meters = (m) => num.format(m);

const SPEECH_LANGS = [['en', 'English'], ['fr', 'French'], ['de', 'German'], ['es', 'Spanish']];

/** Why it doesn't listen for cumming now. */
const QUIET = {
  no_contact: 'No contact right now.',
  no_avatar: 'Waiting for your avatar.',
  no_zones: 'This avatar has no plug or socket that counts.',
  other_socket: 'Someone is in a socket that doesn\'t count.',
  plug_off: 'You are in someone. Turn on "While inside someone" to listen then.',
};
/** What came of a phrase. */
const HEARD = { counted: 'Counted', already: 'Already counted', would: 'Would count', no: 'Wouldn\'t count' };

function speechText(s) {
  switch (s?.state?.is) {
    case 'unsupported': return 'Not on this system';
    case 'waiting': return anyPack(s) ? 'Not listening' : 'Needs the language pack';
    case 'loading': return 'Starting';
    case 'no_vrchat': return 'VRChat isn\'t running';
    case 'listening': return 'Listening';
    case 'failed': return s.state.why;
    default: return 'Off';
  }
}

function packText(p) {
  p ??= {};
  if (p.is === 'ready') return 'Downloaded';
  if (p.is === 'downloading') return p.n === 100 ? 'Unpacking' : `Downloading, ${p.n}%`;
  return p.is === 'failed' ? `Didn't work: ${p.n}` : 'Not downloaded';
}

/** What rebuilds the Speech recognition page; the percent only changes its text. */
function speechShape(live) {
  const s = live?.speech ?? {};
  const t = live?.teach ?? {};
  return [mics, s.better?.is, s.better_mb, t.on, t.heard, t.learned, s.state?.is === 'unsupported', s.pack?.is, s.mb, s.pack2?.is, s.mb2, s.unknown, s.heard?.[0]?.at, s.heard?.length];
}

/** One language and one download for everything that listens, and a switch for each of those. */
/** Leads to the integration a switch is for, and says when that one is off. */
function openRow(id, on, name, off = `${name} is off. Turn it on there first.`) {
  return el('div', { class: on ? 'row' : 'row keep' }, el('span', { class: 'hint' }, on ? `More options are in ${name}.` : off),
    el('button', { class: 'small', onclick: () => goTo(id) }, `Open ${name}`));
}

const SPS_LINE = '♡ {thrusts} thrusts in {time}', WEEK_LINE = '♡ Week {week}, {left} to go';

/** Every line Nyamote can write in the chatbox: its switch, its text and when. */
function chatboxCards(i) {
  const s = i.adult.sps, preg = i.adult.pregnancy, plan = preg.plan, on = i.chatbox.enabled;
  const set = (f) => (n, v) => { n.adult.pregnancy.plan[f] = v; };
  const cards = [card(
    toggle('Chatbox', 'Shows lines over your head. Everyone near you can read them.', on, (n, v) => { n.chatbox.enabled = v; }),
    on && el('p', { class: 'hint foot-note' }, 'One line at a time, and none in Safety mode.'))];
  if (!on) return cards;
  const c = i.chatbox;
  cards.push(card(captionSwitch(i),
    c.captions && !i.speech.enabled && openRow('speech', false, 'Speech recognition'),
    ...(c.captions && i.speech.enabled ? [
      toggle('Also while muted', 'Your microphone stays on when you mute in VRChat.', c.captions_muted, (n, v) => { n.chatbox.captions_muted = v; }),
      liveRow('Status', 'live-caption'),
      liveRow('Shows now', 'live-caption-text'),
      el('p', { class: 'hint foot-note' }, 'Words missing? Check the Chatbox Language Filter in VRChat\'s safety settings.')] : [])));
  cards.push(card(toggle('Changes', 'Shows which controls people just changed, never who.', c.changes, (n, v) => { n.chatbox.changes = v; })));
  cards.push(card(toggle('SPS stats', 'Shows during a session.', s.chatbox, (n, v) => { n.adult.sps.chatbox = v; }),
    s.chatbox && textRow('Text', s.chat_text, (n, v) => { n.adult.sps.chat_text = v || SPS_LINE; }, { maxlength: '144', 'aria-label': 'SPS stats text' }),
    s.chatbox && el('p', { class: 'hint foot-note' }, 'Use {thrusts}, {time}, {pace}, {depth}, {today} or {total}.'),
    s.chatbox && !s.enabled && openRow('sps', false, 'SPS stats')));
  cards.push(vorePage.chatCard(i));
  const lines = plan.chat_events || plan.chat_week;
  cards.push(card(el('div', { class: 'row head' }, 'Pregnancy'),
    toggle('Events', 'Kicks, labor, birth and the answer.', plan.chat_events, set('chat_events')),
    toggle('Week', 'Written now and then, for a few seconds.', plan.chat_week, set('chat_week')),
    plan.chat_week && numberRow(['Every', 'How often it is written.'], plan.chat_every, 1, 240, set('chat_every'), 'min'),
    plan.chat_week && textRow('Text', plan.chat_text, (n, v) => { n.adult.pregnancy.plan.chat_text = v || WEEK_LINE; }, { maxlength: '144', 'aria-label': 'Week text' }),
    plan.chat_week && el('p', { class: 'hint foot-note' }, 'Use {week}, {babies} or {left}.'),
    lines && el('p', { class: 'hint foot-note' }, 'Nothing is written while your belly is hidden.'),
    lines && !(preg.enabled && plan.run) && openRow('pregnancy', false, 'Pregnancy', 'It needs "Use Nyamote" on in Pregnancy.')));
  return cards;
}

const meet = (cmd) => invoke('meet', { cmd }).catch(showIntegError);

/** Sharing the panel and partnering up with someone who stands next to you. */
function meetCard(i) {
  const on = i.nearby.meet;
  return card(toggle('Share panels and partner up', 'Stand close, press a button, and both say yes.', on, (n, v) => { n.nearby.meet = v; }),
    on && el('div', { class: 'row' }, el('span', {}, 'Share my panel', el('span', { class: 'hint' }, 'Your primary panel, for one person.')),
      el('button', { class: 'small', id: 'meet-panel', onclick: () => meet({ do: 'offer', kind: meetKind() === 'panel' ? null : 'panel' }) }, 'Share')),
    on && el('div', { class: 'row' }, el('span', {}, 'Partner up', el('span', { class: 'hint' }, 'You become friends with each other\'s panel.')),
      el('button', { class: 'small', id: 'meet-partner', onclick: () => meet({ do: 'offer', kind: meetKind() === 'partner' ? null : 'partner' }) }, 'Start')),
    on && el('p', { class: 'hint foot-note' }, 'Your avatar\'s menu has these buttons too. The other one sees your Nyamote name.'));
}

/** Partners who are close now, and the crystal above both heads. */
function linkCard(i) {
  const n = i.nearby;
  if (!n.meet) return null;
  return card(el('div', { class: 'row' }, el('span', {}, 'Linked now', el('span', { class: 'hint', id: 'linked-hint' })), el('span', { class: 'dim', id: 'linked-now' })),
    toggle('Unlink when far', 'Ends the link after 90 seconds out of reach.', n.far, (s, v) => { s.nearby.far = v; }));
}

/** What partners do together while they are linked. All of it goes through the server. */
function closeCard(i) {
  const n = i.nearby, set = (f) => (s, v) => { s.nearby[f] = v; };
  if (!n.meet) return null;
  return card(el('div', { class: 'row head' }, 'While linked'),
    toggle('Heat spreads', 'Their heat makes you aroused, and yours them.', n.heat, set('heat')),
    n.heat && !i.adult.arousal?.enabled && openRow('arousal', false, 'Z Arousal', 'To feel it, turn on Z Arousal.'),
    toggle('Finishing together', 'Counts when you both come within 10 seconds.', n.both, set('both')),
    toggle('Headpats by name', 'You both see who patted whom.', n.pats, set('pats')),
    n.pats && !i.counters.headpat.enabled && openRow('counters', false, 'Counters', 'To count yours, turn on Headpats.'),
    el('div', { class: 'row dim', id: 'close-last', hidden: true }),
    el('p', { class: 'hint foot-note' }, 'Both need these on. Your avatars only say who you are, our server passes on the rest.'));
}

/** Who patted them the most. */
function drawPats(pats) {
  const box = $('live-pats');
  if (box) fill(box, pats.map(([name, n]) => el('div', { class: 'row' }, el('span', { class: 'dim' }, pregBook.who(name)), el('span', {}, num.format(n)))), [pats, pregBook.streaming()]);
}

/** One pregnancy for both, through the server, also after they part. */
function carryCard(i) {
  const n = i.nearby;
  const pick = el('select', { 'aria-label': 'Share pregnancies with', onchange: async () => {
    const to = pick.value;
    if (to === 'anyone' && !await ask('Strangers you had sex with then follow your pregnancy and see your Nyamote name.', { title: 'Share with anyone?', ok: 'Turn on' })) return renderInteg();
    saveInteg((s) => { s.nearby.carry_who = to; });
  } }, el('option', { value: 'friends' }, 'Friends on Nyamote'), el('option', { value: 'anyone' }, 'Anyone close by'));
  pick.value = n.carry_who;
  return card(toggle('Share pregnancies', 'You both see the same result and progress, also when apart.', n.carry, (s, v) => { s.nearby.carry = v; }),
    n.carry && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'With'), pick),
    n.carry && el('p', { class: 'hint foot-note' }, 'Goes through our server until the birth. Both need this on.'),
    n.carry && !(i.adult.pregnancy.enabled) && openRow('pregnancy', false, 'Pregnancy'));
}

/** What the avatar lacks for something that came with a newer package, or null. */
function lacks(has, live) {
  if (has) return null;
  if (!status?.avatar_id) return 'Waiting for VRChat.';
  return live.nearby?.ready ? 'Update your avatar with our newest Unity package.' : 'Needs "Talk to other avatars" from our Unity package.';
}

/** Toy patterns from the avatar's menu, to people close by and from them. */
function patternCard(i) {
  const n = i.nearby, set = (f) => (s, v) => { s.nearby[f] = v; };
  return card(toggle('Toy patterns', 'Play yours on their toys from your menu, and feel theirs.', n.patterns, set('patterns')),
    n.patterns && el('div', { id: 'pattern-now', class: 'rows' }),
    n.patterns && numberRow(['Stop after', 'When others play a pattern on your toys.'], n.pattern_min, 1, 30, set('pattern_min'), 'min'),
    n.patterns && el('p', { class: 'hint foot-note' }, 'Draw yours on the website. Only friends you allow there reach your toys, while you share.'));
}

function drawPattern(p) {
  const box = $('pattern-now');
  if (!box) return;
  const { sent, by } = p ?? {}, stop = (cmd) => el('button', { class: 'small', onclick: () => meet(cmd) }, 'Stop');
  const row = (title, text, cmd) => el('div', { class: 'row' }, el('span', {}, title, el('span', { class: 'hint' }, text)), stop(cmd));
  fill(box, [
    sent && row(sent.name ? `You play "${sent.name}"` : 'Starting…', sent.on.length ? `Felt by ${sent.on.map(pregBook.who).join(', ')}` : 'Nobody close feels it yet.', { do: 'pattern', slot: null }),
    by && row(`${pregBook.who(by.name)} plays on your toys`, by.pattern, { do: 'pattern_stop' }),
  ].filter(Boolean), [sent, by, pregBook.streaming()]);
}

/** The switch in the avatar's menu, and what it may do. */
function autoCard(i) {
  const n = i.nearby, set = (f) => (s, v) => { s.nearby[f] = v; };
  if (!n.meet) return null;
  const pick = el('select', { 'aria-label': 'With', onchange: async () => {
    const to = pick.value;
    if (to === 'anyone' && !await ask('Strangers next to you get what you share, without asking. Safety mode stops it.', { title: 'Share with anyone?', ok: 'Turn on', danger: true })) return renderInteg();
    saveInteg((s) => set('auto_who')(s, to));
  } }, el('option', { value: 'friends' }, 'Friends on Nyamote'), el('option', { value: 'anyone' }, 'Anyone close by'));
  pick.value = n.auto_who;
  const who = el('div', { class: 'row' }, el('span', { class: 'dim' }, 'With'), pick);
  const box = card(
    el('label', { class: 'row switch' }, el('span', {}, 'Auto share', el('span', { class: 'hint', id: 'auto-hint' })),
      el('input', { type: 'checkbox', id: 'auto-on', onchange: (e) => meet({ do: 'auto', on: e.target.checked }) }), el('span', { class: 'knob' })),
    who,
    toggle('My panel', 'You use each other\'s panels without asking.', n.auto_panel, set('auto_panel')),
    n.auto_who === 'anyone' && n.auto_panel && el('p', { class: 'hint warn foot-note' }, 'Strangers next to you can then control all that is on your panel.'),
    toggle('Partner up', 'You become partners without asking.', n.auto_partner, set('auto_partner')),
    n.auto_who === 'anyone' && n.auto_partner && el('p', { class: 'hint warn foot-note' }, 'Strangers can then become partners and keep access to your panel.'));
  box.id = 'auto-card';
  return box;
}

/** The panels others gave the wearer in game. */
const panelsCard = () => el('div', { class: 'card rows' }, el('div', { class: 'row' }, el('b', {}, 'Panels you got')), el('div', { id: 'meet-panels', class: 'rows' }));

function drawPanels(list) {
  const box = $('meet-panels');
  if (box) fill(box, list.length ? list.map((p) => el('div', { class: 'row' }, el('span', {}, pregBook.who(p.name)),
    el('button', { class: 'small', onclick: () => meet({ do: 'open', id: p.id }) }, 'Open')))
    : [el('div', { class: 'row' }, el('span', { class: 'dim' }, 'None yet'))], list.map((p) => p.id));
}
const meetKind = () => status?.integrations?.meet?.offering ?? null;

/** Questions on Home: from avatars close by, and from people who said yes to yours. */
function meetAsks(s) {
  const m = s.integrations?.meet ?? {};
  const row = (who, text, ...buttons) => el('div', { class: 'card join' }, el('span', { class: 'grow' }, el('b', {}, who), text), ...buttons);
  const two = (yes, no) => [el('button', { class: 'small primary', onclick: () => meet(yes) }, 'Yes'), el('button', { class: 'small', onclick: () => meet(no) }, 'No')];
  const by = s.integrations?.patterns?.by;
  return [
    ...(by ? [row(pregBook.who(by.name), ` plays "${by.pattern}" on your toys.`, el('button', { class: 'small', onclick: () => meet({ do: 'pattern_stop' }) }, 'Stop'))] : []),
    ...(m.near ?? []).map((n) => (n.waits
      ? row('Waiting for their yes', n.kind === 'panel' ? ' Then their panel opens in your browser.' : ' Then you are partners.')
      : row('Someone close', n.kind === 'panel' ? ' shares their panel. Ask to open it?' : ' wants to partner up.',
        ...two({ do: 'near', code: n.code, yes: true }, { do: 'near', code: n.code, yes: false })))),
    ...(m.asks ?? []).map((a) => row(pregBook.who(a.name), a.kind === 'panel' ? ' wants to use your panel.' : ' wants to partner up.',
      ...two({ do: 'answer', id: a.id, yes: true }, { do: 'answer', id: a.id, yes: false }))),
  ];
}

/** On the pages of both integrations it needs. */
const captionSwitch = (i) => toggle('Live captions', 'Shows every word you say, uncensored, so deaf friends can read along.', i.chatbox.captions, (n, v) => { n.chatbox.captions = v; });

function captionText(c, s) {
  if (s?.pack?.is !== 'ready' && !(integ?.speech.better && s?.better?.is === 'ready')) return 'Needs the language pack';
  const still = { no_vrchat: 'VRChat isn\'t running', muted: 'You are muted in VRChat', mute_unknown: 'Mute and unmute once in VRChat', safety: 'Paused: Safety mode is on' }[c?.still];
  if (c?.state?.is === 'failed') return c.state.why;
  return still ?? { loading: 'Starting', listening: 'Listening' }[c?.state?.is] ?? 'Not listening';
}

/** In an integration that can write in the chatbox: the way to its line. */
function chatboxLink(what) {
  return card(el('div', { class: 'row' }, el('span', {}, 'Chatbox', el('span', { class: 'hint' }, what)),
    el('button', { class: 'small', onclick: () => goTo('chatbox') }, 'Open Chatbox')));
}

/** The microphones of this PC, asked for when the page opens. */
let mics = [], micsAt = 0;
function loadMics() {
  if (Date.now() - micsAt < 5000) return;
  micsAt = Date.now();
  invoke('microphones').then((list) => {
    if (JSON.stringify(list ?? []) === JSON.stringify(mics)) return;
    mics = list ?? [];
    renderInteg();
  }).catch(() => { /* The default one is still there. */ });
}

/** Which microphone everything here listens to. */
function micRow(v) {
  loadMics();
  const gone = v.mic && !mics.some((m) => m.id === v.mic);
  const row = selectRow(['Microphone', gone && mics.length ? 'Not connected, using the default one.' : ''], v.mic || '',
    [['', 'Default'], ...mics.map((m) => [m.id, m.name]), ...(gone ? [[v.mic, v.mic_name || 'Your microphone']] : [])],
    (n, id) => { n.speech.mic = id; n.speech.mic_name = mics.find((m) => m.id === id)?.name ?? (id ? n.speech.mic_name : ''); });
  row.querySelector('select').addEventListener('pointerdown', loadMics);
  return row;
}

function voiceCards(i, live) {
  const v = i.speech, s = live.speech ?? {};
  // One download at a time.
  const busy = [s.pack, s.pack2, s.better].some((p) => p?.is === 'downloading');
  const second = v.second !== v.lang && v.second;
  const name = (l) => SPEECH_LANGS.find(([id]) => id === l)?.[1] ?? l;
  const pack = (lang, p, mb, id) => [
    el('div', { class: 'row' }, el('span', { class: 'dim' }, second ? `${name(lang)} pack` : 'Language pack'), el('span', { id }, packText(p))),
    p?.is !== 'ready' && !busy && el('div', { class: 'row wrap' },
      el('button', { class: 'small primary', onclick: () => invoke('download_speech', { lang }).catch(showIntegError) }, `Download${second ? ` ${name(lang)}` : ''} (${mb} MB)`))];
  const cards = [card(
    toggle('Speech recognition', 'Turns speech into text on this PC. The sound is never saved or sent.', v.enabled, (n, on) => { n.speech.enabled = on; }),
    v.enabled && selectRow('Language', v.lang, SPEECH_LANGS, (n, lang) => {
      n.speech.lang = lang;
      if (n.speech.second === lang) n.speech.second = null;
      Object.assign(n.speech.cum, { count: [], close: [] });
    }),
    v.enabled && selectRow('Second language', second || '', [['', 'None'], ...SPEECH_LANGS.filter(([id]) => id !== v.lang)], (n, lang) => { n.speech.second = lang || null; }),
    v.enabled && second && el('p', { class: 'hint foot-note' }, 'A backup for the first. Uses about twice the memory.'),
    v.enabled && micRow(v),
    ...(v.enabled ? pack(v.lang, s.pack, s.mb, 'live-speech-pack') : []),
    ...(v.enabled && second ? pack(second, s.pack2, s.mb2, 'live-speech-pack2') : []),
    v.enabled && (s.pack?.is !== 'ready' || (second && s.pack2?.is !== 'ready')) && el('p', { class: 'hint foot-note' }, 'From github.com and alphacephei.com (Vosk).'))];
  if (!v.enabled) return cards;
  cards.push(card(el('div', { class: 'row head' }, 'Use it for'),
    toggle('Height', 'Say "Bigger" or "Smaller" to change size.', i.height.voice, (n, on) => { n.height.voice = on; }),
    i.height.voice && openRow('height', i.height.enabled, 'Height'),
    captionSwitch(i),
    i.chatbox.captions && openRow('chatbox', i.chatbox.enabled, 'Chatbox'),
    openRow('kink', !!(i.adult.kink?.enabled && i.adult.kink.words.on), 'Kinks', 'Trigger words are in Kinks.'),
    liveRow('In use', 'live-mics'),
    el('p', { class: 'hint foot-note' }, 'It opens only for what is on here. Speech recognition alone opens nothing.')));
  cards.push(card(
    toggle('Better captions', 'Far fewer wrong words in live captions. Knows 25 languages by itself.', v.better, (n, on) => { n.speech.better = on; }),
    v.better && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Download'), el('span', { id: 'live-speech-better' }, packText(s.better))),
    v.better && s.better?.is !== 'ready' && !busy && el('div', { class: 'row wrap' },
      el('button', { class: 'small primary', onclick: () => invoke('download_better').catch(showIntegError) }, `Download (${s.better_mb} MB)`)),
    v.better && el('p', { class: 'hint foot-note' }, 'Uses about 1 GB of memory while captions are on. Parakeet by NVIDIA (CC BY 4.0), from github.com.')));
  cards.push(cumCard(i, live));
  const lesson = teachCard(i, live);
  if (lesson) cards.push(lesson);
  return cards;
}

const HEIGHT_DID = { limit: 'already at your limit', no_height: 'height not known yet', busy: 'Jackal is still busy' };
const HEIGHT_PAUSED = { safety: 'Safety mode', panel_lock: 'panel lock' };

const anyPack = (s) => s?.pack?.is === 'ready' || s?.pack2?.is === 'ready';
function heightVoiceText(h, s) {
  if (!anyPack(s)) return 'Needs the language pack';
  switch (h?.state?.is) {
    case 'loading': return 'Starting';
    case 'no_vrchat': return 'VRChat isn\'t running';
    case 'listening': return h.paused ? `Only you (${HEIGHT_PAUSED[h.paused]})` : 'Listening';
    case 'failed': return h.state.why;
    default: return h?.paused ? `Paused (${HEIGHT_PAUSED[h.paused]})` : 'Not listening';
  }
}

function heightLast(h) {
  const l = h?.last;
  if (!l) return 'Nothing yet';
  const who = l.mine ? 'you' : `someone, loudness ${l.loud}`;
  return `${l.way === 'bigger' ? 'Bigger' : 'Smaller'} (${who})${HEIGHT_DID[l.did] ? `: ${HEIGHT_DID[l.did]}` : ''}`;
}

/** What one step does from here, both ways. */
function heightStep(h) {
  if (!h.meters) return 'Not known yet';
  const m = (x) => `${meters(x)} m`;
  return [h.down && `${m(h.down)} ←`, m(h.meters), h.up && `→ ${m(h.up)}`].filter(Boolean).join(' ') + (h.up || h.down ? '' : ', at your limit');
}

const JACKAL_STEPS = [['next', 'Jackal\'s next size'], ['double', 'Double or half'], ['cm1', '1 cm'], ['cm5', '5 cm'], ['cm25', '25 cm'], ['m1', '1 m'], ['m5', '5 m'], ['m25', '25 m']];
const JACKAL_SPEEDS = [['', 'As in my avatar\'s menu'], ['0', 'Instant'], ...['3 seconds', '5 seconds', '10 seconds', '30 seconds', '1 minute', '2 minutes', '3 minutes', '5 minutes', '10 minutes'].map((t, n) => [String(n + 1), t])];

/** How much a step is, and how long it takes. */
function stepRows(h, live) {
  if (live.jackal) return [
    live.jackal_fine && selectRow(['Amount', 'How much you change each time.'], h.jackal_by, JACKAL_STEPS, (n, v) => { n.height.jackal_by = v; }),
    live.jackal_speed && selectRow(['Growth', 'How long Jackal takes for it.'], h.jackal_speed == null ? '' : String(h.jackal_speed), JACKAL_SPEEDS, (n, v) => { n.height.jackal_speed = v === '' ? null : Number(v); })];
  const slow = h.grow_s > 0;
  return [
    selectRow('Change by', h.by, [['percent', 'Percent'], ['cm', 'Centimetres'], ['m', 'Metres']], (n, v) => {
      n.height.by = v;
      if (v === 'm') n.height.add = Math.max(1, Math.round(n.height.add));
      if (v === 'cm' && h.by !== 'cm') n.height.add = 0.1;
    }),
    h.by === 'percent' ? numberRow(['Amount', 'How much you change each time.'], h.step, 1, 100, (n, v) => { n.height.step = v; }, '%')
      : h.by === 'cm' ? numberRow(['Amount', 'How much you change each time.'], Math.round(h.add * 100), 1, 1000, (n, v) => { n.height.add = v / 100; }, 'cm')
        : numberRow(['Amount', 'How much you change each time.'], Math.round(h.add), 1, 100, (n, v) => { n.height.add = v; }, 'm'),
    selectRow('Growth', slow ? 'slow' : 'now', [['now', 'Instant'], ['slow', 'Slow']], (n, v) => { n.height.grow_s = v === 'slow' ? 10 : 0; }),
    slow && numberRow(['Takes', 'How long one step lasts.'], h.grow_s, 1, 3600, (n, v) => { n.height.grow_s = v; }, 's')];
}

/** Bigger and Smaller: with which system, how far, how fast, and who may say it. */
function heightCards(i) {
  const h = i.height, on = h.enabled, live = status?.integrations?.height ?? {}, jackal = !!live.jackal;
  const [lo, hi] = jackal ? [0.01, 10000] : [0.1, 100];
  const limit = (title, key) => {
    const input = el('input', { type: 'number', min: String(lo), max: String(hi), step: '0.1', 'aria-label': title, onchange: (e) => {
      const v = Number(e.target.value);
      if (!e.target.value || !Number.isFinite(v)) return renderInteg();
      saveInteg((n) => {
        n.height[key] = Math.min(hi, Math.max(lo, v));
        if (n.height.min > n.height.max) n.height[key === 'min' ? 'max' : 'min'] = n.height[key];
      });
    } });
    // Settings hold short numbers; what comes back has all of its digits.
    input.value = String(Number(h[key].toFixed(2)));
    return el('div', { class: 'row' }, el('span', { class: 'dim' }, title), el('span', { class: 'num' }, input, el('span', { class: 'dim' }, 'm')));
  };
  const press = (way, text) => el('button', { class: 'small', onclick: () => invoke('resize', { way }).catch(showIntegError) }, text);
  const cards = [card(
    toggle('Height', 'Grow or shrink, one step at a time.', on, (n, v) => { n.height.enabled = v; }),
    on && el('p', { class: 'hint foot-note' }, jackal ? 'Uses Jackal Scaling on this avatar. Its OSC program has to run.' : 'Works in worlds that allow avatar scaling.'),
    on && limit('Smallest', 'min'),
    on && limit('Biggest', 'max'),
    ...(on ? stepRows(h, live) : []),
    on && liveRow('Height now', 'live-height'),
    on && liveRow('Step', 'live-height-step'),
    on && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Try it'), el('span', { class: 'num' }, press('smaller', 'Smaller'), press('bigger', 'Bigger'))))];
  if (!on) return cards;
  cards.push(stageCards.spurts(i, live), stageCards.stages(i));
  if (i.adult.kink?.enabled && i.adult.kink.grow.on || i.streaming?.actions.some((a) => a.does.do === 'grow')) {
    cards.push(card(toggle('Shrink back', 'After you grew from Kinks or a stream.', h.back, (n, v) => { n.height.back = v; }),
      h.back && numberRow(['After', 'With nothing new that makes you grow.'], h.back_after, 1, 600, (n, v) => { n.height.back_after = v; }, 'min'),
      h.back && numberRow('It takes', h.back_over, 1, 60, (n, v) => { n.height.back_over = v; }, 'min')));
  }
  if (!i.speech.enabled || !h.voice) {
    cards.push(card(el('div', { class: 'row' }, el('span', {}, 'Change it with your voice', el('span', { class: 'hint' }, 'Turn on Speech recognition and its Height switch.')),
      el('button', { class: 'small', onclick: () => goTo('speech') }, 'Open'))));
    return cards;
  }
  const crowd = el('input', { type: 'checkbox', onchange: async (e) => {
    const yes = e.target.checked;
    if (yes && !await ask('Listens to everyone you can hear while VRChat runs. Never saved or sent. Let the people you\'re with know.',
      { title: 'Listen to other people?', ok: 'Turn on' })) { e.target.checked = false; return; }
    saveInteg((n) => { n.height.others = yes; });
  } });
  crowd.checked = h.others;
  cards.push(card(el('div', { class: 'row head' }, 'With your voice'),
    toggle('Voice control', 'Your microphone is on while VRChat runs, even when muted there. It can pick up people in your room.', h.mic, (n, v) => { n.height.mic = v; }),
    el('label', { class: 'row switch' }, el('span', {}, 'People close to me can say it',
      el('span', { class: 'hint' }, 'Listens to everyone you can hear. Only close voices count.')), crowd, el('span', { class: 'knob' })),
    h.others && numberRow(['Loudness', 'How loud others have to be.'], h.loud, 1, 100, (n, v) => { n.height.loud = v; }, '/ 100'),
    h.others && el('p', { class: 'hint foot-note' }, 'Higher: only people right next to you. Loud music counts too.'),
    liveRow('Status', 'live-height-voice'),
    liveRow('Last heard', 'live-height-last'),
    el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Not understood?'), el('button', { class: 'small', onclick: () => goTeach({ what: 'bigger', phrase: '' }) }, 'Teach it'))));
  return cards;
}

/** The switches of what counts when the wearer says that they finish. The same ones are on those pages. */
const CUM_USES = [
  ['SPS stats', 'Counts it as finishing once.', (i) => i.adult.sps, 'voice', (i) => i.adult.sps.enabled],
  ['Pregnancy', 'Counts it as a try with your partner.', (i) => i.adult.pregnancy, 'voice', (i) => i.adult.pregnancy.enabled],
  ['Cum effect', 'Starts it on your avatar.', (i) => i.adult.sps.effect, 'voice', (i) => i.adult.sps.enabled && i.adult.sps.effect.on],
];
const cumUsed = (i) => i.speech.cum.enabled && CUM_USES.some(([, , at, key, on]) => on(i) && at(i)[key]);
/** The wearer's own voice can count. */
const cumTalks = (i) => i.speech.enabled && i.speech.cum.enabled && i.speech.cum.mic && i.speech.cum.plug && i.speech.cum.counts;

/** On the page of one that uses it. */
function cumRow(i, name) {
  const [, hint, at, key] = CUM_USES.find(([n]) => n === name);
  return toggle('By voice', cumTalks(i) ? hint : 'Needs "My voice counts" in Speech recognition.', at(i)[key], (n, v) => { at(n)[key] = v; });
}

/** Phrases like "I'm cumming": what is listened to, what uses it, and what it heard. */
function cumCard(i, live) {
  const s = live.speech ?? {}, cfg = i.speech.cum, set = (f) => (n, v) => { n.speech.cum[f] = v; };
  const on = el('input', { type: 'checkbox', onchange: async (e) => {
    const yes = e.target.checked;
    if (yes && !await ask('Listens to everyone you can hear while someone is in you or you are in them, and just after. Never saved or sent. Let the people you\'re with know.',
      { title: 'Listen for phrases?', ok: 'Turn on' })) { e.target.checked = false; return; }
    saveInteg((n) => { n.speech.cum.enabled = yes; if (yes) n.speech.cum.plug = true; });
  } });
  on.checked = cfg.enabled;
  const phrases = (title, key, usual) => {
    const box = el('textarea', { rows: '3', spellcheck: 'false', maxlength: '2400', placeholder: (usual ?? []).join('\n'), 'aria-label': title,
      onchange: (e) => saveInteg((n) => { n.speech.cum[key] = e.target.value.split('\n').map((l) => l.trim().slice(0, 60)).filter(Boolean).slice(0, 40); }) });
    box.value = (cfg[key] ?? []).join('\n');
    return el('div', { class: 'row field' }, el('span', {}, title, el('span', { class: 'hint' }, 'One per line. Leave empty for the usual ones.')), box);
  };
  const head = el('label', { class: 'row switch' }, el('span', {}, 'Cumming (NSFW)', el('span', { class: 'hint' }, 'Listens for phrases like "I\'m cumming".')), on, el('span', { class: 'knob' }));
  if (!cfg.enabled) return card(head);
  return card(head,
    liveRow('Status', 'live-speech'),
    el('p', { class: 'hint foot-note', id: 'live-speech-why' }),
    ...CUM_USES.map(([name, hint, at, key, there]) => toggle(`For ${name}`, there(i) ? hint : `${name} is off now.`, at(i)[key], (n, v) => { at(n)[key] = v; })),
    !cumUsed(i) && el('p', { class: 'hint warn foot-note' }, 'Nothing uses it yet, so it doesn\'t listen.'),
    toggle('My microphone', 'As well as what you hear in VRChat.', cfg.mic, set('mic')),
    toggle('While inside someone', 'Listens to everyone you can hear while you are in someone, and 15 seconds after.', cfg.plug, set('plug')),
    cfg.plug && cfg.mic && toggle('My voice counts', 'Say you\'re cumming while in someone and it counts. Only your microphone.', cfg.counts, set('counts')),
    cfg.plug && cfg.mic && cfg.counts && !spsCock(i) && !i.adult.pregnancy.plan.sire && el('p', { class: 'hint warn foot-note' }, 'Nothing to count yet. Needs SPS stats and a cock on the Body page.'),
    phrases('These count', 'count', s.count),
    phrases('These mean they are close', 'close', s.close),
    s.unknown?.length > 0 && el('p', { class: 'hint warn foot-note' }, `This language pack doesn't know: ${s.unknown.join(', ')}`),
    el('div', { class: 'row head' }, 'Heard since Nyamote started'),
    ...(s.heard?.length ? s.heard.map((h) => el('div', { class: 'row' },
      el('span', { class: 'ellipsis' }, el('span', { class: 'dim mono' }, new Date(h.at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })), ` ${h.phrase}${h.mic ? ' (you)' : ''}`),
      el('span', { class: 'dim' }, h.kind === 'close' ? 'Close' : HEARD[h.outcome])))
      : [el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Nothing yet.'))]));
}

// ---- Teach it ----

const teach = (cmd) => invoke('teach', { cmd }).catch(showIntegError);
const TEACH_SAYS = { learned: 'Learned', known: 'Understood already', common: 'Too common to use', full: 'No room for more' };
/** The phrase in the list. */
let teachPick = '';

const teachName = (t) => ({ bigger: 'Bigger', smaller: 'Smaller' }[t.what] ?? `"${t.phrase}"`);

/** Every phrase that something listens for now. */
function teachList(i, live) {
  const s = live.speech ?? {}, own = (key) => (i.speech.cum[key]?.length ? i.speech.cum[key] : s[key] ?? []);
  const list = [];
  if (i.height.voice) list.push({ what: 'bigger', phrase: '' }, { what: 'smaller', phrase: '' });
  if (i.speech.cum.enabled) for (const what of ['count', 'close']) list.push(...own(what).map((phrase) => ({ what, phrase })));
  if (i.adult.kink?.enabled && i.adult.kink.words.on) list.push(...i.adult.kink.words.list.filter((w) => w.phrase.trim()).map((w) => ({ what: 'word', phrase: w.phrase })));
  return list;
}

/** From a trigger word or Height: that one is picked already. */
function goTeach(target) {
  teachPick = JSON.stringify(target);
  goTo('speech');
  $('teach-card')?.scrollIntoView({ block: 'center' });
}

function teachCard(i, live) {
  const t = live.teach ?? {}, list = teachList(i, live), ready = live.speech?.pack?.is === 'ready';
  if (!list.length && !t.learned?.length) return null;
  const pick = el('select', { 'aria-label': 'Phrase', onchange: () => { teachPick = pick.value; } }, ...list.map((x) => el('option', { value: JSON.stringify(x) }, teachName(x))));
  if (list.some((x) => JSON.stringify(x) === teachPick)) pick.value = teachPick;
  pick.disabled = !!t.on;
  const result = ([text, how]) => el('div', { class: 'row' }, el('span', { class: 'ellipsis' }, text ? `"${text}"` : 'Nothing clear'),
    el('span', { class: 'dim' }, how.is === 'taken' ? `Means "${how.of}" already` : TEACH_SAYS[how.is] ?? ''));
  const box = card(el('div', { class: 'row head' }, 'Teach it'),
    el('p', { class: 'hint foot-note' }, 'Not understood? Say a phrase three times and it learns how you say it.'),
    list.length > 0 && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Phrase'), pick),
    list.length > 0 && el('div', { class: 'row' }, el('span', { id: 'live-teach', class: 'dim' }, '-'),
      t.on ? el('button', { class: 'small', onclick: () => teach({ do: 'stop' }) }, 'Stop')
        : el('button', { class: 'small primary', ...(ready ? {} : { disabled: '' }), onclick: () => pick.value && teach({ do: 'start', target: JSON.parse(pick.value) }) }, 'Teach')),
    ...(t.heard ?? []).map(result),
    t.learned?.length > 0 && el('div', { class: 'row head' }, 'Learned',
      el('button', { class: 'small', onclick: async () => {
        if (await ask('It goes back to the usual way to understand you.', { title: 'Forget all it learned?', ok: 'Forget', danger: true })) teach({ do: 'forget_all' });
      } }, 'Forget all')),
    ...(t.learned ?? []).map((l) => el('div', { class: 'row' },
      el('span', { class: 'ellipsis' }, `"${l.said}"`, el('span', { class: 'hint' }, `Means ${teachName(l)}${l.lang === i.speech.lang ? '' : `, in ${SPEECH_LANGS.find(([id]) => id === l.lang)?.[1] ?? l.lang}`}`)),
      el('button', { class: 'small', 'aria-label': `Forget "${l.said}"`, onclick: () => teach({ do: 'forget', learned: l }) }, 'Forget'))),
    el('p', { class: 'hint foot-note' }, 'Only the words are kept, on this PC. Only your safeword still works while you teach.'));
  box.id = 'teach-card';
  return box;
}

function teachText(t, s) {
  if (s?.pack?.is !== 'ready') return 'Needs the language pack';
  if (t?.on) return t.state?.is === 'listening' ? `Say it now (${Math.min((t.heard?.length ?? 0) + 1, t.times)} of ${t.times})` : 'Starting';
  if (t?.state?.is === 'failed') return t.state.why;
  return t?.state?.is === 'unsupported' ? 'Not on this system' : t?.about ? 'Done, the microphone is closed' : 'Ready';
}

const MIC_USES = { height: 'Height', words: 'Trigger words', cum: 'Cumming', captions: 'Live captions', teach: 'Teach it' };
const micText = (list) => (list?.length ? `On: ${list.map((m) => MIC_USES[m] ?? m).join(', ')}` : 'Off');

function renderLive() {
  const live = status?.integrations;
  if (!live) return;
  const set = (id, text) => { const n = $(id); if (n) n.textContent = text; };
  set('live-track', live.track ? [live.track.title, live.track.artist].filter(Boolean).join(' - ') : 'Nothing');
  set('live-bpm', live.heart_rate ? `${live.heart_rate} bpm` : 'Not connected');
  set('live-asleep', !live.oyasumi ? 'OyasumiVR not running' : live.asleep ? 'Asleep' : 'Awake');
  set('live-leash', `${live.leashed ? 'Pulling' : 'Slack'}${live.apps?.oscleash ? ', the OSCLeash app walks you' : ''}`);
  set('live-shock-button', live.apps?.shock_button ? 'Running' : 'Not running');
  if (integ) set('live-vest', vestText(integ.vest, live));
  set('live-arousal', arousalText(live.arousal));
  sweatPage.draw(live);
  muskPage.draw(live);
  const e = live.estim;
  set('live-coyote', e ? `Connected, A ${e.strength[0] ?? 0} · B ${e.strength[1] ?? 0}${e.battery != null ? `, battery ${e.battery}%` : ''}` : 'Looking for the box (turn it on)');
  for (const c of live.counters ?? []) {
    set(`live-counter-${c.kind}`, c.source ? `${c.session} this session, from ${c.source}` : unworn('No sensor on this avatar'));
  }
  const carried = live.pregnancy ?? live.preg?.kept;
  set('live-pregnancy', carried ? pregText(carried) : unworn('Not on this avatar'));
  set('live-preg-by', pregBy(live));
  set('live-speech', speechText(live.speech));
  const why = $('live-speech-why'), idle = live.speech?.state?.is === 'waiting' && anyPack(live.speech);
  if (why) {
    why.hidden = !idle;
    why.textContent = idle ? QUIET[live.speech.quiet] ?? '' : '';
  }
  set('live-mics', micText(live.mics));
  set('live-teach', teachText(live.teach, live.speech));
  set('live-speech-pack', packText(live.speech?.pack));
  set('live-speech-pack2', packText(live.speech?.pack2));
  set('live-speech-better', packText(live.speech?.better));
  set('meet-panel', meetKind() === 'panel' ? 'Stop' : 'Share');
  set('meet-partner', meetKind() === 'partner' ? 'Stop' : 'Start');
  drawPanels(live.meet?.panels ?? []);
  drawPattern(live.patterns);
  const auto = $('auto-on'), has = live.meet?.auto;
  if (auto) {
    auto.checked = has === true;
    // The rest is about what this switch does.
    for (const x of $('auto-card').querySelectorAll('input, select')) x.disabled = has == null;
    $('auto-hint').textContent = lacks(has != null, live) ?? 'The same switch is in your avatar\'s menu.';
  }
  const link = live.together ?? {};
  set('linked-now', link.linked?.length ? link.linked.map(pregBook.who).join(', ') : 'Nobody');
  set('linked-hint', lacks(link.crystal, live) ?? 'You both get a crystal above your head.');
  const last = live.close?.last, lastRow = $('close-last');
  if (lastRow) {
    lastRow.hidden = !last || pregBook.streaming();
    lastRow.textContent = last?.[0] ?? '';
  }
  drawPats(live.close?.pats ?? []);
  kinkCards.draw(live);
  set('live-caption', captionText(live.caption, live.speech));
  set('live-caption-text', live.caption?.text || 'Nothing');
  const h = live.height ?? {};
  set('live-height', h.meters ? `${meters(h.meters)} m${h.goal ? `, going to ${meters(h.goal)} m` : ''}` : 'Not known yet');
  set('live-height-step', heightStep(h));
  set('live-height-voice', heightVoiceText(h, live.speech));
  set('live-height-last', heightLast(h));
  const sockets = live.preg?.sockets ?? 0;
  set('live-preg-sockets', sockets ? plural(sockets, 'socket', 'sockets') : unworn('None on this avatar'));
}

// --- bug reports ----------------------------------------------------------
// Fetched from the server only when the wearer opens the page or acts on it, and once at start
// for the unread count. Never on a timer.

const STATUS_TEXT = { open: 'Open', working: 'Being worked on', fixed: 'Fixed', closed: 'Closed' };
let openReport = null;

function when(t) {
  return new Date(t * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

function statusPill(s) {
  return el('span', { class: `status ${s}` }, STATUS_TEXT[s] || s);
}

function showError(id, err) {
  $(id).textContent = err ? String(err) : '';
  $(id).hidden = !err;
}

async function loadReports() {
  if (!paired) return;
  showError('reports-error', null);
  let list;
  try { list = await invoke('list_reports'); }
  catch (err) { showError('reports-error', err); return; }
  loadBlocked();
  const unread = list.filter((r) => r.unread).length;
  $('report-count').hidden = unread === 0;
  $('report-count').textContent = String(unread);
  $('reports-empty').hidden = list.length > 0;
  $('reports').replaceChildren(...list.map((r) => el('li', { onclick: () => viewReport(r.id), title: 'Open' },
    el('span', { class: 'grow' }, el('b', {}, r.title),
      el('span', { class: 'hint' }, `Updated ${when(r.updated_at)} · ${r.messages} ${r.messages === 1 ? 'reply' : 'replies'}`)),
    r.unread && el('span', { class: 'new' }, 'New'),
    statusPill(r.status))));
}

// --- blocked parameters ----------------------------------------------------
// The names come from the bridge (`status.blocked`: every parameter on the worn avatar that is
// not shared). The server's list of parameters it stopped for this account is fetched only when
// the Help page opens or Refresh is pressed; it adds whether a review was asked.

const BLOCKED_GROUPS = [
  ['server', 'Stopped by the server', 'Sent too often or filtered. A mistake? Ask for a review.'],
  ['yours', 'Your blocklist', 'You blocked these on the dashboard.'],
  ['system', 'Systems', 'Avatar systems, such as face tracking. Never shared.'],
  ['vrchat', 'VRChat', 'VRChat\'s own parameters. Only VRChat sets them.'],
];
let serverBlocked = new Map(); // name -> the server's entry
let blockedKey = '';

function renderBlocked(force = false) {
  const list = status?.blocked ?? [];
  const key = JSON.stringify([avId(), list, [...serverBlocked.values()]]);
  if (!force && key === blockedKey) return;
  blockedKey = key;
  $('blocked-n').textContent = avId() ? `· ${list.length}` : '';
  $('blocked-empty').hidden = list.length > 0;
  $('blocked-empty').textContent = avId() ? 'Nothing on this avatar is blocked.' : 'Put on an avatar to see what is blocked.';
  $('blocked').replaceChildren(...BLOCKED_GROUPS.map(([why, title, hint]) => {
    const names = list.filter((p) => p.why === why).map((p) => p.name);
    if (!names.length) return null;
    return el('div', { class: 'blk-group' },
      el('h3', {}, title, el('span', { class: 'dim' }, ` · ${names.length}`)),
      el('p', { class: 'hint why' }, hint),
      el('ul', { class: 'blk-grid' }, ...names.map((name) => {
        const p = serverBlocked.get(name);
        return el('li', {},
          el('span', { class: 'mono', title: name }, name),
          why !== 'server' ? null
            : !p ? el('span', { class: 'hint' }, 'This session')
            : p.reviewed_at ? el('span', { class: 'hint' }, 'Reviewed: stays blocked')
            : p.review_at ? el('span', { class: 'hint' }, 'Review asked')
            : el('button', { class: 'link', onclick: () => askReview(name) }, 'Ask for review'));
      })));
  }).filter(Boolean));
}

function setServerBlocked(list) {
  serverBlocked = new Map(list.map((p) => [p.name, p]));
  renderBlocked(true);
}

async function loadBlocked() {
  showError('blocked-error', null);
  try { setServerBlocked(await invoke('list_blocked')); }
  catch (err) { showError('blocked-error', err); }
}

async function askReview(name) {
  showError('blocked-error', null);
  try { setServerBlocked(await invoke('ask_param_review', { name })); }
  catch (err) { showError('blocked-error', err); }
}

$('blocked-reload').addEventListener('click', loadBlocked);

function showReport(r) {
  openReport = r;
  $('report-list-view').hidden = true;
  $('report-view').hidden = false;
  $('rv-title').textContent = r.title;
  $('rv-status').replaceWith(Object.assign(statusPill(r.status), { id: 'rv-status' }));
  $('rv-meta').textContent = `Filed ${when(r.created_at)} from ${r.device_name || 'this PC'}${r.app_version ? ` · bridge ${r.app_version}` : ''}`;
  $('rv-body').textContent = r.body;
  $('rv-messages').replaceChildren(...r.messages.map((m) => el('li', { class: m.staff ? 'team' : '' },
    el('span', { class: 'by' }, el('b', {}, m.staff ? 'Nyamote team' : 'You'), ` · ${when(m.created_at)}`),
    el('p', { class: 'msg-body' }, m.body))));
  const closed = r.status === 'closed';
  $('reply-form').hidden = closed;
  $('rv-closed').hidden = !closed;
}

async function viewReport(id) {
  showError('reports-error', null);
  try { showReport(await invoke('get_report', { id })); $('report-view').scrollIntoView({ block: 'start' }); }
  catch (err) { showError('reports-error', err); return; }
  loadReports();
}

$('report-back').addEventListener('click', () => {
  openReport = null;
  $('report-view').hidden = true;
  $('report-list-view').hidden = false;
  loadReports();
});
$('reports-reload').addEventListener('click', loadReports);

$('report-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const button = $('report-send');
  showError('report-error', null);
  button.disabled = true;
  try {
    const r = await invoke('file_report', { title: $('report-title').value, body: $('report-body').value });
    $('report-title').value = '';
    $('report-body').value = '';
    await viewReport(r.id);
  } catch (err) {
    showError('report-error', err);
  } finally {
    button.disabled = false;
  }
});

$('reply-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  if (!openReport) return;
  const button = $('reply-send');
  showError('reply-error', null);
  button.disabled = true;
  try {
    showReport(await invoke('reply_report', { id: openReport.id, body: $('reply-body').value }));
    $('reply-body').value = '';
  } catch (err) {
    showError('reply-error', err);
  } finally {
    button.disabled = false;
  }
});

// --- console --------------------------------------------------------------
// Asked from the bridge only while the page is open. Nothing here talks to the server.

const CONSOLE_KEEP = 500;
let consoleSince = 0;
let consoleTimer = null;
let consoleHid = false;

function stamp(ms) {
  const d = new Date(ms);
  const p = (n, w = 2) => String(n).padStart(w, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

const ARROW = { out: '↑', in: '↓', note: '•' };

function consoleLine(l) {
  const head = [el('span', { class: 'dim' }, stamp(l.at)), el('span', { class: 'dir' }, ARROW[l.dir]),
    el('span', { class: 'grow what' }, l.text, l.detail && el('span', { class: 'dim' }, `  ${l.detail}`))];
  const li = el('li', { class: `${l.dir}${l.private ? ' private' : ''}` }, l.raw ? el('details', {}, el('summary', {}, ...head), el('pre', {}, l.raw)) : el('div', { class: 'line' }, ...head));
  li.line = l;
  return li;
}

/** Hide what the search and the filter leave out. */
function filterConsole(items = $('console').children) {
  const find = $('console-search').value.trim().toLowerCase(), kind = $('console-kind').value, hide = pregBook.streaming();
  for (const li of items) {
    const l = li.line, text = hide && l.private ? '' : `${l.text} ${l.detail ?? ''} ${l.raw ?? ''}`.toLowerCase();
    li.hidden = !!(kind && l.kind !== kind) || !text.includes(find);
  }
  $('console-empty').textContent = $('console').childElementCount ? 'Nothing matches.' : 'Nothing yet.';
  $('console-empty').hidden = [...$('console').children].some((li) => !li.hidden);
}

async function pollConsole() {
  // Names stay hidden while the wearer streams.
  if ($('console').classList.toggle('hide-names', pregBook.streaming()) !== consoleHid) {
    consoleHid = !consoleHid;
    filterConsole();
  }
  let lines;
  try { lines = await invoke('console', { since: consoleSince }); } catch { return; }
  if (lines.length === 0) return;
  const list = $('console');
  const follow = $('console-follow').checked;
  const items = lines.map(consoleLine);
  list.append(...items);
  while (list.childElementCount > CONSOLE_KEEP) list.firstElementChild.remove();
  consoleSince = lines[lines.length - 1].n;
  filterConsole(items);
  // Stay put while a message is open to read.
  if (follow && !list.querySelector('details[open]')) list.scrollTop = list.scrollHeight;
}

function consoleTab(open) {
  if (open && !consoleTimer) {
    pollConsole();
    consoleTimer = setInterval(pollConsole, 700);
  } else if (!open && consoleTimer) {
    clearInterval(consoleTimer);
    consoleTimer = null;
  }
}

$('console-clear').addEventListener('click', async () => {
  await invoke('clear_console');
  $('console').replaceChildren();
  filterConsole();
});
$('console-search').addEventListener('input', () => filterConsole());
$('console-kind').addEventListener('change', () => filterConsole());
$('console-copy').addEventListener('click', async (e) => {
  const hide = pregBook.streaming(), b = e.currentTarget;
  const text = [...$('console').children].filter((li) => !li.hidden).map(({ line: l }) => `${stamp(l.at)} ${ARROW[l.dir]} ${hide && l.private ? '(hidden)' : [l.text, l.detail].filter(Boolean).join('  ')}`).join('\n');
  try { await navigator.clipboard.writeText(text); b.textContent = 'Copied'; } catch { b.textContent = 'Could not copy'; }
  setTimeout(() => { b.textContent = 'Copy'; }, 1500);
});

// --- record ---------------------------------------------------------------
// While recording, the bridge collects what the wearer changes from the Expression Menu (see
// engine/record.rs). This page names them and adds them to a panel through the server.

const KIND_NAMES = { toggle: 'Toggle', button: 'Button', radial: 'Radial', two_axis: 'Two-axis pad', radials: 'Two radials' };
let recTargets = null; // { avatar, panels: [{ id, name, groups, used }], can_create } for recTargetsFor
let recTargetsFor = null;
let recEdits = {}; // per row key: { include, label, kind }
let recAdded = null; // the server's answer after adding, until "Record again"
let recSig = '';

const recRowKey = (r) => r.params.join('+');
const recAvatar = () => status?.record?.avatar_id || status?.avatar_id || null;

function recState(r) {
  const e = recEdits[recRowKey(r)] ||= { include: r.include, label: r.label, kind: r.kind };
  return e;
}

// The keys the server uses to spot a control that is already on a panel (record_key in editor.rs).
function recKeys(r, kind, values) {
  if (kind === 'two_axis') return [r.params.join('+')];
  if (kind === 'radials') return [...r.params];
  if (r.data_type === 'int') return values.map((v) => `${r.params[0]}=${v}`);
  return [r.params[0]];
}

function recPanel() {
  const v = $('rec-panel').value;
  return recTargets?.panels.find((p) => String(p.id) === v) || null;
}

// The row as it would be added: values not on the panel yet, or null when all of it already is.
function recPlan(r) {
  const e = recState(r);
  const used = new Set(recPanel()?.used ?? []);
  const values = r.data_type === 'int' ? r.values.filter((v) => !used.has(`${r.params[0]}=${v}`)) : [];
  const keys = recKeys(r, e.kind, r.data_type === 'int' ? r.values : []);
  const already = keys.length > 0 && keys.every((k) => used.has(k));
  return { e, values, already };
}

function recNote(r, kind, values, label) {
  if (kind === 'radial') return 'Range 0–100 %';
  if (kind === 'two_axis') return 'Puppet menu, spring back on';
  if (kind === 'radials') return 'Two radials, one per axis';
  if (r.data_type === 'int') {
    if (!values.length) return 'Only 0 was seen';
    const what = kind === 'button' ? 'buttons' : 'toggles';
    if (values.length === 1) return `Sets ${values[0]}, off = 0`;
    const run = values.every((v, i) => i === 0 || v === values[i - 1] + 1);
    const list = run ? `${values[0]}–${values[values.length - 1]}` : values.join(', ');
    return `${values.length} ${what}, one per value: ${label} ${list}`;
  }
  if (kind === 'button') return 'On while held';
  return r.data_type === 'float' ? 'On = 1.0' : 'On = true';
}

function recControls(r) {
  const { e, values } = recPlan(r);
  const label = e.label.trim() || r.label;
  const p = r.params;
  if (e.kind === 'two_axis') return [{ label, kind: 'two_axis', axes: p, spring: true }];
  if (e.kind === 'radials') return p.map((x, i) => ({ label: `${label} ${i ? 'Y' : 'X'}`, kind: 'radial', param: x }));
  if (r.data_type === 'int') {
    return values.map((v) => ({
      label: values.length === 1 && r.values.length === 1 ? label : `${label} ${v}`,
      kind: e.kind,
      param: p[0],
      default_value: { type: 'int', value: 0 },
      set_value: { type: 'int', value: v },
    }));
  }
  return [{ label, kind: e.kind, param: p[0] }];
}

async function loadRecTargets(force = false) {
  const avatar = recAvatar();
  if (!paired || !avatar) {
    recTargets = null;
    recTargetsFor = null;
    renderRecord();
    return;
  }
  if (!force && recTargetsFor === avatar && recTargets) return;
  $('rec-target-error').hidden = true;
  try {
    recTargets = await invoke('record_targets', { avatar });
    recTargetsFor = avatar;
  } catch (err) {
    recTargets = null;
    recTargetsFor = null;
    showError('rec-target-error', err);
  }
  fillRecTargets();
  renderRecord(true);
}

function fillRecTargets() {
  const ps = $('rec-panel');
  const keep = ps.value;
  const panels = recTargets?.panels ?? [];
  ps.replaceChildren(...panels.map((p) => el('option', { value: String(p.id) }, p.name)));
  if (!recTargets || recTargets.can_create) ps.append(el('option', { value: 'new' }, 'New panel…'));
  if ([...ps.options].some((o) => o.value === keep)) ps.value = keep;
  fillRecGroups();
}

function fillRecGroups() {
  const gs = $('rec-group');
  const keep = gs.value;
  const groups = recPanel()?.groups ?? [];
  gs.replaceChildren(el('option', { value: '' }, 'Default Group'),
    ...groups.map((g) => el('option', { value: String(g.id) }, g.name)),
    el('option', { value: 'new' }, 'New group…'));
  if ([...gs.options].some((o) => o.value === keep)) gs.value = keep;
  $('rec-new-panel').hidden = $('rec-panel').value !== 'new';
  $('rec-new-group').hidden = gs.value !== 'new';
}

$('rec-panel').addEventListener('change', () => {
  fillRecGroups();
  renderRecord(true);
});
$('rec-group').addEventListener('change', fillRecGroups);
$('rec-new-panel').addEventListener('input', () => renderRecord());

function recPanelName() {
  if ($('rec-panel').value === 'new') return $('rec-new-panel').value.trim() || 'new panel';
  return recPanel()?.name || 'panel';
}

function recRow(r) {
  const key = recRowKey(r);
  const { e, values } = recPlan(r);
  const name = r.params.join(', ');
  const kinds = r.kinds.includes(e.kind) ? r.kinds : [e.kind, ...r.kinds];
  const note = el('div', { class: 'hint' }, recNote(r, e.kind, r.data_type === 'int' ? values : [], e.label.trim() || r.label));
  const row = el('div', { class: `rec-grid rec-row${e.include ? '' : ' off'}`, 'data-key': key });
  const box = el('input', { type: 'checkbox', 'aria-label': `Add ${name}` });
  box.checked = e.include;
  box.addEventListener('change', () => {
    e.include = box.checked;
    row.classList.toggle('off', !e.include);
    renderRecFoot();
  });
  const label = el('input', { type: 'text', maxlength: '64', 'aria-label': `Label for ${name}`, 'data-field': 'label' });
  label.value = e.label;
  label.addEventListener('input', () => {
    e.label = label.value;
    note.textContent = recNote(r, e.kind, r.data_type === 'int' ? values : [], e.label.trim() || r.label);
  });
  const kind = el('select', { 'aria-label': `Control type for ${name}` },
    ...kinds.map((k) => el('option', { value: k }, KIND_NAMES[k] || k)));
  kind.value = e.kind;
  kind.addEventListener('change', () => {
    e.kind = kind.value;
    renderRecord(true);
  });
  row.append(
    el('label', { class: 'rec-box' }, box),
    el('div', { class: 'rec-param' }, el('div', { class: 'mono', title: name }, name),
      el('div', { class: 'hint' }, r.seen,
        r.system && el('span', { class: 'badge' }, r.system),
        r.adult && el('span', { class: 'badge adult', title: 'Looks NSFW: share it only on panels meant for NSFW' }, 'NSFW'))),
    label, kind, note);
  return row;
}

function renderRecFoot() {
  const rows = (status?.record?.rows ?? []).filter((r) => !recPlan(r).already);
  const chosen = rows.filter((r) => recState(r).include);
  const n = chosen.reduce((sum, r) => sum + recControls(r).length, 0);
  $('rec-selected').textContent = `${chosen.length} of ${rows.length} selected`;
  $('rec-add').textContent = `Add ${plural(n, 'control', 'controls')} to ${recPanelName()}`;
  $('rec-add').disabled = n === 0 || !recTargets;
}

function renderRecord(force = false) {
  if (!status) return;
  const rec = status.record ?? { phase: 'idle', rows: [], left_out: [] };
  const phase = recAdded && rec.phase === 'idle' ? 'added' : rec.phase;
  $('rec-dot').hidden = rec.phase !== 'recording';
  menuIcons.recording(rec.phase === 'recording');

  const av = status.avatar_name || (status.avatar_id ? 'Unnamed avatar' : null);
  const recAv = recTargets?.avatar;
  $('rec-avatar').value = recAv || av ? `${recAv || av}${rec.avatar_id && rec.avatar_id !== status.avatar_id ? '' : ' (wearing now)'}` : 'No avatar';

  $('rec-idle').hidden = phase !== 'idle';
  $('rec-start').disabled = !status.avatar_id;
  $('rec-need-avatar').hidden = !!status.avatar_id;
  $('rec-status').hidden = phase === 'idle';
  $('rec-status').classList.toggle('live', phase === 'recording');
  $('rec-st-recording').hidden = phase !== 'recording';
  $('rec-st-stopped').hidden = phase !== 'stopped';
  $('rec-st-added').hidden = phase !== 'added';
  if (phase === 'stopped') $('rec-took').textContent = `Recorded ${plural(rec.seconds, 'second', 'seconds')}`;
  if (phase === 'added') {
    const n = recAdded.added ?? 0;
    $('rec-added-t').textContent = `${plural(n, 'control', 'controls')} added to ${recAdded.panel}`;
    const skipped = recAdded.skipped ?? [];
    $('rec-skipped').hidden = !skipped.length;
    $('rec-skipped').replaceChildren(...skipped.map((s) => el('li', {}, `${s.label}: ${s.why}`)));
  }
  tickRecord();

  const listed = phase === 'recording' || phase === 'stopped';
  $('rec-list').hidden = !listed;
  $('rec-foot').hidden = phase !== 'stopped';
  const rows = listed ? rec.rows : [];
  const shown = rows.filter((r) => !recPlan(r).already);
  const already = rows.filter((r) => recPlan(r).already);
  $('rec-caught-n').textContent = phase === 'recording' ? `${shown.length} so far` : plural(shown.length, 'parameter you changed', 'parameters you changed');
  $('rec-none').hidden = shown.length > 0;
  $('rec-listening').hidden = phase !== 'recording';

  // Rebuild the table only when what was caught changes, so typing in a label isn't interrupted.
  const sig = JSON.stringify([phase, $('rec-panel').value, shown.map((r) => [r.params, r.seen, r.values])]);
  if (force || sig !== recSig) {
    recSig = sig;
    const focus = document.activeElement?.closest?.('.rec-row')?.dataset.key;
    const field = document.activeElement?.dataset?.field;
    $('rec-rows').replaceChildren(...shown.map(recRow));
    if (focus && field) $('rec-rows').querySelector(`.rec-row[data-key="${CSS.escape(focus)}"] [data-field="${field}"]`)?.focus();
  }

  const left = listed ? [...rec.left_out.map((l) => [l.names, l.reason])] : [];
  if (already.length) left.push([already.map((r) => r.params.join('+')), `Already on ${recPanelName()}`]);
  const count = left.reduce((n, [names]) => n + names.length, 0);
  $('rec-left').hidden = count === 0;
  $('rec-left-n').textContent = `· ${count}`;
  $('rec-left-list').replaceChildren(...left.map(([names, reason]) => el('li', {},
    el('span', { class: 'mono' }, names.join(', ')), `, ${reason.charAt(0).toLowerCase()}${reason.slice(1)}`)));
  renderRecFoot();
}

function tickRecord() {
  const rec = status?.record;
  if (rec?.phase !== 'recording') return;
  const t = Math.max(0, Math.floor((Date.now() - rec.started_ms) / 1000));
  $('rec-time').textContent = `${String(Math.floor(t / 60)).padStart(2, '0')}:${String(t % 60).padStart(2, '0')}`;
}
setInterval(tickRecord, 1000);

$('rec-start').addEventListener('click', () => {
  $('rec-error').hidden = true;
  recEdits = {};
  recAdded = null;
  invoke('record_start');
  loadRecTargets();
});
$('rec-more').addEventListener('click', () => {
  recAdded = null;
  invoke('record_start');
});
$('rec-stop').addEventListener('click', () => {
  invoke('record_stop');
  loadRecTargets(true);
});
$('rec-discard').addEventListener('click', async () => {
  if (!(await ask('Throw away what was recorded?', { title: 'Discard recording', ok: 'Discard', danger: true }))) return;
  recEdits = {};
  invoke('record_discard');
});
$('rec-again').addEventListener('click', () => {
  recAdded = null;
  recEdits = {};
  renderRecord(true);
});
$('rec-open').addEventListener('click', () => {
  if (recAdded?.panel_id) invoke('open_panel', { id: recAdded.panel_id }).catch((err) => showError('rec-error', err));
});

$('rec-add').addEventListener('click', async () => {
  const rec = status?.record;
  if (!rec || rec.phase !== 'stopped') return;
  $('rec-error').hidden = true;
  const controls = rec.rows.filter((r) => !recPlan(r).already && recState(r).include).flatMap(recControls);
  const body = { avatar: rec.avatar_id || recAvatar(), controls };
  const pv = $('rec-panel').value;
  if (pv === 'new') {
    const name = $('rec-new-panel').value.trim();
    if (!name) return showError('rec-error', 'Name the new panel.');
    body.new_panel = name;
  } else body.panel_id = Number(pv);
  const gv = $('rec-group').value;
  if (gv === 'new') {
    const name = $('rec-new-group').value.trim();
    if (!name) return showError('rec-error', 'Name the new group.');
    body.new_group = name;
  } else if (gv) body.group_id = Number(gv);
  $('rec-add').disabled = true;
  try {
    recAdded = await invoke('record_add', { body });
    recEdits = {};
    $('rec-new-panel').value = '';
    $('rec-new-group').value = '';
    await invoke('record_discard');
    await loadRecTargets(true);
    if (recAdded.panel_id) $('rec-panel').value = String(recAdded.panel_id);
    fillRecGroups();
  } catch (err) {
    showError('rec-error', err);
  } finally {
    renderRecord(true);
  }
});

// --- live updates ---------------------------------------------------------

tauri.event.listen('status', (e) => {
  status = e.payload;
  // A refused token means the device is gone; keep showing the main view with the banner.
  if (!later(render)) render();
});
tauri.event.listen('update-progress', (e) => { if ($('update-now').disabled) $('update-now').textContent = `Downloading ${e.payload}%`; });
tauri.event.listen('bridge-event', (e) => {
  // The question is on Home. An avatar close by has no name: that one doesn't bring the window up.
  if (['ask', 'came', 'vore_ask'].includes(e.payload.kind) || (e.payload.kind === 'meet' && e.payload.name)) showTab('home');
});
$('pair-again').addEventListener('click', () => {
  paired = false;
  render();
});

vorePage.wire();
streamPage.wire();
bodyPage.wire();
refresh().then(loadReports);

// The server is under maintenance: why, the admin's words, and when it should be back.
const MAINT_TITLES = { migration: 'The server is moving its data', restore: 'The server is restoring a backup' };
function renderMaintenance(s) {
  const n = s.link === 'maintenance' ? s.maintenance || {} : null;
  $('maint').hidden = !n;
  if (!n) return;
  $('maint-title').textContent = MAINT_TITLES[n.reason] || 'The server is under maintenance';
  $('maint-msg').textContent = n.message || '';
  $('maint-msg').hidden = !n.message;
  const bits = [];
  if (n.since) bits.push(`Started ${clock(n.since)}`);
  if (n.until) bits.push(n.until * 1000 > Date.now() ? `back around ${clock(n.until)}` : 'should be back any moment');
  bits.push('Nyamote reconnects by itself.');
  $('maint-when').textContent = bits.join(' · ');
}
function clock(unix) {
  return new Date(unix * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}
