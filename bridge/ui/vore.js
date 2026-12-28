// Vore: its settings, and its page with who is inside, what happened and the achievements. The names stay on
// this PC and are hidden while streaming. Uses the helpers of app.js, which runs after this file.
'use strict';

const vorePage = (() => {
  const KINDS = ['oral', 'cock', 'breast', 'anal'];
  const NAME = { oral: 'Oral vore', cock: 'Cock vore', breast: 'Breast vore', anal: 'Anal vore' };
  const WHERE = { oral: 'belly', cock: 'balls', breast: 'breasts', anal: 'butt' };
  /** What grows with them. */
  const GROWS = { ...WHERE, anal: 'belly' };
  const STAGE = { swallow: 'Going down', held: 'Held', digest: 'Digesting' };
  const EATEN_LINE = '♡ Inside someone for {time}';
  const LINE = '♡ {inside} inside for {time}';

  const VIEWS = [['now', 'Now'], ['numbers', 'Numbers'], ['history', 'History'], ['awards', 'Achievements']];

  let book = null;
  let rev = -1;
  let busy = false;
  let shape = '';
  let mshape = '';
  let hidden = null;
  let view = 'now';
  /** The place the next one goes, whose "⋯" is open, and whether the wearer is filling in who ate them. */
  let place = null;
  let more = null;
  let mineMore = false;

  const live = () => status?.integrations?.vore ?? {};
  const cfg = () => integ?.adult.vore;
  const who = (name) => name ? pregBook.who(name) : 'Someone';
  const send = async (cmd) => {
    try { await invoke('vore', { cmd }); showError('vore-error', null); } catch (err) { showError('vore-error', err); }
  };
  const btn = (text, onclick, cls = '') => el('button', { class: `small ${cls}`, onclick }, text);

  // --- settings ---

  function state(i, l) {
    const v = i.adult.vore, on = KINDS.filter((k) => v[k].on);
    if (!v.enabled) return ['off', 'Off'];
    if (!on.length) return ['warn', 'Pick a kind'];
    if (!status?.avatar_id) return ['warn', 'Waiting for VRChat'];
    const none = (l.vore?.ways ?? []).find((w) => !w.slider);
    if (none) return ['warn', `No slider for your ${GROWS[none.kind]}`];
    const n = l.vore?.inside?.length ?? 0;
    return ['ok', n ? `${n} inside` : 'Nobody inside'];
  }

  /** What this avatar has for it. */
  const systemRow = (name) => el('div', { class: 'row keep' }, el('span', { class: 'dim' }, 'On this avatar'), el('span', { class: name ? '' : 'dim' }, name || 'No system we know'));

  function wayCard(v, kind, l) {
    const w = v[kind], set = (f) => (n, x) => { n.adult.vore[kind][f] = x; };
    const found = (l.vore?.ways ?? []).find((x) => x.kind === kind)?.slider;
    const pick = (f) => (x) => saveInteg((n) => { n.adult.vore[kind][f] = x.slice(0, 128); });
    // As found on this avatar: VRCFury can change the start of a name.
    const own = (l.vore?.ways ?? []).find((x) => x.kind === kind) ?? {}, auto = (name) => name ? `Automatic: ${name}` : 'None';
    const systems = (l.vore?.found?.kinds?.[KINDS.indexOf(kind)] ?? []).join(', ');
    const note = avId() && ['sensor', 'tell'].some((f) => w[f] && !own[f]) ? notOn() : '';
    return card(toggle(NAME[kind], `They end up in your ${WHERE[kind]}.`, w.on, set('on')),
      avId() && (w.on || systems) && systemRow(systems),
      w.on && avId() && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Size slider'),
        el('span', { class: 'num' }, el('span', { class: `ellipsis${found ? ' mono' : ' warn'}`, title: found ?? '' }, found ?? 'None found'), btn(found ? 'Change' : 'Pick one', () => showTab('body')))),
      w.on && numberRow(['Biggest', 'How far your size slider goes.'], w.max, 10, 100, set('max'), '%'),
      w.on && !own.system && (w.sensor || own.sensor) && toggle('Auto let out', 'When the sensor or toggle goes off again.', w.follow, set('follow')),
      w.on && kind === 'cock' && toggle('SPS eats', 'Whoever is all the way on your plug for 3 seconds.', w.sps, set('sps')),
      w.on && kind === 'cock' && el('p', { class: 'hint foot-note' }, `Digest someone and you cum ${nums().boost}x as much, a few times.${spsCock(integ) ? '' : ' Needs SPS stats and a cock on the Body page.'}`),
      note && el('p', { class: 'hint warn foot-note' }, note),
      w.on && advanced(`vore-${kind}`, false,
        el('div', { class: 'row' }, el('span', {}, 'Eats by itself', el('span', { class: 'hint' }, 'When this sensor or toggle goes on.')),
          pickButton(w.sensor, auto(own.system ?? own.sensor), { title: 'Sensor that eats someone', auto: 'None', fits: (p) => p.kind !== 'int' }, pick('sensor'))),
        el('div', { class: 'row' }, el('span', {}, 'Tell another system', el('span', { class: 'hint' }, 'Set while someone is inside.')),
          pickButton(w.tell, auto(own.tell), { title: 'Parameter to set', auto: 'None', fits: (p) => p.writable && p.name !== found }, pick('tell')))));
  }

  function cards(i, l) {
    const v = i.adult.vore, set = (f) => (n, x) => { n.adult.vore[f] = x; }, eset = (f) => (n, x) => { n.adult.vore.eaten[f] = x; };
    const main = card(toggle('Vore', 'Your body grows with whoever is inside.', v.enabled, set('enabled')),
      v.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Who is inside, and your numbers'), btn('Open Vore', () => showTab('vore'))));
    if (!v.enabled) return [main];
    return [main, ...KINDS.map((k) => wayCard(v, k, l)),
      card(el('div', { class: 'row head' }, 'How it goes'),
        numberRow(['Swallowing takes', 'Until they are all the way in.'], v.swallow_s, 3, 600, set('swallow_s'), 's'),
        numberRow(['Biggest at', 'How many inside make you that big.'], v.full_at, 1, 20, set('full_at'), 'people'),
        toggle('They struggle', 'Now and then, by themselves.', v.struggle, set('struggle')),
        toggle('Digestion', 'Whoever is inside gets digested after a while.', v.digest, set('digest')),
        v.digest && numberRow(['Starts after', 'How long they are safe first.'], v.hold_min, 0, 1440, set('hold_min'), 'min'),
        v.digest && numberRow(['Takes', 'Until nothing is left of them.'], v.digest_min, 1, 1440, set('digest_min'), 'min')),
      card(el('div', { class: 'row head' }, 'What viewers can do'),
        toggle('Struggles', 'They make whoever is inside struggle.', v.viewers_struggle, set('viewers_struggle')),
        toggle('Requests', 'They ask to be eaten, and you answer each time.', v.viewers_ask, set('viewers_ask')),
        v.viewers_ask && (l.vore?.opens || v.open_seat) && toggle('Open seat', 'Your vore system goes on when you say yes, and off again after.', v.open_seat, set('open_seat')),
        el('p', { class: 'hint foot-note' }, 'Only on panels with the Vore widget on. They never see names.')),
      card(toggle('Get eaten', 'Notices it from PreyThing, or another sensor.', v.eaten.on, eset('on')),
        avId() && systemRow((l.vore?.found?.eaten ?? []).join(', ')),
        v.eaten.on && toggle('Show on panels', 'Never who.', v.eaten.show, eset('show')),
        v.eaten.on && (l.vore?.shows || v.eaten.prey_thing) && toggle('Move PreyThing', 'Shows your digestion, when Avatar Comms tells how far you are.', v.eaten.prey_thing, eset('prey_thing')),
        v.eaten.on && advanced('eaten', avId() && !l.vore?.me_sensor,
          foundRow('Sensor', v.eaten.sensor, l.vore?.me_sensor, { title: 'Sensor that feels you got eaten', fits: (p) => p.kind !== 'int' }, eset('sensor')))),
      chatboxLink('How many are inside, and for how long.')];
  }

  function chatCard(i) {
    const v = i.adult.vore;
    return card(toggle('Vore', 'Shows while someone is inside.', v.chatbox, (n, x) => { n.adult.vore.chatbox = x; }),
      v.chatbox && textRow('Text', v.chat_text, (n, x) => { n.adult.vore.chat_text = x || LINE; }, { maxlength: '144', 'aria-label': 'Vore text' }),
      v.chatbox && el('p', { class: 'hint foot-note' }, 'Use {inside}, {time}, {stage} or {total}.'),
      v.chatbox && v.eaten.on && textRow(['Inside someone', 'Written while you are eaten.'], v.eaten.chat_text, (n, x) => { n.adult.vore.eaten.chat_text = x || EATEN_LINE; }, { maxlength: '144', 'aria-label': 'Eaten text' }),
      v.chatbox && v.eaten.on && el('p', { class: 'hint foot-note' }, 'Use {time} or {stage}.'),
      v.chatbox && !v.enabled && openRow('vore', false, 'Vore'));
  }

  // --- home ---

  /** Viewers who ask to be eaten, and those whose seat is open. */
  const asks = () => [...(live().asks ?? []).map((a) => el('div', { class: 'card join' },
    el('span', { class: 'grow' }, el('b', {}, who(a.name)), ` wants to be in your ${WHERE[a.kind]}`),
    btn('Eat', () => send({ do: 'answer', who: a.who, yes: true }), 'primary'),
    btn('No', () => send({ do: 'answer', who: a.who, yes: false })))),
  ...(live().waits ?? []).map((w) => el('div', { class: 'card join' },
    el('span', { class: 'grow' }, `A seat in your ${WHERE[w.kind]} is open for `, el('b', {}, who(w.name))),
    btn('Close it', () => send({ do: 'close', who: w.who }))))];

  // --- the page ---

  const cap = (s) => s[0].toUpperCase() + s.slice(1);
  const big = (text, onclick, attrs = {}) => el('button', { onclick, ...attrs }, text);
  const meter = (now) => el('div', { class: 'meter', role: 'progressbar', 'aria-label': 'Progress', 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': String(now) }, el('span', { style: `width: ${now}%` }));
  function setMeter(bar, now, show) {
    bar.hidden = !show;
    bar.setAttribute('aria-valuenow', String(now));
    bar.firstChild.style.width = `${now}%`;
  }
  function nameInput(name, label, cmd) {
    const input = el('input', { type: 'text', maxlength: '32', spellcheck: 'false', placeholder: 'Someone', 'aria-label': label, onchange: (e) => send(cmd(e.target.value.trim())) });
    input.value = name;
    return input;
  }
  /** Shows the few things one rarely needs. */
  const dots = (key, open, set) => big('⋯', () => { set(!open); shape = mshape = ''; draw(); document.querySelector(`#vore-now [data-key="${key}"]`)?.focus(); },
    { class: 'more-b', title: 'More', 'aria-label': 'More', 'aria-expanded': String(open), 'data-key': key });

  function row(p) {
    const open = more === p.id;
    return el('div', { class: 'prey', 'data-id': String(p.id) },
      el('div', { class: 'name' }, el('b', { class: 'ellipsis' }, who(p.name)), el('span', { class: 'hint at' })),
      el('div', {}, meter(p.pct), el('span', { class: 'hint for' })),
      el('div', { class: 'acts' },
        cfg().digest && p.stage === 'held' && big('Digest now', () => send({ do: 'digest', id: p.id }), { 'data-key': `digest-${p.id}` }),
        big('Let out', () => send({ do: 'out', id: p.id }), { 'data-key': `out-${p.id}` }),
        dots(`more-${p.id}`, open, (x) => { more = x ? p.id : null; })),
      open && el('div', { class: 'more' }, !pregBook.streaming() && nameInput(p.name, 'Name', (name) => ({ do: 'name', id: p.id, name })),
        big('Never happened', () => send({ do: 'undo', id: p.id }))));
  }

  /** Where in someone the wearer is. */
  function whereSelect(kind, onchange) {
    const s = el('select', { 'aria-label': 'Where you are', onchange }, el('option', { value: '' }, 'Where?'), ...KINDS.map((k) => el('option', { value: k }, `In their ${WHERE[k]}`)));
    s.value = kind ?? '';
    return s;
  }

  /** The wearer inside someone: one line until it happens. */
  function mine(me) {
    const hide = pregBook.streaming();
    if (!me) {
      const by = el('input', { type: 'text', maxlength: '32', spellcheck: 'false', placeholder: 'Who, if you like', 'aria-label': 'Who ate you' });
      const at = whereSelect(null);
      return el('div', { class: 'prey slim' },
        el('div', { class: 'mine-l' }, el('b', {}, 'You inside someone'), el('span', { class: 'hint' }, 'Not now')),
        el('div', { class: 'acts' }, big(mineMore ? 'Cancel' : 'I got eaten', () => { mineMore = !mineMore; mshape = ''; draw(); $('vore-mine').querySelector(mineMore ? 'input' : 'button')?.focus(); }, { 'aria-expanded': String(mineMore), 'data-key': 'mine' })),
        mineMore && el('div', { class: 'more' }, by, at, big('Save', () => { mineMore = false; mshape = ''; draw(); send({ do: 'in', name: by.value.trim(), kind: at.value || null }); }, { class: 'primary' })));
    }
    return el('div', { class: 'prey me' },
      el('div', { class: 'name' }, el('b', { class: 'ellipsis' }, `You inside ${me.name && !hide ? me.name : 'someone'}`), el('span', { class: 'hint at' })),
      el('div', {}, meter(me.digest), el('span', { class: 'hint for' })),
      el('div', { class: 'acts' }, status?.integrations?.nearby?.held && big('Struggle', () => send({ do: 'squirm' }), { 'data-key': 'squirm' }),
        big('Got digested', () => send({ do: 'melted' }), { title: 'Nothing is left of you.', 'data-key': 'melted' }), big('Got out', () => send({ do: 'left' }), { title: 'They let you go.', 'data-key': 'left' }),
        dots('mine', mineMore, (x) => { mineMore = x; })),
      mineMore && el('div', { class: 'more' }, !hide && nameInput(me.name, 'Who ate you', (name) => ({ do: 'by', name })), whereSelect(me.kind, (e) => send({ do: 'where', kind: e.target.value || null })), big('Never happened', () => send({ do: 'not_in' }))));
  }

  /** One for each kind that is on: how big it is, and a click picks where the next one goes. */
  const placeTile = (k) => el('button', { class: 'place', 'data-kind': k, 'data-key': `place-${k}`, onclick: () => { place = k; draw(); } },
    el('span', { class: 'top' }, el('b', {}, cap(WHERE[k])), el('span', { class: 'hint n' })), el('span', { class: 'meter' }, el('span', {})), el('span', { class: 'hint how' }));

  /** Replaces what is in `box`, and keeps the keyboard's place. */
  function put(box, ...nodes) {
    const key = box.contains(document.activeElement) && document.activeElement.dataset.key;
    box.replaceChildren(...nodes);
    if (key) box.querySelector(`[data-key="${key}"]`)?.focus();
  }

  function drawViews() {
    put($('vore-views'), ...VIEWS.map(([key, name]) => el('button', { class: key === view ? 'on' : '', 'aria-pressed': String(key === view), 'data-key': key, onclick: () => { view = key; drawViews(); drawBook(); draw(); } }, name)));
    $('vore-now').hidden = view !== 'now';
    $('vore-view').hidden = view === 'now';
    $('vore-foot').hidden = view !== 'numbers';
  }

  /** Redrawn when someone comes, goes or gets further; the rest only changes its text, so a click always lands. */
  function draw() {
    if (later(draw)) return;
    const v = cfg();
    $('vore-tab').hidden = !v?.enabled;
    if ($('tab-vore').hidden) return;
    if (!v?.enabled) return showTab('integrations');
    if (rev !== (live().rev ?? 0)) load();
    if (view !== 'now') return;
    const l = live(), inside = l.inside ?? [], on = KINDS.filter((k) => v[k].on);
    const now = JSON.stringify([on, v.digest, pregBook.streaming(), inside.map((p) => [p.id, p.name, p.stage]), more]);
    // Nobody's typing is interrupted, except when a stream starts: names go at once.
    const at = document.activeElement?.closest('input') ?? null, hides = hidden !== pregBook.streaming();
    hidden = pregBook.streaming();
    if (!on.includes(place)) place = on[0] ?? null;
    if (now !== shape && (hides || !$('vore-inside').contains(at))) {
      shape = now;
      put($('vore-places'), ...on.map(placeTile));
      put($('vore-inside'), ...(inside.length ? inside.map(row) : [el('div', { class: 'none' }, on.length ? 'Nobody inside. Pick a place above and eat someone.' : 'Pick a kind in the settings first.')]));
      $('vore-places').hidden = $('vore-add').hidden = !on.length;
      $('vore-all').hidden = !inside.length;
      $('vore-out').hidden = inside.length < 2;
    }
    if (place) $('vore-eat').textContent = `Eat into ${WHERE[place]}`;
    for (const t of $('vore-places').children) {
      const k = t.dataset.kind, w = (l.ways ?? []).find((x) => x.kind === k), n = inside.filter((p) => p.kind === k).length, size = w?.size ?? 0;
      t.classList.toggle('on', k === place);
      t.setAttribute('aria-pressed', String(k === place));
      t.querySelector('.n').textContent = n ? `${n} inside` : '';
      t.querySelector('.meter span').style.width = `${size}%`;
      const how = t.querySelector('.how');
      how.textContent = w?.slider ? (n || size ? `${size}% big` : 'Empty') : avId() ? 'No slider on this avatar' : 'No avatar yet';
      how.title = w?.slider ?? '';
      how.classList.toggle('warn', !w?.slider && !!avId());
    }
    $('vore-mine').hidden = !v.eaten.on;
    const me = l.me ?? null, mnow = JSON.stringify([me && [me.name, me.kind, me.at], pregBook.streaming(), status?.integrations?.nearby?.held, mineMore]);
    if (mnow !== mshape && (hides || !$('vore-mine').contains(at))) {
      mshape = mnow;
      put($('vore-mine'), mine(me));
    }
    const mbar = me && $('vore-mine').querySelector('.meter');
    if (mbar) {
      setMeter(mbar, me.digest, me.digest > 0);
      $('vore-mine').querySelector('.at').textContent = `${me.digest ? 'Digesting' : 'Held'}${me.kind ? ` in their ${WHERE[me.kind]}` : ''}`;
      $('vore-mine').querySelector('.for').textContent = span(Math.max(0, Date.now() - me.at));
    }
    $('vore-boost').hidden = !l.boost;
    $('vore-boost').textContent = l.boost ? `You cum ${nums().boost}x as much, ${count(l.boost, 'more time', 'more times')}.` : '';
    for (const p of inside) {
      const r = $('vore-inside').querySelector(`[data-id="${p.id}"]`);
      if (!r) continue;
      r.querySelector('.at').textContent = `${STAGE[p.stage]} in your ${WHERE[p.kind]}`;
      r.querySelector('.for').textContent = [span(Math.max(0, Date.now() - p.at)), p.struggles && count(p.struggles, 'struggle', 'struggles'), p.viewer && 'from a panel'].filter(Boolean).join(' · ');
      setMeter(r.querySelector('.meter'), p.pct, p.stage !== 'held');
    }
  }

  async function load() {
    if (busy) return;
    busy = true;
    rev = live().rev ?? 0;
    try { book = await invoke('vore_book'); drawBook(); } catch (err) { showError('vore-error', err); }
    busy = false;
  }

  /** The other three tabs. */
  function drawBook() {
    if (book && view !== 'now') $('vore-view').replaceChildren(...{ numbers, history, awards }[view]().filter(Boolean));
  }

  function numbers() {
    const t = book.total, m = book.me_sum, line = ([k, x]) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, k), el('span', {}, x));
    const kinds = KINDS.map((k) => [k, book.sums[k]]).filter(([, s]) => s?.eaten).sort(([, a], [, b]) => b.eaten - a.eaten), most = kinds[0]?.[1].eaten;
    const long = (ms) => ms ? span(ms) : '-';
    return [el('section', { class: 'card pad stats-hero vore-hero' },
      el('div', {}, el('b', { class: 'stats-big' }, num.format(t.eaten)), el('div', { class: 'hint' }, 'eaten')),
      el('div', {}, el('div', { class: 'vore-split' }, t.digested > 0 && el('span', { style: `flex-grow: ${t.digested}` }), t.out > 0 && el('span', { class: 'out', style: `flex-grow: ${t.out}` })),
        el('div', { class: 'vore-key hint' }, el('span', {}, `${num.format(t.digested)} digested`), el('span', {}, `${num.format(t.out)} let out`)))),
    kinds.length > 0 && el('section', { class: 'card vore-kinds' }, ...kinds.map(([k, s]) => el('div', { title: `${num.format(s.out)} let out` }, el('b', {}, NAME[k]),
      el('span', { class: 'meter' }, el('span', { style: `width: ${s.eaten / most * 100}%` })), el('span', { class: 'n' }, num.format(s.eaten)), el('span', { class: 'hint' }, `${num.format(s.digested)} digested · longest ${long(s.longest_ms)}`)))),
    el('div', { class: `stats-two${cfg().eaten.on || m.eaten ? '' : ' one'}` },
      el('section', { class: 'card pad' }, el('div', { class: 'ch' }, 'Records'), ...[['Longest', long(t.longest_ms)], ['Most at once', num.format(book.most)], ['Struggles', num.format(t.struggles)]].map(line)),
      (cfg().eaten.on || m.eaten > 0) && el('section', { class: 'card pad' }, el('div', { class: 'ch' }, 'You inside others'), ...[['Times', num.format(m.eaten)], ['Digested', num.format(m.digested)], ['Longest', long(m.longest_ms)]].map(line)))];
  }

  function history() {
    const rows = [...book.past.map((p) => [p.at, NAME[p.kind], num.format(p.struggles), p, 'Let out']), ...book.me_past.map((p) => [p.at, p.kind ? `You, in their ${WHERE[p.kind]}` : 'Ate you', '', p, 'You got out'])].sort((a, b) => b[0] - a[0]);
    const box = el('section', { class: 'card pad stat-table tall' });
    statsTable(box, ['When', 'Who', 'Kind', 'Time inside', 'Struggles', 'How it ended'],
      rows.map(([at, kind, struggles, p, got]) => [when(at / 1000), who(p.name), kind, span(p.until - p.at), struggles, p.end === 'digested' ? 'Digested' : got]), 'Nobody yet.');
    return [box];
  }

  function awards() {
    return [el('span', { class: 'hint' }, `${book.awards.filter((a) => a.at).length} of ${book.awards.length}`),
      el('div', { class: 'awards' }, ...[...book.awards].sort((a, b) => !!b.at - !!a.at).map((a) => el('div', { class: a.at ? 'got' : '' },
        el('img', { src: `awards/vore_${a.id}.webp`, width: '64', height: '64', alt: '', loading: 'lazy' }),
        el('div', {}, el('b', {}, a.name), el('span', { class: 'hint' }, a.hint), awardStep(a) ?? el('span', { class: 'hint' }, a.at ? when(a.at / 1000) : 'Not yet')))))];
  }

  /** The page was opened. */
  function open() {
    shape = mshape = '';
    rev = -1;
    more = null;
    mineMore = false;
    drawViews();
    draw();
  }

  function wire() {
    const eat = () => {
      if (!place) return;
      send({ do: 'eat', kind: place, name: $('vore-name').value.trim() });
      $('vore-name').value = '';
    };
    $('vore-eat').addEventListener('click', eat);
    $('vore-name').addEventListener('keydown', (e) => { if (e.key === 'Enter' && !e.isComposing) eat(); });
    $('vore-out').addEventListener('click', () => send({ do: 'out_all' }));
    $('vore-try').addEventListener('click', () => send({ do: 'struggle' }));
    $('vore-settings').addEventListener('click', () => { goTo('vore'); showTab('integrations'); });
    $('vore-reset').addEventListener('click', async () => {
      if (await ask('Your numbers, history and achievements go. Whoever is inside stays.', { title: 'Reset vore?', ok: 'Reset', danger: true })) send({ do: 'reset' });
    });
    // Streaming hides the names, and the time goes on.
    let hid = false;
    setInterval(() => {
      if ($('tab-vore').hidden) return;
      if (hid !== pregBook.streaming()) { hid = pregBook.streaming(); drawBook(); }
      draw();
    }, 1000);
  }

  return { KINDS, state, cards, chatCard, asks, draw, open, wire };
})();
