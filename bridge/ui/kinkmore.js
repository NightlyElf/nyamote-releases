// More cards of the Kinks: hypnosis, spanking, marks, scent, cum drunk, showing off, slime, wax and the bladder.
// Uses the helpers of kink.js and app.js, which run before anything here is drawn.
'use strict';

const kinkMore = (() => {
  const PARTS = ['trance', 'spank', 'marks', 'scent', 'drunk', 'exposed', 'slime', 'wax', 'bladder'];
  const MAX_SHOWN = 6;
  const MARKS = { lips: 'Lipstick', hickey: 'Hickey', bite: 'Bite' };
  const PLACES = { neck: 'neck', chest: 'chest', thighs: 'thighs', mouth: 'mouth' };
  const URGE = ['Fine', 'You feel it', 'You need to go', 'You really need to go', 'Desperate'];
  const live = () => status?.integrations?.kink?.more ?? {};
  const put = (part, f) => (n, x) => { n.adult.kink.more[part][f] = x; };
  const { btn, send, note, row } = kinkCards.tools;

  const on = (k) => PARTS.filter((p) => k.more?.[p]?.on).length;

  /** The last part of a menu path, and how many more there are. */
  function names(found = []) {
    const short = found[0]?.split('/').pop().replace(/_?Toggle$/, '').replaceAll('_', ' ').trim() || found[0] || '';
    return found.length > 1 ? `${short} +${found.length - 1}` : short;
  }

  /** What shows it on this avatar, and picking another. `looks`: [look, its name]. */
  function shows(key, k, m, looks, { needs = true, ours = true, more = [] } = {}) {
    const found = (look) => m.found?.[look] ?? [];
    const none = avId() && looks.every(([look]) => !found(look).length);
    return [none && needs && note(`Nothing found on this avatar. Pick it under Advanced${ours ? ', or add ours with the Unity package' : ''}.`, true),
      advanced(`kink-${key}-looks`, none && needs, ...more, ...looks.map(([look, name]) =>
        foundRow(name, { key: `look.${look}`, all: k.more.picks?.[look], found: names(found(look)), title: name, fits: (p) => p.kind !== 'int' && p.writable })))];
  }

  const sensors = (there, what) => avId() && !there && note(`This avatar can't feel ${what}. Add it with our Unity package.`, true);
  const whoRows = (part, x, k) => [selectRow('Who can', x.who, kinkCards.tools.WHO, put(part, 'who')),
    x.who === 'collar' && !k.collar.on && note('Turn on Collar first.', true)];

  function tranceCard(k, m) {
    const t = k.more.trance, set = (f) => put('trance', f);
    return card(toggle('Hypnosis', 'You sink into a trance, deeper and deeper.', t.on, set('on')),
      ...(t.on ? [...whoRows('trance', t, k),
        numberRow('Deepest after', t.deep_min, 1, 10, set('deep_min'), 'min'),
        numberRow('Wake up after', t.minutes, 1, 60, set('minutes'), 'min'),
        toggle('In heat', `Heat brings one.${k.heat.on ? '' : ' Needs Heat.'}`, t.heat, set('heat')),
        ...shows('trance', k, m, [['trance', 'Effect']]),
        el('div', { class: 'row keep' }, el('span', { id: 'live-kink-trance', class: 'dim' }, '-'), btn(m.trance ? 'Wake' : 'Start', () => send({ do: 'trance', on: !live().trance }))),
        note('Trigger words can start and end one too.')] : []));
  }

  function spankCard(i, k, m) {
    const s = k.more.spank, set = (f) => put('spank', f);
    return card(toggle('Spanking', 'A fast hand on your butt counts, and leaves it red.', s.on, set('on')),
      ...(s.on ? [sensors(m.slaps, 'slaps'),
        toggle('Arousal', `It turns you on.${i.adult.arousal?.enabled ? '' : ' Needs Z Arousal.'}`, s.arousal, set('arousal')),
        numberRow('Red for', s.fade_min, 1, 60, set('fade_min'), 'min'),
        toggle('Show on panels', 'Viewers see how many today.', s.show, set('show')),
        ...kinkCards.tools.deviceRows(i, s, set, 'spanks'),
        ...shows('spank', k, m, [['red', 'Red skin']], { ours: false, more: [foundRow('Hand', { key: 'slap', all: s.sensor, found: m.slaps, title: 'Sensor that feels a slap', fits: (p) => p.kind !== 'int' })] }),
        row('So far', el('span', { id: 'live-kink-spank' }, '-'))] : []));
  }

  function marksCard(k, m) {
    const s = k.more.marks, set = (f) => put('marks', f);
    return card(toggle('Marks', 'A mouth on your skin leaves something behind.', s.on, set('on')),
      ...(s.on ? [sensors(m.mouth, 'a mouth'),
        toggle('Lipstick', 'After a second.', s.lips, set('lips')),
        toggle('Hickeys', 'After 3 seconds.', s.hickeys, set('hickeys')),
        toggle('Bites', 'After 6 seconds.', s.bites, set('bites')),
        numberRow('Gone after', s.hours, 1, 24, set('hours'), 'hours'),
        toggle('Show on panels', 'Viewers see how many.', s.show, set('show')),
        ...shows('marks', k, m, [['lips', 'Lipstick'], ['hickey', 'Hickeys'], ['bite', 'Bites']]),
        el('div', { class: 'row keep' }, el('span', { id: 'live-kink-marks', class: 'dim' }, '-'), btn('Wash off', () => send({ do: 'clean' })))] : []));
  }

  function scentCard(i, k) {
    const s = k.more.scent, set = (f) => put('scent', f);
    return card(toggle('Scent marking', 'Their musk stays on you. Three times makes you claimed.', s.on, set('on')),
      ...(s.on ? [numberRow('Stays', s.hours, 1, 24, set('hours'), 'hours'),
        toggle('Long hugs', '10 seconds mark you too.', s.hugs, set('hugs')),
        toggle('Show on panels', 'Viewers see it.', s.show, set('show')),
        s.show && toggle('Their name', 'Ask your linked partner first.', s.names, set('names')),
        !i.adult.sps.enabled && note('Finishes inside need SPS stats.', true),
        note('It shows with any musk on your avatar.'),
        el('div', { class: 'row keep' }, el('span', { id: 'live-kink-scent', class: 'dim' }, '-'), btn('Wash off', () => send({ do: 'clean' })))] : []));
  }

  function drunkCard(i, k, m) {
    const s = k.more.drunk, set = (f) => put('drunk', f);
    return card(toggle('Cum drunk', 'Each load inside makes you blush, drool and lose your mind.', s.on, set('on')),
      ...(s.on ? [numberRow('Sober after', s.minutes, 1, 120, set('minutes'), 'min'),
        toggle('Show on panels', 'Viewers see how far gone you are.', s.show, set('show')),
        !i.adult.sps.enabled && note('It needs SPS stats.', true),
        ...shows('drunk', k, m, [['blush', 'Blush'], ['drool', 'Drool'], ['hearts', 'Heart eyes']], { ours: false }),
        row('Now', el('span', { id: 'live-kink-drunk' }, '-'))] : []));
  }

  function exposedCard(i, k) {
    const s = k.more.exposed, set = (f) => put('exposed', f), at = (n) => (x) => x.adult.kink.more.exposed.when[n];
    return card(toggle('Exhibitionism', 'Being seen turns you on.', s.on, set('on')),
      ...(s.on ? [...s.when.flatMap((x, n) => [
        row('Exposed when', pickButton(x.param, 'Pick one', { title: 'Your clothes', auto: 'Nothing', fits: (p) => p.kind === 'bool' }, (v) => saveInteg((c) => { at(n)(c).param = v.slice(0, 128); }))),
        x.param && paramNote(x.param) && note(paramNote(x.param), true),
        el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Is'), el('span', { class: 'num' },
          el('select', { 'aria-label': 'Exposed when it is', onchange: (e) => saveInteg((c) => { at(n)(c).off = e.target.value === 'off'; }) },
            el('option', { value: 'on', ...(x.off ? {} : { selected: '' }) }, 'On'), el('option', { value: 'off', ...(x.off ? { selected: '' } : {}) }, 'Off')),
          btn('Remove', () => saveInteg((c) => { c.adult.kink.more.exposed.when.splice(n, 1); }), 'danger')))]),
        s.when.length < MAX_SHOWN && el('div', { class: 'row' }, el('span', {}), btn(s.when.length ? 'Add more' : 'Add clothes', () => { folds.set('kink-Exhibitionism', true); saveInteg((c) => { c.adult.kink.more.exposed.when.push({ param: '', off: true }); }); })),
        toggle('Viewers', 'More people on your panels, more arousal.', s.viewers, set('viewers')),
        toggle('Someone close', 'Felt by our touch sensors.', s.close, set('close')),
        numberRow('At most', s.most, 10, 90, set('most'), '%'),
        toggle('Show on panels', 'Viewers see that you are exposed.', s.show, set('show')),
        !i.adult.arousal?.enabled && note('Arousal needs Z Arousal.', true),
        note('VRChat doesn\'t say how many people are around you.'),
        row('Now', el('span', { id: 'live-kink-exposed' }, '-'))] : []));
  }

  function slimeCard(k, m) {
    const s = k.more.slime, set = (f) => put('slime', f);
    return card(toggle('Tentacles and slime', 'They creep up on you while someone has you.', s.on, set('on')),
      ...(s.on ? [...whoRows('slime', s, k),
        toggle('Someone inside', '', s.inside, set('inside')),
        toggle('Under a foot', k.steps.on ? '' : 'Needs Footsteps.', s.foot, set('foot')),
        numberRow('All over after', s.secs, 5, 600, set('secs'), 's'),
        ...shows('slime', k, m, [['slime', 'Slime']]),
        el('div', { class: 'row keep' }, el('span', { id: 'live-kink-slime', class: 'dim' }, '-'), el('span', { class: 'num' }, btn('Try it', () => send({ do: 'slime', on: true })), btn('Free me', () => send({ do: 'free' }))))] : []));
  }

  function waxCard(i, k, m) {
    const s = k.more.wax, set = (f) => put('wax', f);
    return card(toggle('Wax', 'Hot wax from a candle sticks to you.', s.on, set('on')),
      ...(s.on ? [sensors(m.drips, 'wax'),
        numberRow('Falls off after', s.minutes, 1, 60, set('minutes'), 'min'),
        ...kinkCards.tools.deviceRows(i, s, set, 'wax'),
        ...shows('wax', k, m, [['wax', 'Wax']], { needs: false }),
        note('Both of you need our Unity package.'),
        el('div', { class: 'row keep' }, el('span', { id: 'live-kink-wax', class: 'dim' }, '-'), btn('Peel off', () => send({ do: 'clean' })))] : []));
  }

  function bladderCard(k, m) {
    const s = k.more.bladder, set = (f) => put('bladder', f);
    return card(toggle('Watersports', 'Your bladder fills up over time.', s.on, set('on')),
      ...(s.on ? [...whoRows('bladder', s, k),
        numberRow('Full after', s.hours, 1, 8, set('hours'), 'hours'),
        toggle('Accidents', 'Too full for a minute, and it goes by itself.', s.accident, set('accident')),
        ...shows('bladder', k, m, [['stream', 'Stream']], { ours: false }),
        el('div', { class: 'row keep' }, el('span', { id: 'live-kink-bladder', class: 'dim' }, '-'), el('span', { class: 'num' }, btn('Drink', () => send({ do: 'drink' })), btn('Let go', () => send({ do: 'go' }))))] : []));
  }

  function draw() {
    const m = live(), set = (id, text) => { const n = $(`live-kink-${id}`); if (n && n.textContent !== text) n.textContent = text; };
    const to = (at) => span(Math.max(0, at - Date.now()));
    set('trance', m.trance ? `${m.trance.pct}% deep, ${to(m.trance.until)} to go` : 'Awake');
    set('spank', `${m.today ?? 0} today, ${num.format(m.spanks ?? 0)} in all${m.red ? `. ${m.red}% red` : ''}`);
    set('marks', (m.marks ?? []).map(([place, what]) => `${MARKS[what]} on your ${PLACES[place]}`).join(', ') || 'None');
    set('scent', m.scented ? `${m.scented >= 3 ? 'Claimed' : `Marked ${count(m.scented, 'time', 'times')}`}${m.scent_by ? ` by ${pregBook.who(m.scent_by)}` : ''}, ${to(m.scent_until)} to go` : 'Nobody\'s');
    set('drunk', m.drunk ? `${m.drunk}%` : 'Sober');
    set('exposed', m.exposed ? 'Exposed' : 'Covered');
    set('slime', m.slime ? `${m.slime}% covered` : 'Free');
    set('wax', m.wax?.length ? `On your ${m.wax.join(', ')}` : 'None');
    set('bladder', m.goes ? 'Peeing' : `${m.bladder ?? 0}% full. ${m.hold ? 'You were told to hold it' : URGE[m.urge ?? 0]}`);
  }

  /** On the home page: the way out is never far. */
  function home() {
    const m = live(), out = [];
    const line = (text, ...right) => out.push(el('div', { class: 'card join' }, el('span', { class: 'grow' }, text), ...right));
    if (m.trance) line('You are in a trance.', btn('Wake', () => send({ do: 'trance', on: false }), 'primary'));
    if (m.slime >= 20) line('Something holds you.', btn('Free me', () => send({ do: 'free' }), 'primary'));
    if (m.hold) line('You were told to hold it.', btn('Let go', () => send({ do: 'go' })));
    return out;
  }

  return {
    on, draw, home,
    seen: () => { const m = live(); return [!!m.trance, m.slime >= 20, m.hold]; },
    shape: (l) => { const m = l.kink?.more ?? {}; return [m.found, m.slaps, m.mouth, m.drips, !!m.trance]; },
    cards: (i, k, m = {}) => ({
      trance: tranceCard(k, m), spank: spankCard(i, k, m), marks: marksCard(k, m), scent: scentCard(i, k), drunk: drunkCard(i, k, m),
      exposed: exposedCard(i, k), slime: slimeCard(k, m), wax: waxCard(i, k, m), bladder: bladderCard(k, m),
    }),
  };
})();
