// Kinks: a card for each part. What viewers see and may do, and what the wearer keeps for themself. Uses the helpers
// of app.js, which runs after this file.
'use strict';

const kinkCards = (() => {
  const PARTS = ['swell', 'milk', 'heat', 'words', 'pet', 'bonds', 'uses', 'collar', 'ask', 'pace', 'care', 'grow', 'steps', 'feet', 'worship'];
  const WHO = [['everyone', 'Everyone'], ['collar', 'Who holds my collar'], ['nobody', 'Nobody, they only see it']];
  const SWELLS = [['belly', 'Belly'], ['breasts', 'Breasts'], ['balls', 'Balls']];
  // The same limits as the bridge.
  const MAX = { words: 12, pet: 12, bonds: 8, name: 24, phrase: 40, set: 3600, buzz: 30, estim: 10, bond: 240 };

  const live = () => status?.integrations?.kink ?? {};
  const btn = (text, onclick, cls = '') => el('button', { class: `small ${cls}`, onclick }, text);
  const send = (cmd) => invoke('kink', { cmd }).catch(showIntegError);
  const note = (text, warn = false) => el('p', { class: `hint foot-note${warn ? ' warn' : ''}` }, text);
  const row = (name, ...right) => el('div', { class: 'row' }, el('span', { class: 'dim' }, name), ...right);
  const put = (part, f) => (n, x) => { n.adult.kink[part][f] = x; };
  const ml = (v) => (v >= 1000 ? `${(v / 1000).toFixed(1)} L` : `${Math.round(v)} ml`);

  function state(i) {
    const k = i.adult.kink;
    if (!k?.enabled) return ['off', 'Off'];
    const n = PARTS.filter((p) => k[p].on).length + kinkMore.on(k), held = live().bonds?.length ?? 0;
    if (!n) return ['warn', 'Pick what you like'];
    return ['ok', held ? `${plural(held, 'thing', 'things')} locked on you` : plural(n, 'thing on', 'things on')];
  }

  /** What changes the cards, not only their numbers. */
  const shape = (l) => [avId(), (l.kink?.swell ?? []).map((s) => s.slider), l.kink?.marks_on, l.kink?.heat, l.kink?.unknown, l.kink?.finds, l.kink?.learning, l.kink?.learned, l.kink?.leak_milk, l.kink?.milked, l.kink?.leak_heat, l.kink?.milk_with, !!l.kink?.calm?.care, l.kink?.feet?.found, !!l.kink?.feet?.worship, (l.kink?.bonds ?? []).map((b) => b.id), l.patterns?.saved, l.speech?.pack?.is, kinkMore.shape(l)];

  /** One entry of a list, folded to its name. */
  function entry(key, name, ...rows) {
    const box = el('details', { class: 'adv' }, el('summary', { onclick: () => folds.set(key, !box.open) }, name), ...rows.filter(Boolean));
    box.open = folds.get(key) ?? false;
    return box;
  }

  /** A parameter, and what it is set to. `at` finds the settings object in a copy of all settings. */
  function setRows(set, at, title, f = 'param') {
    const kind = avatarParams.find((p) => p.name === set[f])?.kind, bad = paramNote(set[f]);
    const pick = pickButton(set[f], 'Nothing', { title, auto: 'Nothing', fits: (p) => p.writable }, (v) => saveInteg((n) => {
      const x = at(n);
      x[f] = v.slice(0, 128);
      x.value = 1;
    }));
    return [
      row('Sets', pick),
      bad && note(bad, true),
      set[f] && kind === 'float' && numberRow('To', Math.round(set.value * 100), 0, 100, (n, v) => { at(n).value = v / 100; }, '%'),
      set[f] && kind === 'int' && numberRow('To', Math.round(set.value), 0, 255, (n, v) => { at(n).value = v; }),
      set[f] && kind === 'bool' && selectRow('To', set.value > 0.5 ? '1' : '0', [['1', 'On'], ['0', 'Off']], (n, v) => { at(n).value = Number(v); }),
    ];
  }

  /** "Add" and "Remove" for a list. The keys of the folds are places in the list, so they close when it gets shorter. */
  const adder = (part, text, make) => el('div', { class: 'row' }, el('span', {}), btn(text, () => {
    folds.set(`kink-${part}-${integ.adult.kink[part].list.length}`, true);
    saveInteg((n) => { n.adult.kink[part].list.push(make(n.adult.kink[part].list)); });
  }));
  const remover = (part, at) => el('div', { class: 'row' }, el('span', {}), btn('Remove', () => {
    for (const key of [...folds.keys()]) if (key.startsWith(`kink-${part}-`)) folds.delete(key);
    saveInteg((n) => { n.adult.kink[part].list.splice(at, 1); });
  }, 'danger'));
  const nextId = (list) => Math.max(0, ...list.map((x) => x.id)) + 1;

  function swellCard(k, l) {
    const s = k.swell, set = (f) => put('swell', f);
    const sliders = Object.fromEntries((l.swell ?? []).map((x) => [x.part, x.slider]));
    const none = avId() && SWELLS.filter(([p]) => s[p] && !sliders[p]).map(([, name]) => name.toLowerCase());
    return card(toggle('Inflation', 'You swell up, then slowly go down.', s.on, set('on')),
      s.on && selectRow(['Who can', 'Pump you up.'], s.who, WHO, set('who')),
      ...(s.on ? SWELLS.map(([p, name]) => toggle(name, '', s[p], set(p))) : []),
      s.on && none?.length > 0 && el('div', { class: 'row' }, el('span', { class: 'hint warn' }, `No slider for: ${none.join(', ')}.`), btn('Open Body', () => showTab('body'))),
      s.on && numberRow(['Each pump', 'How much you grow.'], s.step, 1, 50, set('step'), '%'),
      s.on && numberRow(['Biggest', 'You stop growing there.'], s.max, 10, 100, set('max'), '%'),
      s.on && numberRow(['Deflates in', 'From full back to normal.'], s.drain_min, 1, 720, set('drain_min'), 'min'),
      s.on && toggle('Being filled', 'When someone finishes inside you.', s.filled, set('filled')),
      s.on && toggle('Toys', 'While viewers run your toy.', s.toys, set('toys')),
      s.on && row('Now', el('span', { id: 'live-kink-swell', class: 'ellipsis' }, '-')),
      s.on && el('div', { class: 'row wrap' }, ...SWELLS.filter(([p]) => s[p]).map(([p, name]) => btn(`Pump ${name.toLowerCase()}`, () => send({ do: 'swell', part: p }))), btn('Deflate', () => send({ do: 'deflate' }))));
  }

  /** Thicc Water drips now and then: the switch, and which toggle. */
  function leakRows(part, x, found, hint) {
    const set = (f) => put(part, f);
    return [toggle('Leaking', hint, x.leak, set('leak')),
      x.leak && advanced(`kink-${part}-leak`, avId() && !found, foundRow('Drips', { key: `${part}_leak`, all: x.leak_param, found, title: 'What drips', fits: (p) => p.writable && p.kind === 'bool' }))];
  }

  function milkCard(k, l) {
    const m = k.milk, set = (f) => put('milk', f);
    return card(toggle('Milk', 'Builds up until someone milks you.', m.on, set('on')),
      m.on && selectRow(['Who can', 'Milk you.'], m.who, WHO, set('who')),
      m.on && numberRow(['Full after', 'Starting from empty.'], m.fill_h, 1, 72, set('fill_h'), 'hours'),
      m.on && numberRow(['You hold', 'When you are full.'], m.full_ml, 50, 10000, set('full_ml'), 'ml'),
      m.on && toggle('Breasts grow', 'As you fill up.', m.grow, set('grow')),
      m.on && m.grow && numberRow(['Biggest', 'Your breasts when full.'], m.max, 10, 100, set('max'), '%'),
      m.on && toggle('Pregnancy boost', 'Fills twice as fast while pregnant.', m.pregnant, set('pregnant')),
      ...(m.on ? leakRows('milk', m, l.leak_milk, 'When you\'re almost full, on avatars that can drip.') : []),
      m.on && advanced('kink-milk', false, foundRow('Milked by', { key: 'milked', all: m.sensor, found: l.milked, title: 'Sensor that feels a hand at your breasts', fits: (p) => p.kind !== 'int' })),
      m.on && l.milk_with?.length > 0 && row('Works with', el('span', {}, l.milk_with.join(', '))),
      m.on && row('Now', el('span', { id: 'live-kink-milk' }, '-')),
      m.on && el('div', { class: 'row wrap' }, btn('Milk myself', () => send({ do: 'milk' }))));
  }

  function heatCard(i, k, l) {
    const h = k.heat, set = (f) => put('heat', f);
    return card(toggle('Heat and rut', 'A few days where you can\'t get enough.', h.on, set('on')),
      h.on && selectRow(['Type', 'What you go into.'], h.rut ? 'rut' : 'heat', [['heat', 'Heat'], ['rut', 'Rut']], (n, v) => { n.adult.kink.heat.rut = v === 'rut'; }),
      h.on && selectRow('It starts', h.when, [['hand', 'When I say'], ['every', 'By itself'], ['cycle', 'With my cycle']], set('when')),
      h.on && h.when === 'cycle' && !i.adult.pregnancy.enabled && openRow('pregnancy', false, 'Pregnancy'),
      h.on && h.when !== 'cycle' && numberRow(['Lasts', 'How long it goes on.'], h.days, 1, 14, set('days'), 'days'),
      h.on && h.when === 'every' && numberRow(['Every', 'How often it comes back.'], h.every, 2, 120, set('every'), 'days'),
      h.on && toggle('Finish bigger', `You recover ${nums().heat_rest}x as fast too.${spsCock(i) ? '' : ' Needs SPS stats and a cock on the Body page.'}`, h.more, set('more')),
      h.on && toggle('Arousal climbs', `By itself, up to half.${i.adult.arousal?.enabled ? '' : ' Needs Z Arousal.'}`, h.arousal, set('arousal')),
      ...(h.on ? leakRows('heat', h, l.leak_heat, 'Uses Thicc Water.') : []),
      h.on && toggle('Show on panels', 'Viewers see that you are in it.', h.show, set('show')),
      h.on && el('div', { class: 'row' }, el('span', { id: 'live-kink-heat', class: 'dim' }, '-'),
        h.when !== 'cycle' && btn(l.heat ? 'End it' : 'Start now', () => send({ do: 'heat', on: !l.heat }))));
  }

  const DOES = [['stop', 'Safeword: stop everything'], ['free', 'Take off what is locked on'], ['set', 'Change my avatar'], ['buzz', 'Buzz my toys'], ['break', 'Break in my stream'], ['care', 'Start aftercare'], ['trance', 'Put me in a trance'], ['wake', 'Wake me up']];
  function wordsCard(i, k, l) {
    const w = k.words;
    const at = (n) => (x) => x.adult.kink.words.list[n];
    return card(toggle('Trigger words', 'Say a phrase and something happens.', w.on, put('words', 'on')),
      w.on && !i.speech.enabled && openRow('speech', false, 'Speech recognition'),
      w.on && i.speech.enabled && row('Status', el('span', { id: 'live-kink-ear', class: 'ellipsis' }, '-')),
      w.on && i.speech.enabled && row('Last heard', el('span', { id: 'live-kink-heard', class: 'ellipsis' }, '-')),
      w.on && l.unknown?.length > 0 && note(`This language pack doesn't know: ${l.unknown.join(', ')}`, true),
      ...(w.on ? w.list.map((x, n) => entry(`kink-words-${n}`, `${x.phrase ? `"${x.phrase}"` : 'New word'} · ${DOES.find(([d]) => d === x.does)?.[1] ?? ''}`,
        textRow('You say', x.phrase, (s, v) => { at(n)(s).phrase = v; }, { maxlength: String(MAX.phrase), placeholder: 'Two or more words work best' }),
        selectRow('What happens', x.does, DOES, (s, v) => { at(n)(s).does = v; }),
        ...(x.does === 'set' ? [...setRows(x.set, (s) => at(n)(s).set, 'What the word changes'),
          numberRow('For', x.set.secs, 0, MAX.set, (s, v) => { at(n)(s).set.secs = v; }, 's'),
          note('0: until you say it again.')] : []),
        x.does === 'buzz' && numberRow('Strength', x.power, 1, 100, (s, v) => { at(n)(s).power = v; }, '%'),
        x.does === 'buzz' && numberRow('For', x.secs, 1, MAX.buzz, (s, v) => { at(n)(s).secs = v; }, 's'),
        x.does === 'buzz' && note('Of your toy\'s own maximum, and only while you share.'),
        x.phrase.trim() && i.speech.enabled && row('Not understood?', btn('Teach it', () => goTeach({ what: 'word', phrase: x.phrase }))),
        ['trance', 'wake'].includes(x.does) && !k.more.trance.on && note('Turn on Hypnosis first.', true),
        remover('words', n))) : []),
      w.on && w.list.length < MAX.words && adder('words', 'Add a word', (list) => ({ phrase: '', does: list.length ? 'set' : 'stop', set: { param: '', value: 1, secs: 30 }, power: 40, secs: 5 })),
      w.on && note('Only your own microphone counts. The sound is never saved or sent.'));
  }

  function petCard(i, k) {
    const p = k.pet, set = (f) => put('pet', f);
    const at = (n) => (x) => x.adult.kink.pet.list[n];
    return card(toggle('Pet play', 'Commands, and treats for a good pet.', p.on, set('on')),
      p.on && selectRow(['Who can', 'Give you commands.'], p.who, WHO, set('who')),
      p.on && textRow(['Pet name', 'What they call you.'], p.name, set('name'), { maxlength: String(MAX.name), placeholder: 'None' }),
      p.on && toggle('Headpat treats', `From other avatars.${i.counters.headpat.enabled ? '' : ' Needs the headpat counter.'}`, p.pats, set('pats')),
      ...(p.on ? p.list.map((c, n) => entry(`kink-pet-${n}`, c.name || 'New command',
        textRow('Command', c.name, (s, v) => { at(n)(s).name = v; }, { maxlength: String(MAX.name) }),
        ...setRows(c.set, (s) => at(n)(s).set, 'What the command changes'),
        c.set.param && numberRow('For', c.set.secs, 0, MAX.set, (s, v) => { at(n)(s).set.secs = v; }, 's'),
        note(c.set.param ? '0: until the next command.' : 'Nothing set: you hear the command and do it yourself.'),
        remover('pet', n))) : []),
      p.on && p.list.length < MAX.pet && adder('pet', 'Add a command', (list) => ({ id: nextId(list), name: '', set: { param: '', value: 1, secs: 30 } })),
      p.on && row('So far', el('span', { id: 'live-kink-pet' }, '-')));
  }

  /** Something new for the list, with a name of its own. */
  const addBond = (name, param, value = 1, more = []) => {
    folds.set(`kink-bonds-${integ.adult.kink.bonds.list.length}`, true);
    return saveInteg((n) => { const list = n.adult.kink.bonds.list; list.push({ id: nextId(list), name, param, value, max_min: 15, more }); });
  };

  /** What the avatar has, and watching what the wearer's own menu does for all other systems. */
  function findRows(l) {
    const got = l.learned ?? [];
    const found = (l.finds ?? []).map((f) => el('div', { class: 'row' }, el('span', {}, f.name, el('span', { class: 'hint any' }, f.more.length ? `${f.param} ${f.value}` : f.param)), btn('Add', () => addBond(f.name, f.param, f.value, f.more))));
    if (!l.learning) return [...found, el('div', { class: 'row' }, el('span', {}, 'Not in the list?', el('span', { class: 'hint' }, 'Put it on in your menu, and Nyamote remembers how.')), btn('Learn it', () => send({ do: 'learn', on: true })))];
    return [...found, el('div', { class: 'row' }, el('span', {}, 'Put it on in your avatar\'s menu now', el('span', { class: 'hint any' }, got.length ? `Changed: ${got.map((g) => g.param).join(', ')}` : 'Nothing changed yet. Take it off first if it\'s on.')),
      btn('Cancel', () => send({ do: 'learn', on: false })),
      got.length > 0 && btn('Add it', async () => { const [a, ...more] = got; await addBond('', a.param, a.value, more); send({ do: 'learn', on: false }); }, 'primary'))];
  }

  function bondsCard(i, k, l) {
    const b = k.bonds, on = new Map((l.bonds ?? []).map((x) => [x.id, x]));
    const at = (n) => (x) => x.adult.kink.bonds.list[n];
    return card(toggle('Bondage', 'Viewers lock your cuffs, gag or blindfold for a while.', b.on, put('bonds', 'on')),
      b.on && selectRow(['Who can', 'Lock you.'], b.who, WHO, put('bonds', 'who')),
      ...(b.on ? [...on.values()].map((x) => el('div', { class: 'row keep' }, el('span', {}, x.name, el('span', { class: 'hint', id: `live-kink-bond-${x.id}` }, '')), btn('Free', () => send({ do: 'free', id: x.id }), 'primary'))) : []),
      ...(b.on ? b.list.map((x, n) => entry(`kink-bonds-${n}`, x.name || 'New one',
        textRow('Name', x.name, (s, v) => { at(n)(s).name = v; }, { maxlength: String(MAX.name), placeholder: 'Cuffs' }),
        ...setRows(x, at(n), 'What puts it on'),
        x.more?.length > 0 && row('And', el('span', { class: 'ellipsis' }, x.more.map((m) => m.param).join(', ')), btn('Remove', () => saveInteg((s) => { at(n)(s).more = []; }))),
        numberRow(['At most', 'The longest you can be locked.'], x.max_min, 1, MAX.bond, (s, v) => { at(n)(s).max_min = v; }, 'min'),
        remover('bonds', n))) : []),
      ...(b.on && b.list.length < MAX.bonds ? findRows(l) : []),
      b.on && b.list.length < MAX.bonds && adder('bonds', 'Add one', (list) => ({ id: nextId(list), name: '', param: '', value: 1, max_min: 15, more: [] })),
      b.on && (i.adult.chaster.enabled || i.adult.emlalock.enabled || b.real) && realRow(b),
      b.on && note('Free yourself here, in your avatar\'s menu or with a word. Then it stays off for 10 minutes.'),
      b.on && note('It runs out by itself, also when they left. Safety mode frees you at once.'));
  }

  /** Time on the real lock: one clear yes first. */
  function realRow(b) {
    const input = el('input', { type: 'checkbox', onchange: async (e) => {
      const on = e.target.checked;
      if (on && !await ask('Getting free in game does not open your real lock. Its daily limit holds.', { title: 'Add time to your real lock?', ok: 'Turn on', danger: true })) return renderInteg();
      await saveInteg((n) => { n.adult.kink.bonds.real = on; });
    } });
    input.checked = b.real;
    return el('label', { class: 'row switch' }, el('span', {}, 'My real lock too', el('span', { class: 'hint' }, 'Locking you in game adds the same time to it.')), input, el('span', { class: 'knob' }));
  }

  /** What is felt outside of VRChat, and what the wearer's own body does. */
  function realCard(i, k) {
    const f = k.feel, p = k.pulse, v = i.vest;
    return card(el('div', { class: 'row head' }, 'Feel it for real'),
      toggle('Toys', 'Pumps, milking, treats and commands each feel different.', f.on, put('feel', 'on')),
      f.on && numberRow('Strength', f.power, 1, 100, put('feel', 'power'), '%'),
      f.on && note('Of your toy\'s own maximum. Air and suction toys squeeze as you swell or get milked.'),
      openRow('vest', v.enabled, 'Haptic vest', 'You can feel it on a haptic vest too.'),
      toggle('Pulse boost', 'A fast heart fills milk faster and raises arousal more.', p.on, put('pulse', 'on')),
      p.on && numberRow(['Resting pulse', 'Your heart rate when you sit still.'], p.rest, 40, 120, put('pulse', 'rest'), 'bpm'),
      p.on && !i.heart_rate.enabled && openRow('heart_rate', false, 'Heart Rate'));
  }

  function usesCard(k, l) {
    const u = k.uses, set = (f) => put('uses', f), marks = l.marks_on ?? [];
    const found = marks.length > 1 ? `${marks[0]} and ${marks.length - 1} more` : marks[0];
    return card(toggle('Use counter', 'Tally marks and body writing fill up as you get used.', u.on, set('on')),
      u.on && selectRow('Counts when', u.count, [['came', 'Someone finishes inside'], ['visit', 'Someone was inside']], set('count')),
      u.on && toggle('Daily wash', 'It starts at zero again every day.', u.daily, set('daily')),
      u.on && toggle('Show on panels', 'Viewers see the number.', u.show, set('show')),
      u.on && row('So far', el('span', { id: 'live-kink-uses', class: 'ellipsis' }, '-')),
      u.on && el('div', { class: 'row wrap' }, btn('One more', () => send({ do: 'use' })), btn('Wash off', () => send({ do: 'wash' }))),
      u.on && avId() && !marks.length && note('No marks found on this avatar. It still counts.'),
      u.on && advanced('kink-uses', avId() && !marks.length,
        foundRow('Marks', { key: 'marks', all: u.param, found, title: 'Marks on your avatar', fits: (p) => p.writable }),
        numberRow(['Slider max', 'The number that fills the slider.'], u.full, 1, 1000, set('full')),
        note('For numbered toggles, pick the first one.')));
  }

  /** The shockers viewers may see, and the one that was picked. */
  function shockerList(i, picked) {
    const list = [['', 'None'], ...Object.entries(i.adult.openshock.enabled ? i.adult.openshock.shockers : {}).filter(([, s]) => s.exposed).map(([id, s]) => [id, s.name || id]),
      ...Object.entries(i.adult.pishock.enabled ? i.adult.pishock.shockers : {}).filter(([, s]) => s.caps.exposed).map(([id, s]) => [id, s.caps.name || `PiShock ${id}`])];
    return picked && !list.some(([id]) => id === picked) ? [...list, [picked, 'Not shown on panels']] : list;
  }

  function collarCard(i, k, live) {
    const c = k.collar;
    const deal = (f, title, punish) => {
      const d = c[f], set = (key) => (n, v) => { n.adult.kink.collar[f][key] = v; };
      const list = shockerList(i, d.shocker);
      const saved = status?.integrations?.patterns?.saved ?? [], known = !d.pattern || saved.some(([id]) => id === d.pattern);
      return [el('div', { class: 'row head' }, title, btn('Try it', () => send({ do: 'try', punish }))),
        numberRow(['Toys', 'How strong they buzz.'], d.buzz, 0, 100, set('buzz'), '%'),
        d.buzz > 0 && (saved.length > 0 || !known) && selectRow('Pattern', String(d.pattern), [['0', 'Steady'], ...(known ? [] : [[String(d.pattern), 'Not found']]), ...saved.map(([id, name]) => [String(id), name])], (n, v) => set('pattern')(n, Number(v))),
        d.buzz > 0 && numberRow('For', d.buzz_s, 1, MAX.buzz, set('buzz_s'), 's'),
        list.length > 1 && selectRow('Shocker', d.shocker, list, set('shocker')),
        d.shocker && selectRow('It does', d.act, [['vibrate', 'Vibrate'], ['beep', 'Beep'], ['shock', 'Shock']], set('act')),
        d.shocker && d.act !== 'beep' && numberRow('Strength', d.power, 1, 100, set('power'), '%'),
        d.shocker && numberRow('Length', d.ms, 300, 15000, set('ms'), 'ms'),
        (i.adult.coyote.enabled || d.estim > 0) && numberRow(['Coyote', 'How strong the pulses are.'], d.estim, 0, 100, set('estim'), '%'),
        d.estim > 0 && numberRow('For', d.estim_s, 1, MAX.estim, set('estim_s'), 's'),
        (i.adult.chaster.enabled || i.adult.emlalock.enabled) && numberRow(['Lock time', 'Added to your timed lock. Below 0 takes time off.'], d.lock_min, -1440, 1440, set('lock_min'), 'min')];
    };
    return card(toggle('Collar', 'One friend rewards and punishes you.', c.on, put('collar', 'on')),
      c.on && el('div', { class: 'row' }, el('span', { class: 'hint' }, 'You give it to a friend on the website, under Friends.')),
      ...(c.on ? [...deal('reward', 'Reward', false), ...deal('punish', 'Punishment', true)] : []),
      c.on && note('Never above the limits of your toys, shockers, e-stim and locks.'));
  }

  /** Asking first. The answer comes from the website; the punishment is the one of the collar. */
  function askCard(i, k) {
    const a = k.ask, set = (f) => put('ask', f);
    return card(toggle('Ask first', 'You ask before you finish, and they decide.', a.on, set('on')),
      a.on && selectRow('Who answers', a.who, WHO.slice(0, 2), set('who')),
      a.on && textRow(['You say', 'Or press Ask here.'], a.phrase, set('phrase'), { maxlength: String(MAX.phrase), placeholder: 'Only the button' }),
      a.on && a.phrase.trim() && !i.speech.enabled && openRow('speech', false, 'Speech recognition'),
      a.on && numberRow(['Not yet', 'What is left of your toys.'], a.slow, 0, 100, set('slow'), '%'),
      a.on && numberRow('For', a.slow_min, 1, 60, set('slow_min'), 'min'),
      a.on && numberRow(['Denied', 'Your toys stop this long.'], a.deny_min, 1, 60, set('deny_min'), 'min'),
      a.on && punishRow(a, k.collar.punish),
      a.on && el('div', { class: 'row' }, el('span', { id: 'live-kink-ask', class: 'dim' }, '-'),
        el('span', { class: 'num' }, btn('Ask', () => send({ do: 'ask' })), btn('I came', () => send({ do: 'came' })))));
  }

  /** The punishment can be a shocker, so there is one clear yes first. */
  function punishRow(a, deal) {
    const input = el('input', { type: 'checkbox', onchange: async (e) => {
      const on = e.target.checked;
      if (on && !await ask('It also counts when you didn\'t ask at all. Your own limits still hold.', { title: 'Punish finishing without a yes?', ok: 'Turn on', danger: true })) return renderInteg();
      await saveInteg((n) => { n.adult.kink.ask.punish = on; });
    } });
    input.checked = a.punish;
    const none = !deal.shocker && !deal.buzz && !deal.estim && !deal.lock_min;
    return el('label', { class: 'row switch' }, el('span', {}, 'Punish me without a yes', el('span', { class: `hint${a.punish && none ? ' warn' : ''}` }, none ? 'Set the punishment under Collar first.' : 'The punishment you set under Collar.')), input, el('span', { class: 'knob' }));
  }

  function paceCard(i, k) {
    const p = k.pace, set = (f) => put('pace', f);
    return card(toggle('Pulse edging', 'Toys ease off when your heart races, then build up again.', p.on, set('on')),
      p.on && numberRow(['Too fast', 'They ease off from here.'], p.line, 80, 200, set('line'), 'bpm'),
      p.on && numberRow(['Down to', 'What is left of your toys.'], p.low, 0, 90, set('low'), '%'),
      p.on && !i.heart_rate.enabled && openRow('heart_rate', false, 'Heart Rate'),
      p.on && row('Toys now', el('span', { id: 'live-kink-pace' }, '-')));
  }

  function careCard(k, l) {
    const c = k.care, set = (f) => put('care', f), now = l.calm?.care;
    return card(toggle('Aftercare', 'Toys fade out slowly, and nothing can start for a while.', c.on, set('on')),
      c.on && numberRow('Lasts', c.minutes, 1, 60, set('minutes'), 'min'),
      c.on && toggle('After I finish', 'It starts by itself.', c.after, set('after')),
      c.on && el('div', { class: 'row' }, el('span', { id: 'live-kink-care', class: 'dim' }, '-'), btn(now ? 'End it' : 'Start', () => send({ do: 'care', on: !now }))));
  }

  /** A switch with one clear yes first. */
  function askedRow(name, hint, on, title, text, save) {
    const input = el('input', { type: 'checkbox', onchange: async (e) => {
      const to = e.target.checked;
      if (to && !await ask(text, { title, ok: 'Turn on', danger: true })) return renderInteg();
      await saveInteg((n) => save(n, to));
    } });
    input.checked = on;
    return el('label', { class: 'row switch' }, el('span', {}, name, hint && el('span', { class: 'hint' }, hint)), input, el('span', { class: 'knob' }));
  }
  const ANYONE = 'Anyone near you can set this off. Your own limits still hold.';
  const PANEL = 'Whoever you let touch your feet on a panel can do it. Your own limits still hold.';
  const needsFeet = (l) => avId() && !l.feet?.found && note('This avatar has no foot sensors. Add Feet with our Unity package.', true);

  /** What a touch in the game may move. `what` does it: footsteps, spanks or wax. */
  function deviceRows(i, s, set, what) {
    const list = shockerList(i, s.shocker), device = (name, f, title) => askedRow(name, '', s[f], title, ANYONE, set(f));
    return [toggle('Vest', i.vest.enabled ? '' : 'Needs Haptic vest.', s.vest, set('vest')),
      device('Toys', 'toys', `Let ${what} run your toys?`),
      s.toys && numberRow('Strength', s.toys_power, 1, 100, set('toys_power'), '%'),
      (i.adult.coyote.enabled || s.estim) && device('Coyote', 'estim', `Let ${what} run your Coyote?`),
      s.estim && numberRow('Strength', s.estim_power, 1, 100, set('estim_power'), '%'),
      (list.length > 1 || s.shock) && device('Shocker', 'shock', `Let ${what} set off your shocker?`),
      s.shock && selectRow('Which', s.shocker, list, set('shocker')),
      s.shock && selectRow('It does', s.act, [['vibrate', 'Vibrate'], ['beep', 'Beep'], ['shock', 'Shock']], set('act')),
      s.shock && s.act !== 'beep' && numberRow('Strength', s.power, 1, 100, set('power'), '%'),
      s.shock && numberRow('Length', s.ms, 300, 15000, set('ms'), 'ms'),
      s.shock && note('Once in 10 seconds and 20 times an hour at most, with footsteps, spanks and wax together.'),
      (s.toys || s.estim || s.shock) && note('Toys, Coyote and shocker only work while you share.')];
  }

  function stepsCard(i, k, l) {
    const s = k.steps, set = (f) => put('steps', f);
    return card(toggle('Footsteps', 'Feel people walk near you and stand on you.', s.on, set('on')),
      s.on && needsFeet(l),
      s.on && toggle('Only bigger people', 'Giants need our Unity package too.', s.bigger, set('bigger')),
      s.on && toggle('Stomps', 'A foot on you counts, and can trap you.', s.stomps, set('stomps')),
      s.on && toggle('Show on panels', 'Viewers see when you are under a foot.', s.show, set('show')),
      ...(s.on ? deviceRows(i, s, set, 'footsteps') : []),
      s.on && row('Now', el('span', { id: 'live-kink-steps' }, '-')));
  }

  function feetCard(i, k, l) {
    const f = k.feet, set = (x) => put('feet', x);
    return card(toggle('Foot play', 'Foot rubs, kisses and footjobs.', f.on, set('on')),
      f.on && needsFeet(l),
      f.on && toggle('Arousal', `They turn you on.${i.adult.arousal?.enabled ? '' : ' Needs Z Arousal.'}`, f.arousal, set('arousal')),
      f.on && askedRow('Toys', '', f.toys, 'Let foot play run your toys?', ANYONE, set('toys')),
      f.on && f.toys && numberRow('Strength', f.power, 1, 100, set('power'), '%'),
      f.on && f.toys && note('Only while you share.'),
      f.on && toggle('Tickling', 'Quick touches fill it up until you laugh.', f.tickle, set('tickle')),
      f.on && f.tickle && entry('kink-feet-laugh', 'Laugh', ...setRows(f.laugh, (n) => n.adult.kink.feet.laugh, 'What laughing changes'),
        f.laugh.param && numberRow('For', f.laugh.secs, 1, 30, (n, v) => { n.adult.kink.feet.laugh.secs = v; }, 's')),
      f.on && toggle('On panels', 'Viewers touch a picture of your soles.', f.panel, set('panel')),
      ...(f.on && f.panel ? [
        selectRow('Who can', f.touch === 'nobody' ? 'collar' : f.touch, WHO.slice(0, 2), set('touch')),
        f.touch !== 'everyone' && !k.collar.on && note('Turn on Collar first.', true),
        askedRow('Panel toys', '', f.panel_toys, 'Let viewers run your toys?', PANEL, set('panel_toys')),
        f.panel_toys && numberRow('Strength', f.panel_power, 1, 100, set('panel_power'), '%'),
        (i.adult.coyote.enabled || f.panel_estim) && askedRow('Panel Coyote', '', f.panel_estim, 'Let viewers run your Coyote?', PANEL, set('panel_estim')),
        f.panel_estim && numberRow('Strength', f.panel_estim_power, 1, 100, set('panel_estim_power'), '%'),
        entry('kink-feet-react', 'Reaction', ...setRows(f.react, (n) => n.adult.kink.feet.react, 'What a touch changes'))] : []),
      f.on && row('Now', el('span', { id: 'live-kink-feet' }, '-')));
  }

  function worshipCard(k, l) {
    const w = k.worship, set = (f) => put('worship', f), now = l.feet?.worship;
    return card(toggle('Foot worship', 'Your holder sends you to someone\'s feet for a while.', w.on, set('on')),
      w.on && !k.collar.on && note('Turn on Collar first.', true),
      w.on && needsFeet(l),
      w.on && numberRow(['At most', 'The longest they can ask for.'], w.max_min, 1, 30, set('max_min'), 'min'),
      w.on && askedRow('By itself', 'Your reward from 50% done, the punishment below.', w.auto, 'Reward or punish by itself?', 'What you set under Collar comes at the end without your holder.', set('auto')),
      w.on && el('div', { class: 'row' }, el('span', { id: 'live-kink-worship', class: 'dim' }, '-'), now && btn('End it', () => send({ do: 'end_worship' }))),
      w.on && note('It counts your hands and mouth at anyone\'s feet. VRChat can\'t tell whose.'));
  }

  /** What makes the wearer grow. How much a step is, and how far, is the Height integration's. */
  function growCard(i, k) {
    const g = k.grow, set = (f) => put('grow', f), steps = [['0', 'Off'], ...[1, 2, 3, 5, 10].map((n) => [String(n), plural(n, 'step', 'steps')])];
    const row_ = (label, f) => selectRow(label, String(g[f]), steps.some(([n]) => n === String(g[f])) ? steps : [...steps, [String(g[f]), plural(g[f], 'step', 'steps')]], (n, v) => set(f)(n, Number(v)));
    return card(toggle('Growing', 'What you do makes you bigger, and later you shrink back.', g.on, set('on')),
      g.on && openRow('height', i.height.enabled, 'Height', 'Turn on Height, or nothing grows.'),
      g.on && row_('You finish', 'came'),
      g.on && row_(['Eating', `Someone goes in, or is digested.${i.adult.vore.enabled ? '' : ' Needs Vore.'}`], 'eat'),
      g.on && row_(['Headpats', `Every 10.${i.counters.headpat.enabled ? '' : ' Needs the headpat counter.'}`], 'pats'),
      g.on && row_(['Fast pulse', i.heart_rate.enabled ? '' : 'Needs Heart Rate.'].filter(Boolean), 'pulse'),
      g.on && g.pulse > 0 && numberRow('From', g.pulse_at, 80, 200, set('pulse_at'), 'bpm'),
      g.on && row_(['Being worshipped', `Every minute.${k.feet.on ? '' : ' Needs Foot play.'}`], 'worship'),
      g.on && row_(['Stomping', `You stand on someone.${k.steps.on ? '' : ' Needs Footsteps.'}`], 'stomp'),
      g.on && askedRow('Toys', `They follow each growth spurt.${i.height.spurts > 1 ? '' : ' Turn those on in Height.'}`, g.toys, 'Let growing run your toys?', 'Never from headpats. Your own limits still hold.', set('toys')),
      g.on && g.toys && numberRow('Strength', g.power, 1, 100, set('power'), '%'));
  }

  function cards(i, l) {
    const k = i.adult.kink, now = l.kink ?? {};
    const main = card(toggle('Kinks', 'Pick what you like. Everything starts off.', k.enabled, (n, v) => { n.adult.kink.enabled = v; }),
      k.enabled && row('Last', el('span', { id: 'live-kink-last' }, '-')),
      k.enabled && note('Viewers need the Kinks switch on your panel.'));
    if (!k.enabled) return [main];
    const m = kinkMore.cards(i, k, now.more), group = (name) => el('h3', { class: 'group flat' }, name);
    return [main,
      group('Control'), collarCard(i, k, now), askCard(i, k), paceCard(i, k), careCard(k, now), bondsCard(i, k, now), petCard(i, k), m.trance, wordsCard(i, k, now),
      group('Body'), swellCard(k, now), milkCard(k, now), heatCard(i, k, now), usesCard(k, now), m.drunk, m.scent, m.exposed, m.slime, m.bladder,
      group('Touch'), m.spank, m.marks, m.wax, realCard(i, k),
      group('Feet and size'), growCard(i, k), stepsCard(i, k, now), feetCard(i, k, now), worshipCard(k, now),
      card(el('div', { class: 'row' }, el('span', { class: 'dim' }, 'All numbers'), btn('Reset', async () => {
        if (await ask('Marks, spanks, treats, commands and how often you were milked go back to zero.', { title: 'Reset your kink numbers?', ok: 'Reset', danger: true })) send({ do: 'reset' });
      }, 'danger')))];
  }

  function ear(l, speech) {
    if (!anyPack(speech)) return 'Needs the language pack';
    const text = { loading: 'Starting', no_vrchat: 'VRChat isn\'t running', listening: 'Listening', failed: l.ear?.why };
    return text[l.ear?.is] ?? 'Not listening';
  }

  /** The numbers, once a second. */
  function draw(all) {
    const l = all.kink ?? {}, set = (id, text) => { const n = $(id); if (n && n.textContent !== text) n.textContent = text; };
    const ago = (at) => { const s = (Date.now() - at) / 1000; return s < 60 ? 'just now' : `${span(s * 1000)} ago`; };
    set('live-kink-last', l.last ? `${l.last[0]}, ${ago(l.last[1])}` : 'Nothing yet');
    set('live-kink-swell', (l.swell ?? []).filter((s) => integ?.adult.kink.swell[s.part]).map((s) => `${SWELLS.find(([p]) => p === s.part)[1]} ${s.pct}%`).join(', ') || 'Normal');
    set('live-kink-milk', `${l.milk ?? 0}% full, ${ml(l.milk_ml ?? 0)}. Milked ${ml(l.milked_ml ?? 0)} so far`);
    set('live-kink-heat', !l.heat ? 'Not now' : l.heat_until ? `${span(Math.max(0, l.heat_until - Date.now()))} to go` : 'Now');
    set('live-kink-ear', ear(l, all.speech));
    set('live-kink-heard', l.heard ? `"${l.heard[0]}", ${ago(l.heard[1])}` : 'Nothing yet');
    set('live-kink-pet', `${count(l.treats ?? 0, 'treat', 'treats')}, ${count(l.commands ?? 0, 'command', 'commands')}${l.doing ? `. Now: ${l.doing}` : ''}`);
    set('live-kink-ask', asked(l.calm));
    set('live-kink-pace', `${l.calm?.toys ?? 100}%`);
    set('live-kink-care', l.calm?.care ? `${span(Math.max(0, l.calm.care - Date.now()))} to go` : 'Not now');
    const f = l.feet ?? {};
    set('live-kink-steps', f.trapped ? 'Under a foot' : f.under ? 'Stomped' : 'Nobody on you');
    set('live-kink-feet', [f.touched && 'At your feet', f.job && 'Footjob', f.soles && SOLES[f.soles], f.laughs ? 'Laughing' : f.ticklish > 0 && `${f.ticklish}% ticklish`].filter(Boolean).join(', ') || 'Nothing');
    set('live-kink-worship', worshipped(f));
    kinkMore.draw();
    set('live-kink-uses', `${count(l.marks ?? 0, 'mark', 'marks')}, ${num.format(l.used ?? 0)} in total`);
    for (const b of l.bonds ?? []) set(`live-kink-bond-${b.id}`, `${span(Math.max(0, b.until - Date.now()))} left`);
  }

  const SOLES = { rub: 'A viewer rubs them', tickle: 'A viewer tickles them', kiss: 'A viewer kisses them' };
  const ORDERS = { hands: 'Use your hands.', mouth: 'Use your mouth.', both: 'Use your hands and mouth.' };

  function worshipped(f) {
    if (f.worship) return `${span(Math.max(0, f.worship.until - Date.now()))} to go, ${f.worship.pct}% done`;
    return f.done != null ? `Over, ${f.done}% done` : 'Not now';
  }

  function asked(c) {
    if (c?.asked) return 'Waiting for an answer';
    if (!c?.said) return 'Not asked';
    const [what, until] = c.said, name = { yes: 'Yes', not_yet: 'Not yet', denied: 'Denied' }[what];
    return `${name}, ${span(Math.max(0, until - Date.now()))}`;
  }

  /** On the home page while something is locked on: the way out is never far. */
  const held = () => (live().bonds?.length ? [el('div', { class: 'card join' },
    el('span', { class: 'grow' }, 'Locked on you: ', el('b', {}, live().bonds.map((b) => b.name).join(', '))),
    btn('Free me', () => send({ do: 'free' }), 'primary'))] : []);

  /** On the home page: a foot on them, and worship. */
  function feet() {
    const f = live().feet ?? {}, out = [];
    if (f.trapped) out.push(el('div', { class: 'card join' }, el('span', { class: 'grow' }, 'You are under a foot.')));
    if (f.worship) out.push(el('div', { class: 'card join' },
      el('span', { class: 'grow' }, 'Worship until ', el('b', {}, new Date(f.worship.until).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })), `, ${f.worship.pct}% done`, ORDERS[f.worship.with] && el('span', { class: 'hint' }, ORDERS[f.worship.with])),
      btn('End it', () => send({ do: 'end_worship' }))));
    return [...out, ...kinkMore.home()];
  }
  const feetSeen = () => { const f = live().feet ?? {}; return [f.trapped, f.worship?.until, f.worship?.pct, f.worship?.with, kinkMore.seen()]; };

  /** Avatar Comms: what the wearer does to whoever stands close, and what they may do back. */
  function nearCard(i) {
    const n = i.nearby, does = ['Milk them', 'Give a treat', 'Sit', 'Kneel', 'Beg', 'Roll over', 'Speak', 'Come here'];
    return card(toggle('Kinks', 'Milk, treat and command each other in person.', n.kinks, (s, v) => { s.nearby.kinks = v; }),
      n.kinks && el('div', { class: 'row wrap' }, ...does.map((text, at) => btn(text, () => send({ do: 'near', n: at + 1 })))),
      n.kinks && n.meet && toggle('Drink the milk', 'With a linked partner, you drink what you milk and they drink yours.', n.drink, (s, v) => { s.nearby.drink = v; }),
      n.kinks && !i.adult.kink?.enabled && openRow('kink', false, 'Kinks', 'For them to do it to you, turn on Kinks.'),
      n.kinks && note('They can only do what is open to everyone in Kinks. It never moves your devices.'));
  }

  return { state, shape, cards, draw, held, feet, feetSeen, nearCard, askedRow, tools: { btn, send, note, row, WHO, deviceRows } };
})();
