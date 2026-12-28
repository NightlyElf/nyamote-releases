// Body: each avatar's species, and what its body holds right now, beside a plain figure with a marker for each
// part. The markers are always there; an integration that is on adds its lines to the parts it is about. Nothing here leaves this PC. Uses the helpers of app.js, which runs after this file.
'use strict';

const bodyPage = (() => {
  const PARTS = { chest: 'Breasts', belly: 'Belly', butt: 'Butt', thighs: 'Thighs', cock: 'Cock', balls: 'Balls', pussy: 'Pussy' };
  /** As the bridge calls them. */
  const SIZE = { chest: 'breasts', belly: 'belly', butt: 'butt', thighs: 'thighs', cock: 'cock', balls: 'balls' };
  const KIND = { chest: 'breast', belly: 'oral', balls: 'cock', butt: 'anal' };
  /** The kinds of vore that make a part grow. */
  const VORES = { chest: ['breast'], belly: ['oral', 'anal'], balls: ['cock'] };
  const SPOT = { chest: [120, 142], belly: [120, 202], butt: [80, 246], thighs: [92, 308], cock: [120, 238], balls: [120, 273], pussy: [120, 252] };
  /** With both, they sit side by side. */
  const SPOT_BOTH = { ...SPOT, cock: [120, 236], balls: [102, 268], pussy: [138, 268] };
  /** What brings more to a part that has nothing to tell yet. */
  const MORE = { chest: 'Milk, Inflation or Breast vore', belly: 'Pregnancy, SPS stats, Inflation or Vore', butt: 'Anal vore', thighs: '', cock: 'SPS stats, Z Arousal or Heat and rut', balls: 'SPS stats, Inflation or Cock vore', pussy: 'SPS stats, Z Arousal or Heat and rut' };

  /** What each species has, in words: the figure never shows it. */
  const TYPE = {
    humanoid: 'Smooth, with a round tip.', canine: 'Tapered, with a knot at the base.', feline: 'Small soft barbs near the tip.', equine: 'A flared tip and a medial ring.',
    bovine: 'Long and slim, with a pointed tip.', rabbit: 'Slim and tapered.', reptile: 'Two of them, tucked away inside.', dragon: 'Ridged, with a tapered tip.',
    avian: 'Tucked away until it\'s needed.', aquatic: 'Tapered, and it moves by itself.', insectoid: 'An ovipositor, for the eggs.', robot: 'Smooth plating and soft lights.',
    alien: 'A tentacle with a mind of its own.', demon: 'Ridged, and always warm.', slime: 'Any shape you like.',
  };

  let picked = '';
  /** The numbers of the Stats page, and which ones they are. */
  let sums = null;
  let sumsRev = null;
  let sumsAt = 0;
  const SUMS_EVERY = 3000;
  /** The avatars worn before, as they were last, and what that was asked for. */
  let seen = new Map();
  let seenFor = null;
  let part = '';
  let shape = '';

  const has = (i) => i.adult.pregnancy.enabled || i.adult.vore.enabled || !!i.robot?.enabled || !!i.adult.kink?.enabled || i.adult.sps.enabled;
  /** What this avatar has: male, female or both, or auto when nothing was found. */
  const found = () => (picked === worn() || before() ? live().body?.found ?? 'auto' : 'auto');
  /** The figure picked for this avatar, or the one that fits it. */
  function buildOf(i) {
    const own = i.adult.bodies[picked]?.build ?? 'auto', build = own === 'auto' ? found() : own;
    return build === 'auto' ? 'plain' : build;
  }
  /** By the figure picked for this avatar, or found on it. */
  function hasCock(i) {
    const build = buildOf(i);
    return build === 'plain' ? ['male', 'both'].includes(found()) : build !== 'female';
  }
  const cock = (i) => i.adult.sps.enabled && hasCock(i);
  const worn = () => status?.avatar_id ?? '';
  /** The picked avatar as it was last worn, when it isn't worn now. */
  const before = () => (picked && picked !== worn() ? seen.get(picked) : undefined);
  /** What the wearer has now, with the picked avatar's own numbers. */
  function live() {
    const l = status?.integrations ?? {}, b = before();
    if (!b) return l;
    return { ...l, body: { species: b.species, eggs: b.eggs, balls: b.balls, shape: b.shape, cock: b.cock, found: b.found, suggest: [] }, sps: { ...l.sps, tall: b.tall, shot: b.shot }, arousal: { found: b.arousal !== null, pct: b.arousal ?? 0 },
      pregnancy: b.week10 === null ? null : { pregnant: true, week10: b.week10 }, preg: { ...l.preg, kept: null, times: b.times, ml: b.ml } };
  }
  const line = (k, v) => el('div', { class: 'row' }, el('span', { class: 'dim' }, k), el('span', { class: 'body-v' }, v));
  const bar = (label, pct, more) => el('div', { class: 'row body-bar' }, el('span', { class: 'dim' }, label), el('b', {}, more ? `${more} · ${pct}%` : `${pct}%`),
    el('div', { class: 'meter', role: 'progressbar', 'aria-label': label, 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': String(pct) }, el('span', { style: `width: ${pct}%` })));

  const ago = (at) => (Date.now() - at < 9e4 ? 'just now' : `${pregPage.long((Date.now() - at) / 1000)} ago`);

  // --- the figure ---

  const svg = (tag, attrs = {}, ...kids) => {
    const n = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v);
    n.append(...kids);
    return n;
  };
  /** How much wider the shoulders, waist and hips are than on the neutral figure. */
  const BUILD = { plain: [0, 0, 0], male: [12, 6, -5], female: [-9, -10, 11] };
  /** Which picture and shape a build uses. */
  const looks = (build) => (build === 'both' ? 'female' : build);
  const HYPER = 2.6;

  /** The outline in this build, with this much more chest, belly, hips and thighs, each 0 to 1 (more when hyper). */
  function shaped(d, s, [shoulders, waist, hips]) {
    const near = (y, at, wide) => Math.exp(-(((y - at) / wide) ** 2));
    const move = (x, y) => {
      const side = x < 120 ? -1 : 1, off = Math.abs(x - 120);
      const out = (15 * s.chest * near(y, 142, 26) + 15 * s.belly * near(y, 206, 32) + 15 * s.butt * near(y, 252, 26)
        + shoulders * near(y, 118, 20) + waist * near(y, 184, 22) + hips * near(y, 250, 28)) * Math.tanh(off / 18);
      const leg = 12 * s.thighs * near(y, 304, 34) * Math.tanh((off - 27) / 9);
      return [120 + side * Math.max(Math.min(off, 2), off + out + leg), y];
    };
    return d.split('Z').filter(Boolean).map((ring) => {
      const pts = ring.slice(1).split('L').map((p) => p.split(' ').map(Number));
      // Long straight pieces get points in between, so they can bend.
      const fine = pts.flatMap(([x, y], n) => {
        const [x2, y2] = pts[(n + 1) % pts.length], steps = Math.ceil(Math.hypot(x2 - x, y2 - y) / 5) || 1;
        return Array.from({ length: steps }, (_, k) => [x + (x2 - x) * k / steps, y + (y2 - y) * k / steps]);
      });
      return `M${fine.map(([x, y]) => move(x, y).map((v) => v.toFixed(1)).join(' ')).join('L')}Z`;
    }).join('');
  }

  function figure(species, spots, build, hyper) {
    const grown = Object.fromEntries(Object.keys(PARTS).map((id) => [id, (spots.find((p) => p.id === id)?.grown ?? 0) / 100 * (hyper ? HYPER : 1)]));
    // Some species have a picture of their own for each build; the others are reshaped.
    const look = looks(build), own = FIGURES[`${species}_${look}`];
    // The same scale for every size: a hyper figure grows into the card's margins instead of shrinking to fit.
    const s = svg('svg', { viewBox: '0 -34 240 494', class: 'figure', role: 'group', 'aria-label': 'Body' });
    s.append(svg('path', { d: shaped(own ?? FIGURES[species] ?? FIGURES.humanoid, grown, own ? BUILD.plain : BUILD[look] ?? BUILD.plain), class: 'fig', 'fill-rule': 'evenodd', 'aria-hidden': 'true' }));
    for (const p of spots) {
      const [x, y] = (build === 'both' ? SPOT_BOTH : SPOT)[p.id], r = 9 + p.grown / 20 * (hyper ? 1.6 : 1), choose = () => {
        part = part === p.id ? '' : p.id;
        draw(true);
        // Its card is the first one, which may be out of sight.
        if (part) $('body-parts').firstElementChild?.scrollIntoView({ block: 'nearest' });
      };
      const g = svg('g', { class: `spot${part === p.id ? ' on' : ''}`, 'data-part': p.id, tabindex: '0', role: 'button', 'aria-pressed': String(part === p.id), 'aria-label': `${PARTS[p.id]}, ${p.pct}%` },
        svg('circle', { cx: x, cy: y, r: 16, class: 'hit' }), svg('circle', { cx: x, cy: y, r, class: 'ring' }),
        svg('circle', { cx: x, cy: y, r, class: 'full', pathLength: 100, 'stroke-dasharray': `${p.pct} 100`, transform: `rotate(-90 ${x} ${y})` }),
        svg('circle', { cx: x, cy: y, r: 4, class: 'dot' }));
      g.addEventListener('click', choose);
      g.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); choose(); } });
      s.append(g);
    }
    return s;
  }

  // --- the parts ---

  const preg = () => live().pregnancy ?? live().preg?.kept ?? null;
  const way = (id) => (live().vore?.ways ?? []).find((w) => w.kind === KIND[id]);
  const inside = (id) => (live().vore?.inside ?? []).filter((p) => p.kind === KIND[id]);

  /** A part of Kinks, when it is on. */
  const kink = (i, part) => i.adult.kink?.enabled && i.adult.kink[part]?.on ? i.adult.kink[part] : null;
  const swell = (i, part) => kink(i, 'swell')?.[part] ? (live().kink?.swell ?? []).find((s) => s.part === part)?.pct ?? 0 : null;
  const arousal = (i) => i.adult.arousal?.enabled && live().arousal?.found ? live().arousal.pct : null;

  /** Every part, with how full each one is. Without a cock, one marker for the pussy instead of two; all three when picked. */
  function spots(i, here) {
    const v = i.adult.vore, on = (id) => v.enabled && v[KIND[id]].on, l = live();
    const slider = (id) => (here ? l.body?.shape ?? [] : []).find((x) => x.part === SIZE[id]);
    const size = (id) => (on(id) && way(id)?.size) || 0, p = i.adult.pregnancy.enabled ? preg() : null;
    const held = (...all) => (here ? Math.min(100, Math.max(0, ...all.map((x) => x ?? 0))) : 0);
    const week = p?.pregnant ? pregPage.weekOf(p) : 0;
    const grows = held(size('belly'), Math.round(week / 40 * 100));
    const both = buildOf(i) === 'both', female = buildOf(i) === 'female', pussy = { id: 'pussy', pct: held(arousal(i)) };
    const below = hasCock(i) || (!female && (on('balls') || slider('balls')))
      ? [{ id: 'cock', pct: held(arousal(i)) }, { id: 'balls', pct: held(size('balls'), cock(i) ? l.sps?.full : 0, swell(i, 'balls')) }, ...(both ? [pussy] : [])]
      : [pussy];
    return [
      { id: 'chest', pct: held(size('chest'), kink(i, 'milk') && l.kink?.milk, swell(i, 'breasts')) },
      { id: 'belly', pct: held(grows, swell(i, 'belly')) },
      { id: 'butt', pct: 0 }, { id: 'thighs', pct: 0 }, ...below,
    ].map((s) => {
      // How big it is on the avatar; the ring shows that too when nothing fills the part.
      const at = slider(s.id)?.pct ?? 0, grown = s.id === 'belly' ? Math.max(at, grows) : s.id === 'chest' ? Math.max(at, size('chest')) : at;
      return { ...s, grown, size: slider(s.id)?.pct ?? null, pct: s.pct || at };
    });
  }

  function voreRows(i, id) {
    const v = i.adult.vore;
    if (!v.enabled || !v[KIND[id]].on) return [];
    const w = way(id), all = inside(id);
    return [bar('Size', w?.size ?? 0), line('Inside', all.length ? all.map((p) => (p.name ? pregBook.who(p.name) : 'Someone')).join(', ') : 'Nobody'),
      el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Vore'), el('button', { class: 'small', onclick: () => showTab('vore') }, 'Open Vore'))];
  }

  const link = (id, text) => el('button', { class: 'small', onclick: () => { goTo(id); showTab('integrations'); } }, text);
  const kinks = (i, ...rows) => rows.some(Boolean) ? [...rows.filter(Boolean), el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Kinks'), link('kink', 'Open Kinks'))] : [];
  const swollen = (i, part) => swell(i, part) !== null && bar('Inflated', swell(i, part));

  function chestRows(i) {
    const l = live().kink ?? {}, milk = kink(i, 'milk');
    return kinks(i, milk && bar('Milk', l.milk ?? 0), milk && line('Holds', l.milk_ml ? pregPage.volume(l.milk_ml) : 'Nothing yet'), milk && line('Milked so far', l.milked_ml ? pregPage.volume(l.milked_ml) : 'Never'), swollen(i, 'breasts'));
  }

  /** What a cock or a pussy did, over all avatars. Asked from the bridge, so there is nothing for a moment. */
  function usedRows(i, id) {
    const all = i.adult.sps.enabled && sums?.[id];
    if (!all) return [];
    const { today: d, total: t } = all, pussy = id === 'pussy';
    const both = (now, ever, none) => (ever ? `${now} today, ${ever} in all` : none);
    return [line('Today', d.ms || d.thrusts ? `${count(d.thrusts, 'thrust', 'thrusts')}, ${span(d.ms)}` : 'Nothing so far'),
      line('All time', `${count(t.thrusts, 'thrust', 'thrusts')}, ${span(t.ms)}, ${count(t.sessions, 'session', 'sessions')}`),
      line('Deepest', `${pct(t.deepest)}, ${pct(all.average)} on average`),
      t.thrusts > 0 && line('With others', !t.solo ? 'Every thrust' : t.solo >= t.thrusts ? 'Never, all solo' : `${num.format(t.thrusts - t.solo)}, solo ${num.format(t.solo)}`),
      t.stay_ms > 0 && line(pussy ? 'Longest stuffed' : 'Longest buried', span(t.stay_ms)),
      t.pace > 0 && line('Hardest pounding', `${t.pace} a minute`),
      pussy && line('Creampies', both(num.format(d.creampies), t.creampies && num.format(t.creampies), 'None yet')),
      pussy && t.creampies > 0 && line('Cum taken', both(d.creampies ? pregPage.volume(d.taken) : 'None', pregPage.volume(t.taken))),
      pussy && t.creampies > 0 && line('Fullest session', pregPage.volume(t.fullest)),
      pussy && sums.total.both_ms > 0 && line('Both holes', `${span(sums.total.both_ms)} at once`),
      line('Last used', t.last ? ago(t.last) : 'Never'), ...(pussy ? holeRows(i) : [])].filter(Boolean);
  }

  /** A hole counts as the pussy by its name; the wearer can say so for the others. Only for the stats and the figure. */
  function holeRows(i) {
    const odd = picked === avId() ? status.integrations?.body?.holes ?? [] : [];
    if (!odd.length) return [];
    return [advanced('body-pussy', false, ...odd.map(([hole, on]) => toggle(hole, 'This is my pussy.', on, (n, v) => {
      const x = n.adult.bodies[picked] = { ...NEW_BODY, ...n.adult.bodies[picked], name: n.adult.bodies[picked]?.name || avatarNow()?.name || '' };
      x.pussy = [...(x.pussy ?? []).filter((h) => h !== hole), ...(v ? [hole] : [])];
    })))];
  }

  /** Each cock found on the avatar: whether it is on, how full it is and what it did. */
  function cockRows(i) {
    const all = i.adult.sps.enabled && picked === avId() ? status.integrations?.body?.cocks ?? [] : [];
    if (all.length < 2) return [];
    const now = new Map((live().sps?.cocks ?? []).map((c) => [c.name, c])), past = new Map(sums?.cocks ?? []), t = sums?.total ?? {};
    return [line('Found', `${all.length} cocks`),
      ...all.flatMap(({ name, set, on }) => {
        const c = now.get(name), s = past.get(name);
        return [selectRow([name, ''], set ?? '', [['', `Automatic${on === null ? '' : on ? ': on' : ': off'}`], ['on', 'Always on'], ['off', 'Never on']], (n, v) => {
          const x = n.adult.bodies[picked] = { ...NEW_BODY, ...n.adult.bodies[picked], name: n.adult.bodies[picked]?.name || avatarNow()?.name || '' };
          x.cocks = { ...x.cocks };
          if (v) x.cocks[name] = v; else delete x.cocks[name];
        }), c && (set === 'on' || on !== false) && bar('Full', i.adult.sps.recover ? c.full : 100, pregPage.volume(c.shot)),
        s?.total.came > 0 && line('Came', `${s.today.came} today, ${count(s.total.came, 'time', 'times')} in all, ${pregPage.volume(s.total.ml)}`)];
      }),
      t.cocks_ms > 0 && line('Two in at once', span(t.cocks_ms)), t.pair_ms > 0 && line('In two people at once', span(t.pair_ms)),
      el('p', { class: 'hint foot-note' }, 'Each finishes by itself. Saying it makes all that are on cum.')];
  }

  /** Between the legs, with or without a cock. */
  function belowRows(i, id) {
    const l = live(), k = l.kink ?? {}, heat = kink(i, 'heat'), hot = arousal(i), left = k.heat_until ? k.heat_until - Date.now() : 0;
    const kind = l.body?.species ?? 'humanoid', size = (l.body?.shape ?? []).find((x) => x.part === 'cock');
    return [id === 'cock' && line('Type', SPECIES[kind][0]), id === 'cock' && el('p', { class: 'hint foot-note' }, TYPE[kind]),
      id === 'cock' && size && bar('Size', size.pct), hot !== null && bar('Arousal', hot),
      ...usedRows(i, id), ...(id === 'cock' ? cockRows(i) : []),
      id === 'pussy' && !i.adult.sps.enabled && i.adult.pregnancy.enabled && l.preg?.times > 0 && line('Finished inside', count(l.preg.times, 'time', 'times')),
      ...kinks(i, heat && line(heat.rut ? 'In rut' : 'In heat', !k.heat ? 'Not now' : left > 0 ? `${pregPage.long(left / 1000)} to go` : 'Now'), id === 'pussy' && kink(i, 'uses') && line('Used', count(k.used ?? 0, 'time', 'times')))].filter(Boolean);
  }

  /** What went in through the mouth: cum, milk and eggs. */
  function swallowed(i) {
    const c = live().close ?? {}, any = (s) => s && (s.cum > 0 || s.milk > 0 || s.eggs > 0);
    const text = (s) => [s.cum > 0 && `${pregPage.volume(s.cum)} of cum`, s.milk > 0 && `${pregPage.volume(s.milk)} of milk`, s.eggs > 0 && count(s.eggs, 'egg', 'eggs')].filter(Boolean).join(', ');
    if (!any(c.total)) return i.adult.sps.enabled || (i.nearby.enabled && i.nearby.meet && i.nearby.kinks && i.nearby.drink) ? [line('Swallowed', 'Nothing yet')] : [];
    return [line('Swallowed today', any(c.today) ? text(c.today) : 'Nothing so far'), line('Swallowed in all', text(c.total))];
  }

  function bellyRows(i) {
    return [...pregRows(i), ...swallowed(i),
      i.adult.pregnancy.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Everything else'), el('button', { class: 'small', onclick: () => showTab('preg') }, 'Open Pregnancy'))];
  }

  function pregRows(i) {
    if (!i.adult.pregnancy.enabled) return [];
    const p = preg(), v = live().preg ?? {};
    return [line('Pregnancy', p?.pregnant ? `Week ${Math.floor(pregPage.weekOf(p))}` : 'Not pregnant'),
      !p?.pregnant && v.times > 0 && line('Fluid inside', `About ${pregPage.volume(v.ml)}`),
      v.others > 0 && line('Carrying yours', String(v.others))];
  }

  function ballsRows(i) {
    if (!cock(i)) return [];
    const l = live(), s = l.sps ?? {}, b = l.body ?? {}, full = i.adult.sps.recover ? s.full ?? 0 : 100;
    const fluid = (ml) => pregPage.volume(ml), each = s.shot ? `${fluid(s.shot / 2)}${b.eggs ? `, ${nums().eggs.map((n) => Math.round(n / 2)).join(' to ')} eggs` : ''}` : '';
    // Heat refills them faster.
    const wait = (100 - full) / 100 * i.adult.sps.recover_min / (kink(i, 'heat')?.more && l.kink?.heat ? nums().heat_rest : 1);
    const past = (t) => t?.came ? [count(t.came, 'time', 'times'), fluid(t.ml), t.eggs && count(t.eggs, 'egg', 'eggs')].filter(Boolean).join(', ') : 'Nothing yet';
    return [s.shot > 0 && bar('Left', full, each), s.shot > 0 && bar('Right', full, each),
      s.shot > 0 && line('Inside', b.eggs ? 'Cum and eggs' : 'Cum'), s.shot > 0 && full < 100 && line('When full', `About ${fluid(s.shot / full * 100)}`),
      s.shot > 0 && full < 100 && line('Full again in', pregPage.long(Math.ceil(wait) * 60)),
      line(s.cocks?.length ? 'All at once now' : 'Each time now', shotText(s, !!b.eggs)), s.shot > 0 && el('p', { class: 'hint foot-note' }, shotWhy(l)),
      sums && line('Came today', past(sums.today)), sums && line('All time', past(sums.total)), b.balls && line('Balls size', `${b.balls[1]}%`),
      l.vore?.boost > 0 && line(`${nums().boost}x as much`, count(l.vore.boost, 'more time', 'more times')),
      el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Your numbers'), el('button', { class: 'small', onclick: () => showTab('stats') }, 'Open Stats'))];
  }

  function figureRows(i, id, name) {
    const b = i.adult.bodies[id], set = (f) => (n, v) => { n.adult.bodies[id] = { ...NEW_BODY, ...n.adult.bodies[id], name, [f]: v }; };
    return [selectRow(['Figure', 'Male and Both have a cock.'], b?.build ?? 'auto', [['auto', { male: 'Automatic: Male', female: 'Automatic: Female', both: 'Automatic: Both' }[found()] ?? 'Automatic'], ['plain', 'Neutral'], ['male', 'Male'], ['female', 'Female'], ['both', 'Both']], set('build')),
      toggle('Hyper sizes', 'The figure grows much further with your sliders.', !!b?.hyper, set('hyper'))];
  }

  /** How big each part is on the avatar, and the slider that says so. */
  function sizesCard(i, here) {
    const found = live().body?.shape ?? [], mine = i.adult.bodies[picked] ?? {}, vore = i.adult.vore;
    let gone = false;
    return card(el('div', { class: 'row head' }, 'Sizes'), ...Object.keys(SIZE).map((id) => {
      const s = found.find((x) => x.part === SIZE[id]), pick = (id === 'balls' ? mine.balls_param : mine.sliders?.[SIZE[id]]) ?? '';
      // Picked in the Vore settings before sliders were only picked here. A new pick takes its place.
      const kinds = VORES[id] ?? [], old = kinds.map((k) => vore[k].slider).find((x) => x && x === s?.slider), own = pick || old || '';
      gone ||= here && !!pick && !s;
      const save = (v) => saveInteg((n) => {
        const x = n.adult.bodies[picked] = { ...NEW_BODY, ...n.adult.bodies[picked], name: n.adult.bodies[picked]?.name || avatarNow()?.name || '' };
        if (id === 'balls') x.balls_param = v.slice(0, 128);
        else x.sliders = { ...x.sliders, [SIZE[id]]: v.slice(0, 128) };
        if (s && kinds.length) for (const k of kinds) n.adult.vore[k].slider = '';
      });
      return el('div', { class: `row body-size${part === id ? ' on' : ''}`, 'data-size': id }, el('span', { class: 'dim' }, PARTS[id]), el('b', {}, s ? `${s.pct}%` : '-'),
        picked === avId() && pickButton(own, s ? `Automatic: ${s.slider}` : 'Automatic: none found', { title: `Slider for your ${PARTS[id].toLowerCase()}`, auto: 'Find it on the avatar', fits: (p) => p.kind === 'float' && (p.writable || !vore.enabled) }, save));
    }), gone && el('p', { class: 'hint warn foot-note' }, 'A slider you picked is not on the avatar you wear.'),
    ...clashes.of('body'), el('p', { class: 'hint foot-note' }, !here ? 'As they were when you last wore it.' : vore.enabled ? 'The figure follows these, and vore moves them.' : 'The figure follows these sliders.'));
  }

  const ROWS = { butt: (i) => voreRows(i, 'butt'), thighs: () => [], chest: (i) => [...chestRows(i), ...voreRows(i, 'chest')], belly: (i) => [...bellyRows(i), ...kinks(i, swollen(i, 'belly')), ...voreRows(i, 'belly')],
    cock: (i) => belowRows(i, 'cock'), pussy: (i) => belowRows(i, 'pussy'), balls: (i) => [...ballsRows(i), ...kinks(i, swollen(i, 'balls')), ...voreRows(i, 'balls')] };

  /** For a part with nothing to tell yet, so a click always shows something. */
  const quiet = (s) => [s.id !== 'pussy' && line('Size', s.size === null ? 'No slider on this avatar' : `${s.size}%`), MORE[s.id] && el('p', { class: 'hint foot-note' }, `Turn on ${MORE[s.id]} to see more here.`)];

  // --- the page ---

  /** For a part of an avatar that was never seen, so a click always shows something. */
  function awayCard() {
    const c = card(el('div', { class: 'row head' }, PARTS[part]), el('div', { class: 'row dim' }, 'Wear this avatar once to see it.'));
    c.dataset.part = part;
    c.classList.add('on');
    return c;
  }

  /** The numbers of the Stats page, asked from the bridge when they changed, and not all the time during a session. */
  async function loadSums() {
    const s = status?.integrations?.sps ?? {}, rev = JSON.stringify([s.rev, s.session]);
    if (sumsRev === rev || Date.now() - sumsAt < SUMS_EVERY) return;
    [sumsRev, sumsAt] = [rev, Date.now()];
    try { sums = await invoke('sps_stats'); draw(); } catch { /* The lines are left out; the Stats page says why. */ }
  }

  /** The avatars worn before, asked again when something they are worked out from changed. */
  async function loadSeen(i) {
    const l = status?.integrations ?? {}, a = i.adult;
    const want = JSON.stringify([l.body?.rev, worn(), l.sps?.full, l.vore?.boost, l.kink?.heat, a.bodies, a.sps, a.pregnancy, Math.floor(Date.now() / 6e4)]);
    if (seenFor === want) return;
    seenFor = want;
    try { seen = new Map((await invoke('bodies') ?? []).map((b) => [b.id, b])); draw(); } catch { /* Only the avatar worn shows then. */ }
  }

  function draw(now = false) {
    if (!integ) return;
    const i = integ, on = has(i);
    $('body-tab').hidden = !on;
    if ($('tab-body').hidden) return;
    if (!on) return showTab('integrations');
    if (i.adult.sps.enabled) loadSums();
    loadSeen(i);
    const bodies = i.adult.bodies, all = [...new Set([avId(), ...seen.keys(), ...Object.keys(bodies)].filter(Boolean))];
    if (!all.includes(picked)) picked = all[0] ?? '';
    // Known: worn now, or seen before.
    const here = !!picked && picked === worn(), old = before(), known = here || !!old, l = live(), list = spots(i, known);
    if (part && !list.some((s) => s.id === part)) part = '';
    const key = JSON.stringify([picked, part, all, bodies, i.adult.sps, i.adult.vore, i.adult.pregnancy.enabled, list, i.robot, i.counters, i.adult.kink, i.adult.arousal, old && [old.name, ago(old.at)], known && [sums?.today, sums?.total, sums?.pussy, sums?.cock, sums?.cocks, l.sps?.cocks, l.kink?.milk_ml, l.kink?.milked_ml, l.kink?.heat, l.kink?.heat_until && Math.round((l.kink.heat_until - Date.now()) / 6e4), l.kink?.used, l.preg?.times, l.sps?.shot, l.sps?.tall, l.sps?.full, l.body, l.vore?.ways, l.vore?.boost,
      (l.vore?.inside ?? []).map((p) => [p.kind, p.name]), preg()?.pregnant, l.preg?.ml, l.preg?.others, l.close?.today, l.close?.total, status?.integrations?.body?.holes, status?.integrations?.body?.cocks], pregBook.streaming(), status?.avatar_name]);
    // A redraw would close a list that is open.
    if (key === shape || (!now && listOpen($('tab-body')))) return;
    shape = key;
    keepFocus($('tab-body'), () => redraw(i, l, all, here, known, list));
  }

  function redraw(i, l, all, here, known, list) {
    const bodies = i.adult.bodies, old = before();

    const name = (id) => (id === avId() && avatarNow().name) || bodies[id]?.name || seen.get(id)?.name || 'Unnamed avatar';
    const pick = el('select', { id: 'body-pick', 'aria-label': 'Avatar', onchange: (e) => { picked = e.target.value; part = ''; e.target.blur(); draw(true); } },
      ...all.map((id) => el('option', { value: id }, id === worn() ? `${name(id)} (worn now)` : name(id))));
    pick.value = picked;
    $('body-avatar').replaceChildren(...(all.length ? [pick] : [el('p', { class: 'hint' }, 'Put on an avatar, or add one.')]));
    const species = bodies[picked]?.species ?? 'humanoid';
    $('body-figure').replaceChildren(figure(species, list, buildOf(i), !!bodies[picked]?.hyper));
    $('body-note').textContent = here ? (part ? PARTS[part] : 'Pick a part.') : old ? `Last worn ${ago(old.at)}.` : picked ? 'Wear it once to see what its body holds.' : '';

    const about = card(el('div', { class: 'row head' }, 'About this avatar'),
      ...(picked ? bodyRows(i, l, cock(i), picked, name(picked), here) : [el('p', { class: 'hint foot-note' }, 'Put on an avatar to pick its species.')]),
      ...(picked ? figureRows(i, picked, name(picked)) : []),
      picked && !here && (bodies[picked] || old) && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Not wearing it any more?'), el('button', { class: 'small', onclick: () => { const id = picked; picked = ''; seen.delete(id); invoke('forget_body', { id }).catch(() => {}); if (bodies[id]) saveInteg((n) => { delete n.adult.bodies[id]; }); else draw(true); } }, 'Remove')),
      known && l.sps?.tall && line('Height', `${num.format(l.sps.tall)} m`));
    const parts = known ? list.map((s) => ({ ...s, rows: ROWS[s.id](i).filter(Boolean) })).filter((s) => s.rows.length || s.id === part).map((s) => {
      const c = card(el('div', { class: 'row head' }, PARTS[s.id]), ...(s.rows.length ? s.rows : quiet(s)));
      c.dataset.part = s.id;
      if (part === s.id) c.classList.add('on');
      return c;
    }).sort((a, b) => b.classList.contains('on') - a.classList.contains('on')) : part ? [awayCard()] : [];
    const sizes = known ? [sizesCard(i, here)] : [], first = parts.some((c) => c.dataset.part === part);
    if (part && !first) sizes[0]?.classList.add('on');
    $('body-parts').replaceChildren(...(first ? [...parts, ...sizes, about] : part ? [...sizes, ...parts, about] : [about, ...sizes, ...parts]));
  }

  function open() {
    shape = '';
    draw(true);
  }

  function wire() {
    $('body-add').addEventListener('click', async () => {
      const a = await addBody();
      if (a) { picked = a; part = ''; draw(true); }
    });
  }

  return { draw, open, wire };
})();
