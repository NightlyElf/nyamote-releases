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
    else node.setAttribute(k, v);
  }
  for (const c of children) if (c != null && c !== false) node.append(c);
  return node;
}

function host(url) {
  try { return new URL(url).host; } catch { return url || '-'; }
}

// --- tabs -----------------------------------------------------------------

function showTab(name) {
  for (const b of document.querySelectorAll('#tabs button')) b.classList.toggle('on', b.dataset.tab === name);
  for (const s of document.querySelectorAll('main > .view')) s.hidden = s.id !== `tab-${name}`;
  if (name === 'reports') loadReports();
  if (name === 'record') loadRecTargets();
  consoleTab(name === 'console');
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
function setPill(kind, text) {
  $('pill').className = `stat ${kind}`;
  $('pill-text').textContent = `Server: ${text}`;
}

// Time since this window started, shown in the sidebar.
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

function render() {
  if (!status) return;
  const s = status;
  $('pair-view').hidden = paired;
  $('main-view').hidden = !paired;
  $('tabs').hidden = !paired;
  $('share').hidden = !paired;
  $('side-user').hidden = !paired || !s.user;
  $('side-user-name').textContent = s.user || '-';

  if (s.link === 'connected') setPill('ok', 'Online');
  else if (s.link === 'connecting') setPill('warn', 'Connecting');
  else if (s.link === 'rejected') setPill('bad', 'Pair again');
  else if (s.link === 'maintenance') setPill('warn', 'Maintenance');
  else setPill('bad', 'Not paired');
  const vrcFound = s.vrchat && s.vrchat.via !== 'not_found';
  setStat('st-vrchat', vrcFound ? 'ok' : 'bad', `VRChat: ${vrchatText(s.vrchat)}`);
  const recording = s.record?.phase === 'recording';
  setStat('st-share', !paired ? '' : s.sharing ? 'ok' : 'warn', `Sharing: ${!paired ? '-' : recording ? 'Paused while recording' : s.sharing ? 'On' : 'Off'}`);
  $('rejected').hidden = s.link !== 'rejected';
  renderMaintenance(s);
  $('update').hidden = !s.update;
  $('update-dot').hidden = !s.update;
  $('version-update').hidden = !s.update;
  if (s.update) {
    $('update-version').textContent = s.update.version;
    $('update-current').textContent = $('version').textContent;
  }

  const share = $('share');
  share.className = `share ${s.sharing ? 'sharing' : 'stopped'}`;
  $('share-title').textContent = s.sharing ? 'Stop sharing' : 'Start sharing';
  $('share-sub').textContent = s.sharing ? 'Viewers can change your avatar' : 'Nobody can change your avatar';

  $('s-server').textContent = s.link === 'connected' ? 'Online' : s.link === 'connecting' ? 'Connecting' : s.link === 'rejected' ? 'Refused' : s.link === 'maintenance' ? 'Under maintenance' : '-';
  $('s-vrchat').textContent = vrchatText(s.vrchat);
  $('s-avatar').textContent = s.avatar_name || (s.avatar_id ? 'Unnamed avatar' : '-');
  $('s-avatar').title = s.avatar_id ? `${s.param_count} parameters` : '';
  $('s-avatar-id').textContent = s.avatar_id || '-';
  $('s-avatar-id').title = s.avatar_id || '';
  const systems = (s.systems ?? []).join(', ');
  $('systems-row').hidden = !systems;
  $('s-systems').textContent = systems;
  $('s-systems').title = systems;
  const sleepOn = !!integ?.sleep?.enabled;
  $('sleep-row').hidden = !sleepOn;
  $('s-sleep').textContent = !s.integrations?.oyasumi ? 'OyasumiVR not running' : s.integrations.asleep ? 'Asleep' : 'Awake';
  $('s-sleep').className = s.integrations?.asleep ? 'warn' : '';
  renderSafety(s.safety ?? []);
  $('s-viewers').textContent = String(s.viewers.length);
  $('lock-row').hidden = !s.panel_lock;
  $('safe').checked = s.safe_mode;

  // asks
  const asks = $('asks');
  asks.replaceChildren(...s.asks.map((a) => el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, a.name), ` wants to join ${a.panel}`),
    el('button', { class: 'small primary', onclick: () => invoke('answer_ask', { viewer: a.viewer, admit: true }) }, 'Let in'),
    el('button', { class: 'small', onclick: () => invoke('answer_ask', { viewer: a.viewer, admit: false }) }, 'No'))));

  // notices
  $('notices-card').hidden = s.notices.length === 0;
  $('notices').replaceChildren(...s.notices.map((n) => el('li', { class: `notice-${n.level}` },
    el('span', { class: 'grow' }, el('b', {}, n.title), n.body ? ` ${n.body}` : ''))));

  // looks
  $('looks-card').hidden = s.looks.length === 0 || s.link !== 'connected';
  $('looks').replaceChildren(...s.looks.map((l) => el('li', {},
    el('span', { class: 'grow' }, el('b', {}, l.name), el('span', { class: 'hint' }, l.panel)),
    el('button', { class: 'small', onclick: () => invoke('use_look', { look: l.id }) }, 'Use'))));

  // viewers
  $('viewers-empty').hidden = s.viewers.length > 0;
  $('viewers').hidden = s.viewers.length === 0;
  $('viewers').replaceChildren(...s.viewers.map((v) => el('li', {},
    el('span', { class: 'grow' }, el('b', {}, v.name), el('span', { class: 'hint' }, v.panel)),
    el('button', { class: 'small', onclick: () => invoke('kick', { viewer: v.id, block: false }) }, 'Kick'),
    el('button', { class: 'small danger', onclick: () => invoke('kick', { viewer: v.id, block: true }) }, 'Block'))));
  const count = $('viewer-count');
  count.hidden = s.viewers.length === 0;
  count.textContent = String(s.viewers.length);

  // settings
  $('set-user').textContent = s.user || '-';
  $('set-device').textContent = s.device || '-';
  $('set-server').textContent = host(s.server_url);

  renderRecord();
  onStatusInteg();
}

