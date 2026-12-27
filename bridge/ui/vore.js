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

  let book = null;
  let rev = -1;
  let busy = false;
  let shape = '';
  let mshape = '';
  let hidden = null;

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
    const note = status?.avatar_id && ['sensor', 'tell'].some((f) => w[f] && !own[f]) ? 'Not on the avatar you wear.' : '';
    return card(toggle(NAME[kind], `They end up in your ${WHERE[kind]}.`, w.on, set('on')),
      status?.avatar_id && (w.on || systems) && systemRow(systems),
      w.on && status?.avatar_id && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Size slider'),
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
        status?.avatar_id && systemRow((l.vore?.found?.eaten ?? []).join(', ')),
        v.eaten.on && toggle('Show on panels', 'Never who.', v.eaten.show, eset('show')),
        v.eaten.on && (l.vore?.shows || v.eaten.prey_thing) && toggle('Move PreyThing', 'Shows your digestion, when Avatar Comms tells how far you are.', v.eaten.prey_thing, eset('prey_thing')),
        v.eaten.on && advanced('eaten', status?.avatar_id && !l.vore?.me_sensor,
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

  function row(p) {
    const hide = pregBook.streaming();
    const name = hide ? el('b', {}, p.name ? 'Name hidden' : 'Someone')
      : el('input', { type: 'text', maxlength: '32', spellcheck: 'false', placeholder: 'Someone', 'aria-label': 'Name', onchange: (e) => send({ do: 'name', id: p.id, name: e.target.value.trim() }) });
    if (!hide) name.value = p.name;
    return el('div', { class: 'prey', 'data-id': String(p.id) },
      el('div', { class: 'top' }, name, el('span', { class: 'hint' })),
      el('div', { class: 'meter', role: 'progressbar', 'aria-label': 'Progress', 'aria-valuemin': '0', 'aria-valuemax': '100' }, el('span', {})),
      el('div', { class: 'acts' },
        cfg().digest && p.stage === 'held' && btn('Digest now', () => send({ do: 'digest', id: p.id })),
        btn('Let out', () => send({ do: 'out', id: p.id }), 'primary'),
        btn('Never happened', () => send({ do: 'undo', id: p.id }))));
  }

  /** Where in someone the wearer is. */
  function whereSelect(kind, onchange) {
    const s = el('select', { 'aria-label': 'Where you are', onchange }, el('option', { value: '' }, 'Where?'), ...KINDS.map((k) => el('option', { value: k }, `In their ${WHERE[k]}`)));
    s.value = kind ?? '';
    return s;
  }

  /** The wearer inside someone. */
  function mine(me) {
    if (!me) {
      const by = el('input', { type: 'text', maxlength: '32', spellcheck: 'false', placeholder: 'Who, if you like', 'aria-label': 'Who ate you' });
      const at = whereSelect(null);
      return [by, el('div', { class: 'vore-acts' }, at, tip(btn('Got eaten', () => send({ do: 'in', name: by.value.trim(), kind: at.value || null }), 'primary'), 'Someone ate you, and Nyamote didn\'t notice.'))];
    }
    const hide = pregBook.streaming();
    const name = hide ? el('b', {}, me.name ? 'Name hidden' : 'Someone')
      : el('input', { type: 'text', maxlength: '32', spellcheck: 'false', placeholder: 'Someone', 'aria-label': 'Who ate you', onchange: (e) => send({ do: 'by', name: e.target.value.trim() }) });
    if (!hide) name.value = me.name;
    return [el('div', { class: 'prey' }, el('div', { class: 'top' }, name, el('span', { class: 'hint' })),
      me.digest > 0 && el('div', { class: 'meter', role: 'progressbar', 'aria-label': 'Progress', 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': String(me.digest) }, el('span', { style: `width: ${me.digest}%` })),
      el('div', { class: 'acts' }, whereSelect(me.kind, (e) => send({ do: 'where', kind: e.target.value || null })), status?.integrations?.nearby?.held && btn('Struggle', () => send({ do: 'squirm' })), tip(btn('Got out', () => send({ do: 'left' }), 'primary'), 'They let you go.'), tip(btn('Got digested', () => send({ do: 'melted' })), 'Nothing is left of you.'), btn('Never happened', () => send({ do: 'not_in' }))))];
  }

  /** Redrawn when someone comes, goes or gets further; the rest only changes its text, so a click always lands. */
  function draw() {
    if (later(draw)) return;
    const v = cfg();
    $('vore-tab').hidden = !v?.enabled;
    if ($('tab-vore').hidden) return;
    if (!v?.enabled) return showTab('integrations');
    const l = live(), inside = l.inside ?? [], on = KINDS.filter((k) => v[k].on);
    const now = JSON.stringify([on, v.digest, pregBook.streaming(), inside.map((p) => [p.id, p.name, p.stage]), (l.ways ?? []).map((w) => w.slider), status?.avatar_id]);
    // Nobody's typing is interrupted, except when a stream starts: names go at once.
    const at = document.activeElement?.closest('input') ?? null, hides = hidden !== pregBook.streaming();
    hidden = pregBook.streaming();
    if (now !== shape && (hides || !$('vore-inside').contains(at))) {
      shape = now;
      $('vore-inside').replaceChildren(...(inside.length ? inside.map(row) : [el('p', { class: 'empty-s' }, 'Nobody.')]));
      $('vore-out').hidden = inside.length < 2;
      $('vore-try').hidden = !inside.length;
      $('vore-eat').replaceChildren(...(on.length ? on.map((k) => btn(NAME[k], () => {
        send({ do: 'eat', kind: k, name: $('vore-name').value.trim() });
        $('vore-name').value = '';
      }, 'primary')) : [btn('Pick a kind', () => { goTo('vore'); showTab('integrations'); })]));
      $('vore-sizes').replaceChildren(...on.map((k) => {
        const slider = (l.ways ?? []).find((w) => w.kind === k)?.slider;
        return el('div', { class: 'size', 'data-kind': k }, el('span', {}, WHERE[k][0].toUpperCase() + WHERE[k].slice(1)),
          el('span', { class: `hint ellipsis${slider || !status?.avatar_id ? '' : ' warn'}`, title: slider ?? '' }, slider ?? (status?.avatar_id ? 'No slider on this avatar' : 'No avatar yet')),
          el('b', {}), el('div', { class: 'meter' }, el('span', {})));
      }));
    }
    $('vore-mine-box').hidden = !v.eaten.on;
    const me = l.me ?? null, mnow = JSON.stringify([me && [me.name, me.kind, me.digest > 0, me.at], pregBook.streaming(), status?.integrations?.nearby?.held]);
    if (mnow !== mshape && (hides || !$('vore-mine').contains(at))) {
      mshape = mnow;
      $('vore-mine').replaceChildren(...mine(me));
    }
    const bar = me && $('vore-mine').querySelector('.meter');
    if (bar) {
      bar.setAttribute('aria-valuenow', String(me.digest));
      bar.firstChild.style.width = `${me.digest}%`;
    }
    const line = me && $('vore-mine').querySelector('.hint');
    if (line) line.textContent = `${me.digest ? 'Digesting' : 'Held'} · ${span(Math.max(0, Date.now() - me.at))}`;
    $('vore-boost').textContent = l.boost ? `You cum ${nums().boost}x as much, ${count(l.boost, 'more time', 'more times')}.` : '';
    $('vore-count').textContent = inside.length ? `${inside.length} now` : '';
    for (const p of inside) {
      const r = $('vore-inside').querySelector(`[data-id="${p.id}"]`);
      if (!r) continue;
      r.querySelector('.hint').textContent = [`${STAGE[p.stage]} in your ${WHERE[p.kind]}`, span(Math.max(0, Date.now() - p.at)), p.struggles && count(p.struggles, 'struggle', 'struggles'), p.viewer && 'from a panel'].filter(Boolean).join(' · ');
      const bar = r.querySelector('.meter');
      bar.hidden = p.stage === 'held';
      bar.setAttribute('aria-valuenow', String(p.pct));
      bar.firstChild.style.width = `${p.pct}%`;
    }
    for (const w of l.ways ?? []) {
      const r = $('vore-sizes').querySelector(`[data-kind="${w.kind}"]`);
      if (!r) continue;
      r.querySelector('b').textContent = `${w.size}%`;
      r.querySelector('.meter span').style.width = `${w.size}%`;
    }
    if (rev !== (l.rev ?? 0)) load();
  }

  async function load() {
    if (busy) return;
    busy = true;
    rev = live().rev ?? 0;
    try { book = await invoke('vore_book'); drawBook(); } catch (err) { showError('vore-error', err); }
    busy = false;
  }

  function drawBook() {
    if (!book) return;
    const t = book.total, tile = (title, n) => el('div', {}, el('span', { class: 'hint' }, title), el('b', {}, n));
    $('vore-sums').replaceChildren(tile('Eaten', num.format(t.eaten)), tile('Let out', num.format(t.out)), tile('Digested', num.format(t.digested)), tile('Struggles', num.format(t.struggles)));
    $('vore-records').textContent = t.eaten ? `Longest ${span(t.longest_ms)} · most at once ${book.most}` : '';
    statsTable('vore-kinds', ['Kind', 'Eaten', 'Let out', 'Digested', 'Longest'],
      KINDS.filter((k) => book.sums[k]?.eaten).map((k) => { const s = book.sums[k]; return [NAME[k], num.format(s.eaten), num.format(s.out), num.format(s.digested), span(s.longest_ms)]; }), 'Nobody yet.');
    const m = book.me_sum;
    $('vore-mine-sum').textContent = m.eaten ? `${count(m.eaten, 'time', 'times')} · digested ${num.format(m.digested)} · longest ${span(m.longest_ms)}` : '';
    const rows = [...book.past.map((p) => [p.at, NAME[p.kind], num.format(p.struggles), p, 'Let out']), ...book.me_past.map((p) => [p.at, p.kind ? `You, in their ${WHERE[p.kind]}` : 'Ate you', '', p, 'You got out'])].sort((a, b) => b[0] - a[0]);
    statsTable('vore-past', ['When', 'Who', 'Kind', 'Time inside', 'Struggles', 'How it ended'],
      rows.map(([at, kind, struggles, p, got]) => [when(at / 1000), who(p.name), kind, span(p.until - p.at), struggles, p.end === 'digested' ? 'Digested' : got]), 'Nobody yet.');
    $('vore-got').textContent = `${book.awards.filter((a) => a.at).length} of ${book.awards.length}`;
    $('vore-awards').replaceChildren(...[...book.awards].sort((a, b) => !!b.at - !!a.at).map((a) => el('div', { class: a.at ? 'got' : '' },
      el('img', { src: `awards/vore_${a.id}.webp`, width: '64', height: '64', alt: '', loading: 'lazy' }),
      el('div', {}, el('b', {}, a.name), el('span', { class: 'hint' }, a.hint), awardStep(a) ?? el('span', { class: 'hint' }, a.at ? when(a.at / 1000) : 'Not yet')))));
  }

  /** The page was opened. */
  function open() {
    shape = mshape = '';
    rev = -1;
    draw();
  }

  function wire() {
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
