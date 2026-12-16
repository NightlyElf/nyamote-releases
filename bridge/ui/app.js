// Nyamote bridge window. Talks to the Rust side through Tauri's global API (no build step).
'use strict';

const tauri = window.__TAURI__;
const invoke = (cmd, args) => tauri.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);

const THEMES = [
  ['nyamote', 'Nyamote', '#ed79b5'],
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
applyTheme(localStorage.getItem('theme') || 'nyamote');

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
  if (v.via === 'osc_query') return 'Found';
  return 'Found (files only)';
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
  else setPill('bad', 'Not paired');
  const vrcFound = s.vrchat && s.vrchat.via !== 'not_found';
  setStat('st-vrchat', vrcFound ? 'ok' : 'bad', `VRChat: ${vrchatText(s.vrchat)}`);
  setStat('st-share', !paired ? '' : s.sharing ? 'ok' : 'warn', `Sharing: ${!paired ? '-' : s.sharing ? 'On' : 'Off'}`);
  $('rejected').hidden = s.link !== 'rejected';

  const share = $('share');
  share.className = `share ${s.sharing ? 'sharing' : 'stopped'}`;
  $('share-title').textContent = s.sharing ? 'Stop sharing' : 'Start sharing';
  $('share-sub').textContent = s.sharing ? 'Viewers can change your avatar' : 'Nobody can change your avatar';

  $('s-server').textContent = s.link === 'connected' ? 'Online' : s.link === 'connecting' ? 'Connecting' : s.link === 'rejected' ? 'Refused' : '-';
  $('s-vrchat').textContent = vrchatText(s.vrchat);
  $('s-avatar').textContent = s.avatar_name || s.avatar_id || '-';
  $('s-avatar').title = s.avatar_id ? `${s.avatar_id} (${s.param_count} parameters)` : '';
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

  onStatusInteg();
}