async function refresh() {
  const snap = await invoke('snapshot');
  paired = snap.paired;
  status = snap.status;
  integ = snap.integrations;
  integKey = '';
  $('version').textContent = snap.version;
  $('autostart').checked = snap.autostart;
  $('start-in-tray').checked = snap.start_in_tray;
  $('quit-on-close').checked = !snap.quit_on_close;
  $('set-osc').textContent = String(snap.ports.osc_in);
  $('set-query').textContent = String(snap.ports.oscquery);
  $('set-service').textContent = snap.ports.service;
  if (!$('pair-server').value && snap.status.server_url) $('pair-server').value = host(snap.status.server_url);
  render();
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
 *  `cancel: false` it is a notice with one button, in place of alert(). */
function ask(text, { title = 'Are you sure?', ok = 'OK', danger = false, cancel = true } = {}) {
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
    const okBtn = el('button', { class: danger ? 'danger solid' : 'primary', onclick: () => done(true) }, ok);
    scrim = el('div', { class: 'ask-scrim', onclick: (e) => { if (e.target === scrim) done(false); } },
      el('div', { class: 'card ask', role: 'dialog', 'aria-modal': 'true', 'aria-label': title },
        el('h2', {}, title),
        text && el('p', {}, text),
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

$('share').addEventListener('click', () => invoke('set_sharing', { on: !status.sharing }));
$('safe').addEventListener('change', (e) => invoke('set_safe_mode', { on: e.target.checked }));
$('update-open').addEventListener('click', () => invoke('open_update').catch((err) => ask(String(err), { title: 'Could not open the download', cancel: false })));
$('dismiss').addEventListener('click', () => invoke('dismiss_notices'));
$('refetch').addEventListener('click', () => invoke('refetch'));
$('quit').addEventListener('click', () => invoke('quit'));
if (LINUX) $('autostart-label').textContent = 'Start on sign-in';
$('autostart').addEventListener('change', async (e) => {
  try { e.target.checked = await invoke('set_autostart', { on: e.target.checked }); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: LINUX ? 'Could not change start on sign-in' : 'Could not change start with Windows', cancel: false }); }
});
$('start-in-tray').addEventListener('change', async (e) => {
  try { e.target.checked = await invoke('set_start_in_tray', { on: e.target.checked }); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: 'Could not change start in tray', cancel: false }); }
});
$('quit-on-close').addEventListener('change', async (e) => {
  try { e.target.checked = !(await invoke('set_quit_on_close', { on: !e.target.checked })); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: 'Could not change what closing does', cancel: false }); }
});
$('unpair').addEventListener('click', async () => {
  if (!(await ask('Your panels stay, but viewers cannot reach this PC until you pair again.', { title: 'Unpair this PC?', ok: 'Unpair', danger: true }))) return;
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

async function saveInteg(change) {
  const next = structuredClone(integ);
  change(next);
  try {
    integ = await invoke('set_integrations', { integrations: next });
    showIntegError(null);
  } catch (err) { showIntegError(err); }
  renderInteg();
}

async function integCall(cmd, args) {
  try {
    integ = await invoke(cmd, args);
    showIntegError(null);
  } catch (err) { showIntegError(err); }
  renderInteg();
}

function toggle(title, hint, on, set) {
  const input = el('input', { type: 'checkbox', onchange: (e) => saveInteg((i) => set(i, e.target.checked)) });
  input.checked = on;
  return el('label', { class: 'row switch' },
    el('span', {}, title, hint ? el('span', { class: 'hint' }, hint) : ''), input, el('span', { class: 'knob' }));
}

function textRow(title, value, set, attrs = {}) {
  const input = el('input', { type: 'text', spellcheck: 'false', ...attrs,
    onchange: (e) => saveInteg((i) => set(i, e.target.value.trim())) });
  input.value = value ?? '';
  return el('div', { class: 'row' }, el('span', { class: 'dim' }, title), input);
}

function numberRow(title, value, min, max, set, unit = '') {
  const input = el('input', { type: 'number', min: String(min), max: String(max),
    onchange: (e) => {
      const n = Math.round(Number(e.target.value));
      if (!Number.isFinite(n)) return renderInteg();
      saveInteg((i) => set(i, Math.min(max, Math.max(min, n))));
    } });
  input.value = String(value);
  return el('div', { class: 'row' }, el('span', { class: 'dim' }, title),
    el('span', { class: 'num' }, input, unit ? el('span', { class: 'dim' }, unit) : ''));
}

function selectRow(title, value, options, set) {
  const select = el('select', { onchange: (e) => saveInteg((i) => set(i, e.target.value)) },
    ...options.map(([v, label]) => el('option', { value: v }, label)));
  select.value = value;
  return el('div', { class: 'row' }, el('span', { class: 'dim' }, title), select);
}

function liveRow(title, id) {
  return el('div', { class: 'row' }, el('span', { class: 'dim' }, title), el('span', { id, class: 'ellipsis' }, '-'));
}

function card(...rows) {
  return el('div', { class: 'card rows' }, ...rows.filter(Boolean));
}

function renderInteg() {
  if (!integ) return;
  const i = integ;
  const live = status?.integrations ?? {};
  integKey = JSON.stringify([live.shockers_found ?? [], (live.toys ?? []).map((t) => t.id)]);

  $('integ').replaceChildren(
    card(
      toggle('Media Detection', LINUX ? 'Shows the song from your media players (MPRIS) on your panels.' : 'Shows the song from Windows media controls on your panels', i.music.enabled, (n, v) => { n.music.enabled = v; }),
      i.music.enabled && toggle('Include Spotify', '',
        i.music.allow_spotify ?? true, (n, v) => { n.music.allow_spotify = v; }),
      i.music.enabled && toggle('Include Browsers', '',
        i.music.allow_browsers, (n, v) => { n.music.allow_browsers = v; }),
      i.music.enabled && liveRow('Playing', 'live-track')),
    card(
      toggle('Heart Rate', 'Reads a Bluetooth heart rate strap or watch, or your Pulsoid account', i.heart_rate.enabled, (n, v) => { n.heart_rate.enabled = v; }),
      i.heart_rate.enabled && selectRow('Source', i.heart_rate.source ?? 'bluetooth',
        [['bluetooth', 'Bluetooth'], ['pulsoid', 'Pulsoid']], (n, v) => { n.heart_rate.source = v; }),
      ...(i.heart_rate.enabled && i.heart_rate.source === 'pulsoid' ? pulsoidRows(i.heart_rate) : []),
      i.heart_rate.enabled && i.heart_rate.source !== 'pulsoid' && textRow('Device name', i.heart_rate.device, (n, v) => { n.heart_rate.device = v; }, { placeholder: 'First one found' }),
      i.heart_rate.enabled && toggle('Send to avatar', 'Writes the common heart rate parameters',
        i.heart_rate.avatar_params, (n, v) => { n.heart_rate.avatar_params = v; }),
      ...(i.heart_rate.enabled ? hrParamRows(i.heart_rate.custom ?? []) : []),
      i.heart_rate.enabled && liveRow('Heart rate', 'live-bpm')),
    card(
      toggle('Start with SteamVR', '', i.steamvr.enabled, (n, v) => { n.steamvr.enabled = v; }),
      !LINUX && toggle('XSOverlay', 'Shows join requests and warnings in XSOverlay.', i.xsoverlay.enabled, (n, v) => { n.xsoverlay.enabled = v; })),
    ...(LINUX ? [] : [card(
      toggle('Oyasumi Sleep', 'Follows OyasumiVR\'s sleep mode on its own', i.sleep.enabled, (n, v) => { n.sleep.enabled = v; }),
      i.sleep.enabled && toggle('Show on my panel', 'Viewers see your Awake or Asleep status', i.sleep.show_on_panel, (n, v) => { n.sleep.show_on_panel = v; }),
      i.sleep.enabled && selectRow('When asleep', i.sleep.on_sleep,
        [['stop', 'Stop sharing'], ['look', 'Use a preset'], ['nothing', 'Do nothing']], (n, v) => { n.sleep.on_sleep = v; }),
      i.sleep.enabled && i.sleep.on_sleep === 'look' && selectRow('Preset', String(i.sleep.look ?? ''),
        [['', 'Pick a preset'], ...(status?.looks ?? []).map((l) => [String(l.id), `${l.name} (${l.panel})`])],
        (n, v) => { n.sleep.look = v ? Number(v) : null; }),
      i.sleep.enabled && i.sleep.on_sleep === 'stop' && toggle('Share again on wake', '', i.sleep.resume_on_wake, (n, v) => { n.sleep.resume_on_wake = v; }),
      i.sleep.enabled && liveRow('Oyasumi\'s Status', 'live-asleep'))]),
    card(
      toggle('OSCLeash', 'No need to run the OSCLeash app; if it runs, Nyamote lets it walk you :3',
        i.leash.enabled, (n, v) => { n.leash.enabled = v; }),
      i.leash.enabled && numberRow('Top speed', i.leash.strength, 1, 100, (n, v) => { n.leash.strength = v; }, '%'),
      i.leash.enabled && numberRow('Slack', i.leash.deadzone, 0, 90, (n, v) => { n.leash.deadzone = v; }, '%'),
      i.leash.enabled && numberRow('Run past', i.leash.run ?? 70, 1, 100, (n, v) => { n.leash.run = v; }, '%'),
      i.leash.enabled && liveRow('Status', 'live-leash')),
    counterCard('headpat', 'Headpat counter', 'Counts headpats from a headpat sensor on your avatar. Panels with Counters on show the count.',
      i.counters.headpat, (n) => n.counters.headpat),
    counterCard('boop', 'Boop counter', 'Counts boops from a boop sensor on your avatar.',
      i.counters.boop, (n) => n.counters.boop),
  );

  $('sleep-row').hidden = !i.sleep.enabled;
  $('adult').replaceChildren(...renderAdult(i, live));
  renderLive();
}

/** The Pulsoid token: saved sealed on this PC, never shown again. */
function pulsoidRows(hr) {
  const tokenInput = el('input', { type: 'password', placeholder: 'Pulsoid token', autocomplete: 'off' });
  return [
    el('div', { class: 'row' },
      el('span', { class: 'dim' }, hr.pulsoid_token != null ? 'Token saved' : 'No token'),
      el('span', { class: 'num' }, tokenInput,
        el('button', { class: 'small', onclick: () => tokenInput.value.trim() && integCall('set_pulsoid_token', { token: tokenInput.value.trim() }) }, 'Save'),
        hr.pulsoid_token != null && el('button', { class: 'small danger', onclick: () => integCall('set_pulsoid_token', { token: '' }) }, 'Forget'))),
    el('div', { class: 'row' },
      el('span', { class: 'hint' }, 'Make a token on Pulsoid (pulsoid.net/ui/keys) with the data:heart_rate:read scope. Pulsoid asks for a BRO plan or its trial for this. The token stays on this PC.'),
      el('button', { class: 'small', onclick: () => invoke('open_pulsoid_keys').catch(showIntegError) }, 'Get a token')),
  ];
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

/** The wearer's own avatar parameters for the heart rate, one row each. */
function hrParamRows(list) {
  const rows = list.map((p, idx) => {
    const name = el('input', { type: 'text', spellcheck: 'false', placeholder: 'Parameter name',
      onchange: (e) => saveInteg((n) => { n.heart_rate.custom[idx].name = e.target.value.trim(); }) });
    name.value = p.name ?? '';
    const show = el('select', { onchange: (e) => saveInteg((n) => { n.heart_rate.custom[idx].show = e.target.value; }) },
      ...HR_SHOW.map(([v, label]) => el('option', { value: v }, label)));
    show.value = p.show ?? 'bpm';
    return el('div', { class: 'row' }, name,
      el('span', { class: 'num' }, show,
        el('button', { class: 'small danger', onclick: () => saveInteg((n) => { n.heart_rate.custom.splice(idx, 1); }) }, 'Remove')));
  });
  return [
    el('div', { class: 'row' },
      el('span', {}, 'Your own parameters', el('span', { class: 'hint' }, 'Written only if the avatar has them.')),
      list.length < MAX_HR_PARAMS && el('button', { class: 'small', onclick: () => saveInteg((n) => {
        n.heart_rate.custom = [...(n.heart_rate.custom ?? []), { name: '', show: 'bpm' }];
      }) }, 'Add parameter')),
    ...rows,
  ];
}

/** One shocker's limits. `range` is the service's [min, max] length in ms. */
function shockerCard(title, hint, c, set, range, extra) {
  return el('div', { class: 'card rows sub' },
    toggle(title, hint, c.exposed, set('exposed')),
    c.exposed && toggle('Allow shock', 'Off: vibrate and beep only.', c.shock_enabled, set('shock_enabled')),
    c.exposed && numberRow('Max strength', c.max_intensity, 1, 100, set('max_intensity'), '%'),
    c.exposed && numberRow('Max length', c.max_duration_ms, range[0], range[1], set('max_duration_ms'), 'ms'),
    c.exposed && numberRow('Cooldown', c.cooldown_ms ?? 1000, 0, 60000, set('cooldown_ms'), 'ms'),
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
      toggle('PiShock', 'Your API key and share codes stay on this PC. Viewers only see the shockers you show.', ps.enabled, (n, v) => { n.adult.pishock.enabled = v; }),
      ps.enabled && textRow('Username', ps.username, (n, v) => { n.adult.pishock.username = v; }, { placeholder: 'PiShock.com username' }),
      ps.enabled && el('div', { class: 'row' },
        el('span', { class: 'dim' }, ps.apikey != null ? 'Key saved' : 'No key'),
        el('span', { class: 'num' }, keyInput,
          el('button', { class: 'small', onclick: () => keyInput.value.trim() && integCall('set_pishock_key', { apikey: keyInput.value.trim() }) }, 'Save'),
          ps.apikey != null && el('button', { class: 'small danger', onclick: () => integCall('set_pishock_key', { apikey: '' }) }, 'Forget'))),
      ps.enabled && Object.keys(ps.shockers).length < 16 && el('div', { class: 'row' },
        el('span', { class: 'dim' }, 'Add a shocker'),
        el('span', { class: 'num' }, codeInput, nameInput, el('button', { class: 'small', onclick: add }, 'Add')))),
    ...shockers,
  ];
}

function renderAdult(i, live) {
  const a = i.adult;

  const os = a.openshock;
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

  const toysOf = (prefix) => (live.toys ?? []).filter((t) => t.id.startsWith(prefix)).map((t) => t.name).join(', ') || 'None found';

  return [
    card(
      toggle('OpenShock', 'Your token stays on this PC', os.enabled, (n, v) => { n.adult.openshock.enabled = v; }),
      os.enabled && el('div', { class: 'row' },
        el('span', { class: 'dim' }, os.token != null ? 'Token saved' : 'No token'),
        el('span', { class: 'num' }, tokenInput,
          el('button', { class: 'small', onclick: () => tokenInput.value.trim() && integCall('set_openshock_token', { token: tokenInput.value.trim() }) }, 'Save'),
          os.token != null && el('button', { class: 'small danger', onclick: () => integCall('set_openshock_token', { token: '' }) }, 'Forget'))),
      os.enabled && textRow('Server', os.api_url, (n, v) => { n.adult.openshock.api_url = v || 'https://api.openshock.app'; }),
      os.enabled && os.token != null && found.size === 0 && el('div', { class: 'row dim' }, 'Looking for shockers')),
    ...shockers,
    ...renderPiShock(a.pishock),
    card(
      toggle('Intiface', 'Toys connected through Intiface Central.', a.toys.enabled, (n, v) => { n.adult.toys.enabled = v; }),
      a.toys.enabled && textRow('Address', a.toys.intiface_url, (n, v) => { n.adult.toys.intiface_url = v || 'ws://127.0.0.1:12345'; }),
      a.toys.enabled && numberRow('Max level', a.toys.max_level, 0, 100, (n, v) => { n.adult.toys.max_level = v; }, '%'),
      a.toys.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Toys'), el('span', { class: 'ellipsis' }, toysOf('bp:')))),
    card(
      toggle('Lovense', 'Toys connected to Lovense Remote on this network (Game Mode).', a.lovense.enabled, (n, v) => { n.adult.lovense.enabled = v; }),
      a.lovense.enabled && textRow('Address', a.lovense.url, (n, v) => { n.adult.lovense.url = v || 'http://127.0.0.1:20010'; }),
      a.lovense.enabled && numberRow('Max level', a.lovense.max_level, 0, 100, (n, v) => { n.adult.lovense.max_level = v; }, '%'),
      a.lovense.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Toys'), el('span', { class: 'ellipsis' }, toysOf('lv:')))),
    card(
      toggle('DG-LAB Coyote', 'Coyote 3.0 or 2.0 e-stim box over Bluetooth. Viewers set strength and play waveforms, never above your max. Max 0 hides a channel.',
        a.coyote.enabled, (n, v) => { n.adult.coyote.enabled = v; }),
      ...(a.coyote.enabled ? [0, 1].flatMap((c) => [
        textRow(`Channel ${'AB'[c]} name`, a.coyote.labels[c], (n, v) => { n.adult.coyote.labels[c] = v.slice(0, 32) || 'AB'[c]; }),
        numberRow(`Channel ${'AB'[c]} max`, a.coyote.max[c], 0, 200, (n, v) => { n.adult.coyote.max[c] = v; }, '/ 200'),
      ]) : []),
      a.coyote.enabled && liveRow('Status', 'live-coyote')),
    card(
      toggle('VRC Shock Button', 'Requires the VRC Shock Button asset and osc',
        a.shock_button.enabled, (n, v) => { n.adult.shock_button.enabled = v; }),
      a.shock_button.enabled && numberRow('Gap between presses', a.shock_button.cooldown_s, 3, 600, (n, v) => { n.adult.shock_button.cooldown_s = v; }, 's'),
      a.shock_button.enabled && liveRow('Status', 'live-shock-button')),
    counterCard('thrust', 'Thrust counter', 'Counts thrusts from SPS on your avatar, or follows a thrust counter prefab. Shown on panels with the Thrust counter widget on.',
      a.thrust, (n) => n.adult.thrust),
    card(
      toggle('Pregnancy', 'Requires Pregnancy-OSC or an avatar with the VPS system. With VPS, your Nyamote cycle can also set Pregnancy/Fertile',
        a.pregnancy.enabled, (n, v) => { n.adult.pregnancy.enabled = v; }),
      a.pregnancy.enabled && liveRow('Status', 'live-pregnancy')),
  ];
}

/** A counter: on or off, the parameter it reads (empty: found by name), what it counted, and a reset. */
function counterCard(kind, title, hint, cfg, at) {
  return card(
    toggle(title, hint, cfg.enabled, (n, v) => { at(n).enabled = v; }),
    cfg.enabled && textRow('Parameter', cfg.param, (n, v) => { at(n).param = v.slice(0, 128); },
      { placeholder: kind === 'thrust' ? 'Found on the avatar (or SPS)' : 'Found on the avatar' }),
    cfg.enabled && liveRow('Counted', `live-counter-${kind}`),
    cfg.enabled && el('div', { class: 'row' },
      el('span', { class: 'hint' }, 'Reset sets this session and your total on Nyamote back to zero.'),
      el('button', { class: 'small danger', onclick: async () => {
        if (await ask('Your total on Nyamote goes back to zero too.', { title: `Reset the ${title.toLowerCase()}?`, ok: 'Reset', danger: true })) {
          invoke('reset_counter', { kind }).catch(showIntegError);
        }
      } }, 'Reset')));
}

function renderLive() {
  const live = status?.integrations;
  if (!live) return;
  const set = (id, text) => { const n = $(id); if (n) n.textContent = text; };
  set('live-track', live.track ? [live.track.title, live.track.artist].filter(Boolean).join(' - ') : 'Nothing');
  set('live-bpm', live.heart_rate ? `${live.heart_rate} bpm` : 'Not connected');
  set('live-asleep', !live.oyasumi ? 'OyasumiVR not running' : live.asleep ? 'Asleep' : 'Awake');
  set('live-leash', live.apps?.oscleash ? 'OSCLeash app is running, it walks you' : live.leashed ? 'Pulling' : 'Slack');
  set('live-shock-button', live.apps?.shock_button ? 'Running' : 'Not running');
  const e = live.estim;
  set('live-coyote', e ? `Connected, A ${e.strength[0] ?? 0} · B ${e.strength[1] ?? 0}${e.battery != null ? `, battery ${e.battery}%` : ''}` : 'Looking for the box (turn it on)');
  for (const c of live.counters ?? []) {
    set(`live-counter-${c.kind}`, c.source ? `${c.session} this session, from ${c.source}` : 'No sensor on this avatar');
  }
  const p = live.pregnancy;
  set('live-pregnancy', p ? `${p.pregnant ? `Pregnant, ${p.progress}%` : 'Not pregnant'}${p.children ? `, ${p.children} ${p.children === 1 ? 'child' : 'children'}` : ''}`
    : live.apps?.pregnancy ? 'Pregnancy-OSC running, avatar has no parameters' : 'No Pregnancy-OSC or VPS on this avatar');
}

function onStatusInteg() {
  const live = status?.integrations ?? {};
  const key = JSON.stringify([live.shockers_found ?? [], (live.toys ?? []).map((t) => t.id)]);
  if (key !== integKey) renderInteg();
  else renderLive();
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

function renderBlocked(list) {
  $('blocked-empty').hidden = list.length > 0;
  $('blocked').replaceChildren(...list.map((p) => el('li', {},
    el('span', { class: 'grow' }, el('b', {}, p.name), el('span', { class: 'hint' }, `Blocked ${when(p.created_at)}`)),
    p.reviewed_at ? el('span', { class: 'hint' }, 'Reviewed: stays blocked')
      : p.review_at ? el('span', { class: 'hint' }, 'Review asked')
      : el('button', { class: 'small', onclick: () => askReview(p.name) }, 'Ask for review'))));
}

async function loadBlocked() {
  showError('blocked-error', null);
  try { renderBlocked(await invoke('list_blocked')); }
  catch (err) { showError('blocked-error', err); }
}

async function askReview(name) {
  showError('blocked-error', null);
  try { renderBlocked(await invoke('ask_param_review', { name })); }
  catch (err) { showError('blocked-error', err); }
}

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
  try { showReport(await invoke('get_report', { id })); }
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

function stamp(ms) {
  const d = new Date(ms);
  const p = (n, w = 2) => String(n).padStart(w, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

async function pollConsole() {
  let lines;
  try { lines = await invoke('console', { since: consoleSince }); } catch { return; }
  if (lines.length === 0) return;
  const list = $('console');
  const follow = $('console-follow').checked;
  list.append(...lines.map((l) => el('li', { class: l.dir },
    el('span', { class: 'dim' }, stamp(l.at)),
    el('span', { class: 'dir' }, l.dir === 'out' ? '↑' : '↓'),
    el('span', { class: 'grow' }, l.text))));
  while (list.childElementCount > CONSOLE_KEEP) list.firstElementChild.remove();
  consoleSince = lines[lines.length - 1].n;
  $('console-empty').hidden = true;
  if (follow) list.scrollTop = list.scrollHeight;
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
  $('console-empty').hidden = false;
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
const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;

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
  render();
});
tauri.event.listen('bridge-event', (e) => {
  if (e.payload.kind === 'ask') showTab('home');
});
$('pair-again').addEventListener('click', () => {
  paired = false;
  render();
});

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
  bits.push('Nyamote reconnects by itself; VRChat and your local settings keep working.');
  $('maint-when').textContent = bits.join(' · ');
}
function clock(unix) {
  return new Date(unix * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}
