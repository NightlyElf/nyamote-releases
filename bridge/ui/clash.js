// One parameter picked by hand for two features: they would fight over it, or one would set off the other. Says so
// where either of them is set. Uses the helpers of app.js, which runs after this file.
'use strict';

const clashes = (() => {
  /** VRCFury puts a number before the names it makes, a new one with every upload. */
  const plain = (name) => name.trim().replace(/^VF\d+_(?=.)/, '');
  const WAY = { oral: 'Oral vore', cock: 'Cock vore', breast: 'Breast vore', anal: 'Anal vore' };
  /** The part that a kind of vore grows, as the Body page calls it. */
  const PART = { oral: 'belly', cock: 'balls', breast: 'breasts', anal: 'butt' };

  /** Every pick that is in use: where it is set, what for, and whether Nyamote moves it. */
  function picks(i) {
    const out = [], a = i.adult, k = a.kink ?? {}, r = a.sps.reacts ?? {}, b = a.bodies[avId()] ?? {};
    const add = (page, name, param, on, moves, part) => { if (on && param?.trim() && param !== NOTHING) out.push({ page, name, param: plain(param), moves, part }); };
    /** What counts on the avatar shown. */
    const own = (key, all) => pickOf(i, key, all);
    /** All of a group, such as the spots of musk. */
    const group = (name, all) => { const mine = Object.entries(i.picks?.[avId()] ?? {}).filter(([k]) => k.startsWith(`${name}.`)).map(([k, v]) => [k.slice(name.length + 1), v]); return { ...all, ...Object.fromEntries(mine) }; };
    add('counters', 'Headpats', own('headpat', i.counters.headpat.param), i.counters.headpat.enabled);
    add('counters', 'Boops', own('boop', i.counters.boop.param), i.counters.boop.enabled);
    add('sps', 'Thrust counter', own('thrust', a.thrust.param), a.thrust.enabled);
    if (a.sps.enabled) {
      add('sps', 'Cum effect', own('cum', a.sps.effect.param), a.sps.effect.on, true);
      add('sps', 'Get hard', own('hard', r.hard_param), r.hard, true);
      add('sps', 'Throb', own('throb', r.throb_param), r.throb, true);
      add('sps', 'Condom fills', own('condom', r.condom_param), r.condom, true);
    }
    add('robot', 'Robot light', own('light', i.robot?.light_param), i.robot?.enabled, true);
    add('robot', 'Robot color', own('color', i.robot?.color_param), i.robot?.enabled && i.robot.color, true);
    add('sweat', 'Sweat', own('sweat', i.sweat?.param), i.sweat?.enabled, true);
    add('leash', 'Leash', own('leash', i.leash.param), i.leash.enabled);
    add('arousal', 'Z Arousal', own('arousal', a.arousal?.param), a.arousal?.enabled, true);
    // One toggle may be for several spots.
    for (const p of new Set(Object.values(group('musk', a.musk?.picks)).map(plain))) add('musk', 'Musk', p, a.musk.enabled, true);
    if (i.height.enabled) for (const p of new Set((i.height.stages?.[avId()] ?? []).filter((s) => s.does.do === 'set').map((s) => s.does.param))) add('height', 'Stages', p, true, true);
    add('pregnancy', 'Finished inside', a.pregnancy.plan?.came_param, a.pregnancy.enabled && a.pregnancy.plan?.sps);
    const swells = a.vore.enabled || !!k.enabled;
    for (const [part, slider] of Object.entries({ ...b.sliders, balls: b.balls_param })) add('body', `${part[0].toUpperCase()}${part.slice(1)} size`, slider, true, swells || (part === 'balls' && a.sps.enabled && !!r.empty), part);
    for (const [kind, name] of Object.entries(WAY)) {
      const w = a.vore[kind] ?? {}, on = a.vore.enabled && w.on;
      add('vore', `${name} size`, w.slider, on, true, PART[kind]);
      add('vore', `${name} sensor`, own(`sensor.${kind}`, w.sensor), on);
      add('vore', `${name} toggle`, own(`tell.${kind}`, w.tell), on, true);
    }
    add('vore', 'Eaten sensor', own('eaten', a.vore.eaten?.sensor), a.vore.enabled && a.vore.eaten?.on);
    if (k.enabled) {
      add('kink', 'Marks', own('marks', k.uses?.param), k.uses?.on, true);
      add('kink', 'Slaps', own('slap', k.more?.spank?.sensor), k.more?.spank?.on);
      add('kink', 'Milking', own('milked', k.milk?.sensor), k.milk?.on);
      const more = k.more ?? {}, goes = { trance: ['trance', 'Hypnosis'], red: ['spank', 'Red skin'], lips: ['marks', 'Lipstick'], hickey: ['marks', 'Hickeys'], bite: ['marks', 'Bites'], blush: ['drunk', 'Blush'],
        drool: ['drunk', 'Drool'], hearts: ['drunk', 'Heart eyes'], slime: ['slime', 'Slime'], wax: ['wax', 'Wax'], stream: ['bladder', 'Stream'] };
      for (const [look, param] of Object.entries(group('look', more.picks))) add('kink', goes[look]?.[1], param, more[goes[look]?.[0]]?.on, true);
      // These take turns by themselves, so together they are one.
      const held = [...['milk', 'heat'].map((x) => k[x]?.on && k[x].leak && own(`${x}_leak`, k[x].leak_param)), ...(k.pet?.on ? k.pet.list : []).map((c) => c.set.param),
        ...(k.words?.on ? k.words.list : []).map((w) => w.does === 'set' && w.set.param), ...(k.bonds?.on ? k.bonds.list : []).flatMap((x) => [x.param, ...(x.more ?? []).map((m) => m.param)])];
      for (const param of new Set(held.filter((p) => p && p !== NOTHING).map(plain))) add('kink', 'Kinks', param, true, true);
    }
    return out;
  }

  /** The warnings for one page of settings. Two that only listen may share one. */
  function of(page) {
    const all = picks(integ), lines = [];
    all.forEach((a, n) => all.slice(n + 1).forEach((b) => {
      if (a.param !== b.param || !(a.moves || b.moves) || (a.part && a.part === b.part) || ![a.page, b.page].includes(page)) return;
      lines.push(`${a.name} and ${b.name} both use ${a.param}.`);
    }));
    return [...new Set(lines)].map((t) => el('p', { class: 'hint warn foot-note clash' }, t));
  }

  /** The cards of an integration, with its warnings in the first one. */
  function into(page, cards) {
    cards.find(Boolean)?.append(...of(page));
    return cards;
  }

  return { of, into };
})();
