// Sweat, and what happens from a height, heart rate, arousal or sweat on: the stages on the Height page. Uses the
// helpers of app.js, which runs after this file.
'use strict';

const sweatPage = (() => {
  const live = (l) => l.sweat ?? {};

  function state(i, l) {
    const s = live(l);
    if (!i.sweat?.enabled) return ['off', 'Off'];
    if (!status?.avatar_id) return ['warn', 'Waiting for VRChat'];
    if (!s.param) return ['warn', 'Not on this avatar'];
    if (s.hidden) return ['warn', 'Hidden in your menu'];
    if (s.auto) return ['ok', 'Auto Mode does it'];
    return ['ok', s.pct ? `${s.pct}% wet` : 'Dry'];
  }

  function cards(i, l) {
    const s = i.sweat, now = live(l), a = i.adult, set = (f) => (n, v) => { n.sweat[f] = v; };
    const needs = (on, what) => (on ? '' : ` Needs ${what}.`);
    const main = card(toggle('Sweat', 'Your avatar sweats with you. Made for RealSweat.', s.enabled, set('enabled')),
      s.enabled && liveRow('Now', 'live-sweat'),
      s.enabled && numberRow('Most', s.most, 1, 100, set('most'), '%'),
      s.enabled && now.auto && el('p', { class: 'hint foot-note' }, 'Its Auto Mode is on, so it sweats by itself.'),
      s.enabled && (!avId() || !!now.param) && !pickOf(i, 'sweat', s.param) && toggle('Replace Auto', 'Nyamote does it instead of its Auto Mode.', s.over_auto, set('over_auto')),
      s.enabled && advanced('sweat', avId() && !now.param,
        foundRow('Slider', { key: 'sweat', all: s.param, found: now.param, title: 'Slider for the sweat', fits: (p) => p.kind === 'float' && p.writable })));
    if (!s.enabled) return [main];
    return [main, card(el('div', { class: 'row head' }, 'Sweat from'),
      toggle('Heart rate', `From 95 bpm.${needs(i.heart_rate.enabled, 'Heart Rate')}`, s.heart, set('heart')),
      toggle('Growing', `And being a giant.${needs(i.height.enabled, 'Height')}`, s.grow, set('grow')),
      a.arousal?.enabled || a.sps.enabled ? toggle('Arousal', 'More as you get closer.', s.aroused, set('aroused')) : null,
      a.sps.enabled || a.thrust.enabled ? toggle('SPS pace', 'More the faster it goes.', s.pace, set('pace')) : null,
      a.kink?.enabled ? toggle('Heat', `While you are in heat.${needs(a.kink.heat.on, 'Heat in Kinks')}`, s.heat, set('heat')) : null,
      a.kink?.enabled ? toggle('Tickling', `Someone tickles your feet.${needs(a.kink.feet.on, 'Foot play')}`, s.tickled, set('tickled')) : null,
      el('p', { class: 'hint foot-note' }, 'The strongest one counts. It dries slowly after.'))];
  }

  function draw(l) {
    const n = $('live-sweat'), text = state(integ ?? {}, l)[1];
    if (n && n.textContent !== text) n.textContent = text;
  }

  return { state, cards, draw, shape: (l) => [avId(), live(l).param, live(l).auto] };
})();