async function refresh() {
  const snap = await invoke('snapshot');
  paired = snap.paired;
  status = snap.status;
  integ = snap.integrations;
  integKey = '';
  $('version').textContent = snap.version;
  $('side-version').textContent = snap.version;
  $('autostart').checked = snap.autostart;
  $('set-osc').textContent = String(snap.ports.osc_in);
  $('set-query').textContent = String(snap.ports.oscquery);
  $('set-service').textContent = snap.ports.service;
  if (!$('pair-server').value && snap.status.server_url) $('pair-server').value = host(snap.status.server_url);
  render();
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
$('dismiss').addEventListener('click', () => invoke('dismiss_notices'));
$('refetch').addEventListener('click', () => invoke('refetch'));
$('quit').addEventListener('click', () => invoke('quit'));
$('autostart').addEventListener('change', async (e) => {
  try { e.target.checked = await invoke('set_autostart', { on: e.target.checked }); }
  catch (err) { e.target.checked = !e.target.checked; ask(String(err), { title: 'Could not change start with Windows', cancel: false }); }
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
      toggle('Chatbox', 'Viewers can write in your chatbox from a panel.', i.chatbox.enabled, (n, v) => { n.chatbox.enabled = v; }),
      toggle('Give way to VRCOSC', 'When VRCOSC starts, the chatbox turns off, and back on when VRCOSC closes. Turn it on yourself and it stays on.',
        i.chatbox.defer_to_vrcosc, (n, v) => { n.chatbox.defer_to_vrcosc = v; }),
      i.chatbox.defer_to_vrcosc && liveRow('VRCOSC', 'live-vrcosc')),
    card(
      toggle('Now playing', 'Shows the song from Windows media controls on your panels.', i.music.enabled, (n, v) => { n.music.enabled = v; }),
      i.music.enabled && toggle('Include browsers', 'Off: tabs in Chrome, Edge or Firefox are never shared.',
        i.music.allow_browsers, (n, v) => { n.music.allow_browsers = v; }),
      i.music.enabled && liveRow('Playing', 'live-track')),
    card(
      toggle('Heart rate', 'Reads a Bluetooth heart rate strap or watch and shows it on your panels.', i.heart_rate.enabled, (n, v) => { n.heart_rate.enabled = v; }),
      i.heart_rate.enabled && textRow('Device name', i.heart_rate.device, (n, v) => { n.heart_rate.device = v; }, { placeholder: 'First one found' }),
      i.heart_rate.enabled && toggle('Send to avatar', 'Writes the common heart rate parameters, if the avatar has them.',
        i.heart_rate.avatar_params, (n, v) => { n.heart_rate.avatar_params = v; }),
      ...(i.heart_rate.enabled ? hrParamRows(i.heart_rate.custom ?? []) : []),
      i.heart_rate.enabled && liveRow('Heart rate', 'live-bpm')),
    card(
      toggle('Start with SteamVR', 'Adds Nyamote to the SteamVR startup list.', i.steamvr.enabled, (n, v) => { n.steamvr.enabled = v; }),
      toggle('XSOverlay', 'Shows join requests and warnings in XSOverlay.', i.xsoverlay.enabled, (n, v) => { n.xsoverlay.enabled = v; })),
    card(
      toggle('Sleep mode', 'Follows an avatar parameter, for example one set by OyasumiVR.', i.sleep.enabled, (n, v) => { n.sleep.enabled = v; }),
      i.sleep.enabled && textRow('Parameter', i.sleep.param, (n, v) => { n.sleep.param = v || 'Nyamote/Sleep'; }),
      i.sleep.enabled && selectRow('When asleep', i.sleep.on_sleep,
        [['stop', 'Stop sharing'], ['look', 'Use a look'], ['nothing', 'Do nothing']], (n, v) => { n.sleep.on_sleep = v; }),
      i.sleep.enabled && i.sleep.on_sleep === 'look' && selectRow('Look', String(i.sleep.look ?? ''),
        [['', 'Pick a look'], ...(status?.looks ?? []).map((l) => [String(l.id), `${l.name} (${l.panel})`])],
        (n, v) => { n.sleep.look = v ? Number(v) : null; }),
      i.sleep.enabled && i.sleep.on_sleep === 'stop' && toggle('Share again on wake', '', i.sleep.resume_on_wake, (n, v) => { n.sleep.resume_on_wake = v; }),
      i.sleep.enabled && liveRow('Now', 'live-asleep')),
    card(
      toggle('Leash', 'When someone grabs your avatar\'s leash in game, you walk the way it is pulled. Lets go while sharing is stopped or Safety mode is on.',
        i.leash.enabled, (n, v) => { n.leash.enabled = v; }),
      i.leash.enabled && textRow('Parameter prefix', i.leash.prefix, (n, v) => { n.leash.prefix = v || 'Leash'; }, { placeholder: 'Leash' }),
      i.leash.enabled && numberRow('Top speed', i.leash.strength, 1, 100, (n, v) => { n.leash.strength = v; }, '%'),
      i.leash.enabled && numberRow('Slack', i.leash.deadzone, 0, 90, (n, v) => { n.leash.deadzone = v; }, '%'),
      i.leash.enabled && liveRow('Now', 'live-leash')),
  );

  $('adult').replaceChildren(...renderAdult(i, live));
  renderLive();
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
  if (!a.confirmed_at) {
    return [el('div', { class: 'card stack' },
      el('span', { class: 'dim' }, 'Shockers and toys. Only for adults, and only with your consent. Each one stays off until you turn it on, and you set the limits.'),
      el('button', { onclick: async () => {
        if (await ask('Shockers and toys. Each one stays off until you turn it on.', { title: 'Are you 18 or older?', ok: 'Yes, show 18+' })) integCall('confirm_adult', { confirmed: true });
      } }, 'I am 18 or older'))];
  }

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
      toggle('OpenShock', 'Your token stays on this PC. Viewers only see the shockers you show.', os.enabled, (n, v) => { n.adult.openshock.enabled = v; }),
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
    el('div', { class: 'row foot' }, el('span'),
      el('button', { class: 'link', onclick: async () => {
        if (await ask('Every 18+ integration turns off.', { title: 'Hide the 18+ integrations?', ok: 'Hide and turn off', danger: true })) integCall('confirm_adult', { confirmed: false });
      } }, 'Hide 18+ and turn it off')),
  ];
}

function renderLive() {
  const live = status?.integrations;
  if (!live) return;
  const set = (id, text) => { const n = $(id); if (n) n.textContent = text; };
  set('live-vrcosc', live.vrcosc ? 'Running' : 'Not running');
  set('live-track', live.track ? [live.track.title, live.track.artist].filter(Boolean).join(' - ') : 'Nothing');
  set('live-bpm', live.heart_rate ? `${live.heart_rate} bpm` : 'Not connected');
  set('live-asleep', live.asleep ? 'Asleep' : 'Awake');
  set('live-leash', live.leashed ? 'Pulling' : 'Slack');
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

// --- live updates ---------------------------------------------------------

tauri.event.listen('status', (e) => {
  status = e.payload;
  // A refused token means the device is gone; keep showing the main view with the banner.
  render();
});
tauri.event.listen('bridge-event', (e) => {
  if (e.payload.kind === 'ask') showTab('home');
  if (e.payload.kind === 'chatbox_switched' && integ) {
    integ.chatbox.enabled = e.payload.on;
    renderInteg();
  }
});
$('pair-again').addEventListener('click', () => {
  paired = false;
  render();
});

refresh().then(loadReports);