const stageCards = (() => {
  const MOST = 8;
  /** What it goes by: its name, where a new one starts, the unit and the most. */
  const BY = { height: ['Height', 3, 'm', 10000], heart: ['Heart rate', 120, 'bpm', 250], arousal: ['Arousal', 80, '%', 100], sweat: ['Sweat', 50, '%', 100] };
  /** The one whose settings are open. */
  let open = -1;

  const at = (s) => `${num.format(Number(s.from.toFixed(2)))} ${BY[s.by][2]}`;
  const does = (s) => (s.does.do === 'look' ? (status?.looks ?? []).find((l) => l.id === s.does.look)?.name ?? 'No preset yet' : s.does.param || 'No control yet');

  function lineRow(s, change) {
    const input = el('input', { type: 'number', min: '0', max: String(BY[s.by][3]), step: s.by === 'height' ? '0.1' : '1', 'aria-label': 'Line', onchange: (e) => {
      const v = Number(e.target.value);
      if (!e.target.value || !Number.isFinite(v)) return renderInteg();
      change((x) => { x.from = Math.min(BY[s.by][3], Math.max(s.by === 'height' ? 0.01 : 0, v)); });
    } });
    input.value = String(Number(s.from.toFixed(2)));
    const way = el('select', { 'aria-label': 'Way', onchange: (e) => change((x) => { x.up = e.target.value === '1'; }) },
      el('option', { value: '1' }, 'From'), el('option', { value: '0' }, 'Down to'));
    way.value = s.up ? '1' : '0';
    return el('div', { class: 'row' }, way, el('span', { class: 'num' }, input, el('span', { class: 'dim' }, BY[s.by][2])));
  }

  function lookRow(title, value, none, save) {
    const looks = status?.looks ?? [], known = value == null || looks.some((l) => l.id === value);
    return selectRow(title, String(value ?? ''), [...(none ? [['', none]] : []), ...(known ? [] : [[String(value), looks.length ? 'Pick one' : 'None on this avatar']]), ...looks.map((l) => [String(l.id), l.name])],
      (n, v) => save(n, v === '' ? null : Number(v)));
  }

  function setRows(s, put, change) {
    const d = s.does, p = avatarParams.find((x) => x.name === d.param), kind = p?.kind ?? (!Number.isInteger(d.value) ? 'float' : d.value > 1 ? 'int' : 'bool');
    const value = (f) => (n, v) => put(n, (x) => { x.does.value = f(v); });
    return [el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Control'),
      pickButton(d.param, 'Pick one', { title: 'Control to change', fits: (x) => x.writable }, (name) => change((x) => { x.does.param = name.slice(0, 128); x.does.value = 1; }))),
    paramNote(d.param) && el('p', { class: 'hint warn foot-note' }, paramNote(d.param)),
    d.param && kind === 'bool' && selectRow('Set to', d.value > 0.5 ? '1' : '0', [['1', 'On'], ['0', 'Off']], value(Number)),
    d.param && kind === 'float' && numberRow('Set to', Math.round(d.value * 100), -100, 100, value((v) => v / 100), '%'),
    d.param && kind === 'int' && numberRow('Set to', d.value, 0, 255, value(Number))];
  }

  function one(s, n, av) {
    const put = (i, f) => { const x = i.height.stages[av]?.[n]; if (x) f(x); }, change = (f) => saveInteg((i) => put(i, f));
    const top = el('div', { class: 'row' }, el('button', { class: 'plain act-name', 'aria-expanded': String(open === n), onclick: () => { open = open === n ? -1 : n; renderInteg(); } },
      el('b', {}, `${s.up ? 'From' : 'Down to'} ${at(s)}`), el('span', { class: 'hint' }, [s.by !== 'height' && BY[s.by][0], does(s)].filter(Boolean).join(' · '))),
    el('button', { class: 'small', 'aria-label': `Remove stage ${n + 1}`, onclick: () => { open = -1; saveInteg((i) => { i.height.stages[av].splice(n, 1); if (!i.height.stages[av].length) delete i.height.stages[av]; }); } }, '✕'));
    if (open !== n) return [top];
    return [top,
      selectRow('Goes by', s.by, Object.entries(BY).map(([k, [name]]) => [k, name]), (i, v) => put(i, (x) => { x.by = v; x.from = BY[v][1]; })),
      lineRow(s, change),
      selectRow('Does', s.does.do, [['set', 'Change a control'], ['look', 'Use a preset']], (i, v) => put(i, (x) => { x.does = v === 'set' ? { do: 'set', param: '', value: 1 } : { do: 'look', look: status?.looks?.[0]?.id ?? 0, back: null }; })),
      ...(s.does.do === 'set' ? setRows(s, put, change) : [
        lookRow('Preset', s.does.look, '', (i, v) => put(i, (x) => { x.does.look = v; })),
        lookRow('After', s.does.back, 'Nothing', (i, v) => put(i, (x) => { x.does.back = v; }))])];
  }

  /** The stages of the avatar worn now or last. */
  function stages(i) {
    const av = avId(), list = i.height.stages?.[av] ?? [];
    if (!av) return card(el('div', { class: 'row head' }, 'Stages'), el('p', { class: 'hint foot-note' }, 'Put on an avatar first.'));
    return card(el('div', { class: 'row head' }, el('span', {}, 'Stages', el('span', { class: 'hint' }, 'Change a control at some height, heart rate or arousal. It goes back by itself.')),
      list.length < MOST && el('button', { class: 'small', onclick: () => { open = list.length; saveInteg((n) => { (n.height.stages[av] ??= []).push({ by: 'height', from: 3, up: true, does: { do: 'set', param: '', value: 1 } }); }); } }, 'Add')),
    ...list.flatMap((s, n) => one(s, n, av)));
  }

  /** Growing in pulses. */
  function spurts(i, live) {
    const h = i.height, set = (f) => (n, v) => { n.height[f] = v; }, owo = i.vest.kind === 'owo';
    const vest = ['Vest', `It squeezes with each one.${i.vest.enabled ? '' : ' Needs Haptic vest.'}`];
    return card(selectRow(['Growth spurts', live.jackal ? 'Each size is one with Jackal Scaling.' : 'You grow in pulses instead of smoothly.'], String(h.spurts), [['0', 'Off'], ...[2, 3, 4, 5, 6, 7, 8].map((n) => [String(n), `${n} pulses`])], (n, v) => set('spurts')(n, Number(v))),
      h.spurts > 0 && (owo ? kinkCards.askedRow(...vest, h.spurt_vest, 'Let growing set off your vest?', 'Electric pulses while you grow. Safety mode stops it.', set('spurt_vest')) : toggle(...vest, h.spurt_vest, set('spurt_vest'))),
      h.spurts > 0 && i.adult.kink?.enabled && el('p', { class: 'hint foot-note' }, 'Toys can follow too, under Growing in Kinks.'));
  }

  return { stages, spurts };
})();
