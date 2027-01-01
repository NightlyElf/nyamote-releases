// Body: each avatar's species, and what its body holds right now, beside a plain figure, or the wearer's own avatar
// (model.js), with a marker for each part. The markers are always there; an integration that is on adds its lines to the parts it is about. Nothing here leaves this PC. Uses the helpers of app.js, which runs after this file.
'use strict';

const bodyPage = (() => {
  const PARTS = { chest: 'Breasts', belly: 'Belly', butt: 'Butt', thighs: 'Thighs', cock: 'Cock', balls: 'Balls', pussy: 'Pussy' };
  /** As the bridge calls them. */
  const SIZE = { chest: 'breasts', belly: 'belly', butt: 'butt', thighs: 'thighs', cock: 'cock', balls: 'balls' };
  /** The kinds of vore that make a part grow. */
  const VORES = { chest: ['breast'], belly: ['oral', 'anal'], balls: ['cock'] };
  /** The kinds that a part tells about. The butt is only the way in: it doesn't grow, the belly does. */
  const TELLS = { ...VORES, butt: ['anal'] };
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
  /** The avatars our Unity package put on this PC, when that was asked, and the one that is drawn now. */
  let models = new Map();
  let modelsAt = 0;
  const MODELS_EVERY = 3000;
  let avatar = null;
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

  /** The ring and dot of a part, around 0, 0. */
  function marker(p, hyper) {
    const r = 9 + p.grown / 20 * (hyper ? 1.6 : 1), choose = () => {
      part = part === p.id ? '' : p.id;
      draw(true);
      // Its card is the first one, which may be out of sight.
      if (part) $('body-parts').firstElementChild?.scrollIntoView({ block: 'nearest' });
    };
    const g = svg('g', { class: `spot${part === p.id ? ' on' : ''}`, 'data-part': p.id, tabindex: '0', role: 'button', 'aria-pressed': String(part === p.id), 'aria-label': `${PARTS[p.id]}, ${p.pct}%` },
      svg('circle', { r: 16, class: 'hit' }), svg('circle', { r, class: 'ring' }),
      svg('circle', { r, class: 'full', pathLength: 100, 'stroke-dasharray': `${p.pct} 100`, transform: 'rotate(-90)' }),
      svg('circle', { r: 4, class: 'dot' }));
    g.addEventListener('click', choose);
    g.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); choose(); } });
    return g;
  }

  function figure(species, spots, build, hyper) {
    const grown = Object.fromEntries(Object.keys(PARTS).map((id) => [id, (spots.find((p) => p.id === id)?.grown ?? 0) / 100 * (hyper ? HYPER : 1)]));
    // Some species have a picture of their own for each build; the others are reshaped.
    const look = looks(build), own = FIGURES[`${species}_${look}`];
    // The same scale for every size: a hyper figure grows into the card's margins instead of shrinking to fit.
    const s = svg('svg', { viewBox: '0 -34 240 494', class: 'figure', role: 'group', 'aria-label': 'Body' });
    s.append(svg('path', { d: shaped(own ?? FIGURES[species] ?? FIGURES.humanoid, grown, own ? BUILD.plain : BUILD[look] ?? BUILD.plain), class: 'fig', 'fill-rule': 'evenodd', 'aria-hidden': 'true' }));
    for (const p of spots) {
      const g = marker(p, hyper);
      g.setAttribute('transform', `translate(${(build === 'both' ? SPOT_BOTH : SPOT)[p.id].join(' ')})`);
      s.append(g);
    }
    return s;
  }

  // --- the wearer's own avatar ---

  /** Where the markers below the belly are, from between the legs, in lengths of the torso. */
  const BELOW = { cock: [0, .06], balls: [0, -.18], pussy: [0, 0] }, BELOW_BOTH = { cock: [0, .1], balls: [-.17, -.12], pussy: [.17, -.12] };

  function dropModel() {
    avatar?.view?.drop();
    avatar = null;
  }

  /** The model of the picked avatar, loaded when it isn't yet. Never while streaming: people know avatars by sight. */
  function ownModel(i) {
    const at = models.get(picked)?.at;
    if (at === undefined || i.adult.bodies[picked]?.model === false || pregBook.streaming()) { dropModel(); return null; }
    if (avatar?.id === picked && avatar.at === at) return avatar;
    dropModel();
    const mine = avatar = { id: picked, at, view: null, error: '', box: el('div', { class: 'model-box' }), place: () => {} };
    const fail = (e) => { if (avatar === mine) { Object.assign(mine, { view: null, error: String(e?.message ?? e) }); draw(true); } };
    invoke('model', { id: picked }).then((data) => model3d.open(data, { moved: () => mine.place(), lost: () => fail('The model can\'t be drawn right now.'), picked: touched })).then((view) => {
      if (avatar !== mine) return view.drop();
      mine.view = view;
      mine.box.replaceChildren(view.canvas);
      draw(true);
    }).catch(fail);
    return mine;
  }

  /** A press on a part of the model that only picks it. */
  function touched(zone) {
    const id = zone === 'groin' ? ['cock', 'pussy'].find((x) => document.querySelector(`.pins .spot[data-part=${x}]`)) : zone;
    if (id && id !== part) { part = id; draw(true); $('body-parts').firstElementChild?.scrollIntoView({ block: 'nearest' }); }
  }

  /** What the game and the other systems do now, for the model to follow. Not for an avatar that isn't worn. */
  function follow(i, here) {
    const view = avatar?.view;
    if (!view?.joined) return;
    view.lively = i.adult.bodies[picked]?.lively !== false;
    const l = live(), p = i.adult.pregnancy.enabled ? preg() : null, counted = (kind) => (here && l.counters?.find((c) => c.kind === kind)?.session) || 0;
    view.tell({ week: p?.pregnant ? pregPage.weekOf(p) : 0, movement: here && p?.pregnant ? p.movement ?? 0 : 0, pats: counted('headpat'), boops: counted('boop'),
      inside: here && (l.vore?.inside ?? []).some((x) => vores(i, 'belly').includes(x.kind)) });
  }

  /** The value a marker tells on the model. A plain size says nothing that the model doesn't show, and arousal is told once. */
  const label = (i, s, list) => facts(i, s).find((x) => !x.startsWith('Size ') && !x.endsWith(' 0%') && !(s.id === 'pussy' && list.some((o) => o.id === 'cock') && x.startsWith('Arousal'))) ?? '';

  /** The model where the figure stands, with the markers over it. */
  function ownFigure(i, mine, list, build, hyper) {
    const { view, box } = mine, pins = svg('svg', { class: 'figure pins', role: 'group', 'aria-label': 'Body' });
    box.classList.toggle('short', !!part && !ZOOM[part]);
    box.classList.toggle('near', !!ZOOM[part]);
    if (view) {
      const size = (id) => {
        const s = list.find((x) => x.id === id), k = (s?.grown ?? 0) / 100 * (hyper ? HYPER : 1);
        // Without a slider it has what it had in Unity.
        return s && s.size !== null ? k : Math.max(k, view.rest[id]);
      };
      view.canvas.setAttribute('aria-label', ZOOM[part] ? `Your avatar, ${PARTS[part].toLowerCase()} from near` : 'Your avatar');
      view.show(Object.fromEntries(Object.keys(ZOOM).map((id) => [id, size(id)])), part, !mine.shown);
      mine.shown = true;
      const marks = list.map((p) => [marker(p, hyper), p.id]), had = mine.pcts ?? {};
      for (const [g, id] of marks) {
        const s = list.find((x) => x.id === id), words = label(i, s, list), full = g.querySelector('.full'), left = ['butt', 'thighs', 'balls'].includes(id);
        // No words from near: they stand below the model then.
        if (words && !ZOOM[part]) g.append(svg('text', { x: left ? -20 : 20, y: 4, 'text-anchor': left ? 'end' : 'start', 'aria-hidden': 'true' }, words));
        // The ring goes on from where it was.
        if (had[id] !== undefined && had[id] !== s.pct) { const to = full.getAttribute('stroke-dasharray'); full.setAttribute('stroke-dasharray', `${had[id]} 100`); requestAnimationFrame(() => requestAnimationFrame(() => full.setAttribute('stroke-dasharray', to))); }
      }
      mine.pcts = Object.fromEntries(list.map((s) => [s.id, s.pct]));
      pins.append(...marks.map(([g]) => g));
      mine.place = () => {
        for (const [g, id] of marks) {
          const at = ZOOM[id] ? view.where(id) : view.where('groin', (build === 'both' ? BELOW_BOTH : BELOW)[id]);
          if (!at) continue;
          g.setAttribute('transform', `translate(${at.map((v) => v.toFixed(1)).join(' ')})`);
          // Words that wouldn't fit go to the other side.
          const words = g.querySelector('text');
          if (!words) continue;
          const room = 24 + words.textContent.length * 7, before = words.getAttribute('text-anchor') === 'end', left = before ? at[0] > room || at[0] > view.canvas.clientWidth / 2 : at[0] + room > view.canvas.clientWidth && at[0] > room;
          if (left !== before) { words.setAttribute('text-anchor', left ? 'end' : 'start'); words.setAttribute('x', left ? -20 : 20); }
        }
      };
      mine.place();
    }
    box.querySelector('.pins')?.remove();
    box.append(pins);
    // Put back only when it is gone, so turning it isn't cut off.
    if (!box.isConnected) $('body-figure').replaceChildren(box);
  }

  // --- the close-up ---

  /** What the close-up looks at: how far down the part is. The others have no picture, only a gauge. */
  const ZOOM = { chest: 146, belly: 204, butt: 246, thighs: 292 };
  const GLIDE = 500;
  let zoom = null;

  /** The few words on the close-up, of what is on for this part. No names: they could be on a stream. */
  function facts(i, s) {
    const l = live(), kinds = vores(i, s.id), all = (l.vore?.inside ?? []).filter((p) => kinds.includes(p.kind)).length;
    const p = s.id === 'belly' && i.adult.pregnancy.enabled ? preg() : null, below = s.id === 'cock' || s.id === 'pussy', heat = below && l.kink?.heat && kink(i, 'heat');
    const hot = below ? arousal(i) : null, blown = swell(i, { chest: 'breasts', belly: 'belly', balls: 'balls' }[s.id]);
    return [p?.pregnant && `Week ${Math.floor(pregPage.weekOf(p))}`, all > 0 && `${all} inside`, hot !== null && `Arousal ${hot}%`, heat && (heat.rut ? 'In rut' : 'In heat'),
      s.id === 'chest' && kink(i, 'milk') && `Milk ${l.kink.milk ?? 0}%`, s.id === 'balls' && cock(i) && `Full ${i.adult.sps.recover ? l.sps?.full ?? 0 : 100}%`,
      blown > 0 && `Inflated ${blown}%`, !p?.pregnant && (s.size !== null || s.grown > 0) && `Size ${Math.round(s.grown || s.size || 0)}%`].filter(Boolean).slice(0, 3);
  }

  /** The picked part from near: a dressed character from the side, or a gauge on what the species is made of. Never nude or a drawn sexual part. */
  function closeup(i, species, list, build, hyper, known, model) {
    const box = $('body-close'), s = list.find((x) => x.id === part), says = s ? known ? facts(i, s) : ['Wear this avatar once to see it.'] : [];
    if (s && model && ZOOM[part]) {
      // The model itself shows it from near.
      cancelAnimationFrame(zoom?.frame);
      zoom = null;
      box.hidden = !says.length;
      box.replaceChildren(el('div', { class: 'close-words' }, ...says.map((w) => el('span', {}, w))));
      return;
    }
    const key = JSON.stringify([picked, part, species, build, hyper, known]);
    box.hidden = !s;
    if (!s) { cancelAnimationFrame(zoom?.frame); zoom = null; box.replaceChildren(); return; }
    const to = { full: s.pct };
    for (const id of Object.keys(ZOOM)) to[id] = (list.find((x) => x.id === id)?.grown ?? 0) / 100 * (hyper ? HYPER : 1);
    const old = zoom?.key === key ? zoom : null;
    if (!old) {
      cancelAnimationFrame(zoom?.frame);
      zoom = { key, now: to, to, frame: 0, ...closeView(species, build, hyper) };
      box.replaceChildren(zoom.view, zoom.words);
      zoom.paint(to);
    } else if (JSON.stringify(old.to) !== JSON.stringify(to)) {
      cancelAnimationFrame(old.frame);
      Object.assign(old, { from: old.now, to, at: performance.now() });
      const step = (t) => {
        const k = matchMedia('(prefers-reduced-motion: reduce)').matches ? 1 : Math.min(1, Math.max(0, (t - old.at) / GLIDE)), e = 1 - (1 - k) ** 3;
        old.now = Object.fromEntries(Object.keys(to).map((n) => [n, old.from[n] + (to[n] - old.from[n]) * e]));
        old.paint(old.now);
        if (k < 1) old.frame = requestAnimationFrame(step);
      };
      old.frame = requestAnimationFrame(step);
    }
    zoom.view.setAttribute('aria-label', [ZOOM[part] ? `${PARTS[part]} from the side` : PARTS[part], ...says].join(', '));
    zoom.view.classList.toggle('hot', known && (part === 'cock' || part === 'pussy') && (arousal(i) > 0 || !!(kink(i, 'heat') && live().kink?.heat)));
    zoom.words.replaceChildren(...says.map((w) => el('span', {}, w)));
  }

  /** What a figure without a build has less of than the female picture it borrows: chest and butt. */
  const LESS = [6, 3];
  const sides = new Map();
  /** The painted character from the side, always dressed, and where its edges are (sides.js). */
  function sideOf(species, build) {
    const name = `${species}-${build === 'male' ? 'male' : 'female'}`;
    if (!sides.has(name)) {
      const img = new Image(), s = { ...SIDES[name], px: null };
      s.ready = new Promise((ok) => { img.onload = () => {
        const c = document.createElement('canvas'), g = c.getContext('2d', { willReadFrequently: true });
        [c.width, c.height] = [img.width, img.height];
        g.drawImage(img, 0, 0);
        s.px = g.getImageData(0, 0, c.width, c.height);
        ok();
      }; });
      img.src = `sides/${name}.webp`;
      sides.set(name, s);
    }
    return sides.get(name);
  }

  /** Paints the character with this much more of each part, 0 to 1 (more when hyper): the picture itself is pulled outwards there. */
  function stretch(g, side, build, grown, [x0, y0, w]) {
    // Past 100% (hyper) it grows slower and rounder, so it never ends in a point.
    const n = Object.fromEntries(Object.entries(grown).map(([k, v]) => [k, v > 1 ? 1 + (v - 1) * .5 : v]));
    const { width: W, height: H } = g.canvas, { data, width: iw, height: ih } = side.px, per = iw / SIDES.wide, out = g.createImageData(W, H), o = out.data, [cy, by, ty] = side.at;
    const near = (y, at, up, down, big) => Math.exp(-((Math.abs(y - at) / ((y < at ? up : down) * (1 + .3 * Math.max(big, 0) + .5 * Math.max(big - 1, 0)))) ** (2.5 + Math.max(big - 1, 0))));
    const less = build === 'plain' ? LESS : [0, 0], edge = (list, y) => {
      const k = Math.min(list.length - 1.001, Math.max(0, (y - SIDES.top) / SIDES.step)), i = Math.floor(k);
      return list[i] + (list[i + 1] - list[i]) * (k - i);
    };
    // Where a point came from: d is how far out it is now, e the edge in the picture, m how far that moved.
    const from = (d, e, m) => (d >= e + m ? d - m : m === 0 ? d : d - m * (d / (e + m)) ** (m > 0 ? Math.max(1, Math.min(1.4, .8 * (e + m) / m)) : 1.4));
    for (let r = 0; r < H; r++) {
      const y = y0 + r / W * w, chest = near(y, cy, 20, 14, n.chest), belly = near(y, by, 26, 23, n.belly), butt = near(y, ty, 20, 18, n.butt), leg = 9 * n.thighs * near(y, 296, 30, 34, n.thighs - 1);
      // A bigger belly is also taller, so what is painted on it keeps its shape.
      const sy = y - (y - by) * .3 * Math.min(1, n.belly) * belly, front = edge(side.front, sy), back = edge(side.back, sy);
      const more = Math.max(3 - front, (20 * n.chest - less[0]) * chest + 26 * n.belly * belly + leg), behind = Math.max(3 - back, (20 * n.butt - less[1]) * butt + leg);
      const v = Math.min(ih - 1.001, Math.max(0, (sy - SIDES.top) * per)), v0 = Math.floor(v), fv = v - v0;
      for (let q = 0; q < W; q++) {
        const x = x0 + q / W * w - 120, s = x >= 0 ? from(x, front, more) : -from(-x, back, behind);
        const u = Math.min(iw - 1.001, Math.max(0, (s + SIDES.wide / 2) * per)), u0 = Math.floor(u), fu = u - u0, a = (v0 * iw + u0) * 4, b = a + iw * 4, z = (r * W + q) * 4;
        for (let c = 0; c < 3; c++) o[z + c] = (data[a + c] * (1 - fu) + data[a + 4 + c] * fu) * (1 - fv) + (data[b + c] * (1 - fu) + data[b + 4 + c] * fu) * fv;
        o[z + 3] = 255;
      }
    }
    g.putImageData(out, 0, 0);
  }

  function closeView(species, build, hyper) {
    const y = ZOOM[part], w = hyper ? 210 : 135, h = w * .62, words = el('div', { class: 'close-words' });
    if (y) {
      const side = sideOf(species, build), wide = Math.round(306 * Math.min(2, Math.max(1, devicePixelRatio || 1)));
      const view = el('canvas', { class: 'close', role: 'img', width: wide, height: Math.round(wide * .62) }), g = view.getContext('2d'), box = [120 - w / 2, y - h / 2, w];
      let last;
      side.ready.then(() => stretch(g, side, build, last, box));
      return { view, words, paint: (n) => { last = n; if (side.px) stretch(g, side, build, n, box); } };
    }
    const skin = (attrs) => svg('image', { href: `skins/${species}.webp`, preserveAspectRatio: 'xMidYMid slice', ...attrs });
    const view = svg('svg', { viewBox: '0 0 170 105.4', class: 'close', role: 'img' });
    const at = { cx: 85, cy: 52.7, r: 38 }, ring = svg('circle', { ...at, class: 'full', pathLength: 100, transform: 'rotate(-90 85 52.7)' }), num = svg('text', { x: 85, y: 53, class: 'pct' });
    view.append(svg('defs', {}, svg('clipPath', { id: 'close-cut' }, svg('circle', { ...at, r: 35 }))), svg('g', { 'clip-path': 'url(#close-cut)' }, skin({ x: 32, y: 0, width: 106, height: 106 })),
      svg('circle', { ...at, r: 17, class: 'plate' }), svg('circle', { ...at, class: 'track' }), ring, num);
    return { view, words, paint: (n) => { ring.setAttribute('stroke-dasharray', `${n.full} 100`); num.textContent = `${Math.round(n.full)}%`; } };
  }

  // --- the parts ---

  const preg = () => live().pregnancy ?? live().preg?.kept ?? null;
  const vores = (i, id) => ((i.adult.vore.enabled && TELLS[id]) || []).filter((k) => i.adult.vore[k]?.on);
  /** How big they make it: the biggest counts, as on the avatar. */
  const voreSize = (i, id) => Math.max(0, ...(live().vore?.ways ?? []).filter((w) => vores(i, id).includes(w.kind)).map((w) => w.size));

  /** A part of Kinks, when it is on. */
  const kink = (i, part) => i.adult.kink?.enabled && i.adult.kink[part]?.on ? i.adult.kink[part] : null;
  const swell = (i, part) => kink(i, 'swell')?.[part] ? (live().kink?.swell ?? []).find((s) => s.part === part)?.pct ?? 0 : null;
  const arousal = (i) => i.adult.arousal?.enabled && live().arousal?.found ? live().arousal.pct : null;

  /** Every part, with how full each one is. Without a cock, one marker for the pussy instead of two; all three when picked. */
  function spots(i, here) {
    const l = live(), size = (id) => voreSize(i, id);
    const slider = (id) => (here ? l.body?.shape ?? [] : []).find((x) => x.part === SIZE[id]);
    const p = i.adult.pregnancy.enabled ? preg() : null;
    const held = (...all) => (here ? Math.min(100, Math.max(0, ...all.map((x) => x ?? 0))) : 0);
    const week = p?.pregnant ? pregPage.weekOf(p) : 0;
    const grows = held(size('belly'), Math.round(week / 40 * 100));
    const both = buildOf(i) === 'both', female = buildOf(i) === 'female', pussy = { id: 'pussy', pct: held(arousal(i)) };
    const below = hasCock(i) || (!female && (vores(i, 'balls').length || slider('balls')))
      ? [{ id: 'cock', pct: held(arousal(i)) }, { id: 'balls', pct: held(size('balls'), cock(i) ? l.sps?.full : 0, swell(i, 'balls')) }, ...(both ? [pussy] : [])]
      : [pussy];
    return [
      { id: 'chest', pct: held(size('chest'), kink(i, 'milk') && l.kink?.milk, swell(i, 'breasts')) },
      { id: 'belly', pct: held(grows, swell(i, 'belly')) },
      { id: 'butt', pct: held(size('butt')) }, { id: 'thighs', pct: 0 }, ...below,
    ].map((s) => {
      // How big it is on the avatar; the ring shows that too when nothing fills the part.
      const at = slider(s.id)?.pct ?? 0, grown = s.id === 'belly' ? held(at, grows, swell(i, 'belly')) : s.id === 'chest' ? held(at, size('chest'), swell(i, 'breasts')) : at;
      return { ...s, grown, size: slider(s.id)?.pct ?? null, pct: s.pct || at };
    });
  }

  function voreRows(i, id) {
    const kinds = vores(i, id);
    if (!kinds.length) return [];
    const all = (live().vore?.inside ?? []).filter((p) => kinds.includes(p.kind));
    return [bar('Size', voreSize(i, id)), line('Inside', all.length ? all.map((p) => (p.name ? pregBook.who(p.name) : 'Someone')).join(', ') : 'Nobody'),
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

  /** Plugs whose name says they are something else. */
  function plugRows(i) {
    const other = i.adult.sps.enabled && picked === avId() ? status.integrations?.body?.plugs ?? [] : [];
    return other.length ? [advanced('body-plugs', false, ...other.map((plug) => toggle(plug, 'This is my cock.', false, (n) => {
      const x = n.adult.bodies[picked] = { ...NEW_BODY, ...n.adult.bodies[picked], name: n.adult.bodies[picked]?.name || avatarNow()?.name || '' };
      x.cocks = { ...x.cocks, [plug]: 'on' };
    })))] : [];
  }

  /** Each cock found on the avatar: whether it is on, how full it is and what it did. */
  function cockRows(i) {
    const all = i.adult.sps.enabled && picked === avId() ? status.integrations?.body?.cocks ?? [] : [];
    if (!all.length) return plugRows(i);
    const now = new Map((live().sps?.cocks ?? []).map((c) => [c.name, c])), past = new Map(sums?.cocks ?? []), t = sums?.total ?? {};
    return [all.length > 1 && line('Found', `${all.length} cocks`),
      ...all.flatMap(({ name, set, on }) => {
        const c = now.get(name), s = past.get(name);
        return [selectRow([name, ''], set ?? '', [['', `Automatic${on === null ? '' : on ? ': on' : ': off'}`], ['on', 'Always on'], ['off', 'Never on']], (n, v) => {
          const x = n.adult.bodies[picked] = { ...NEW_BODY, ...n.adult.bodies[picked], name: n.adult.bodies[picked]?.name || avatarNow()?.name || '' };
          x.cocks = { ...x.cocks };
          if (v) x.cocks[name] = v; else delete x.cocks[name];
        }), c && (set === 'on' || on !== false) && bar('Full', i.adult.sps.recover ? c.full : 100, pregPage.volume(c.shot)),
        s?.total.came > 0 && line('Came', `${s.today.came} today, ${count(s.total.came, 'time', 'times')} in all, ${pregPage.volume(s.total.ml)}`)];
      }),
      ...plugRows(i), t.cocks_ms > 0 && line('Two in at once', span(t.cocks_ms)), t.pair_ms > 0 && line('In two people at once', span(t.pair_ms)),
      all.length > 1 && el('p', { class: 'hint foot-note' }, 'Each finishes by itself. Saying it makes all that are on cum.')];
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
      toggle('Hyper sizes', 'The figure grows much further with your sliders.', !!b?.hyper, set('hyper')), ...(cock(i) ? [] : plugRows(i)), ...modelRows(i, id, set)];
  }

  function modelRows(i, id, set) {
    const m = models.get(id);
    if (!m) return [];
    return [toggle('Model', pregBook.streaming() ? 'Hidden while you stream.' : 'Your own avatar instead of the figure.', i.adult.bodies[id]?.model !== false, set('model')),
      avatar?.view && id === picked && (avatar.view.joined ? toggle('Lively', 'It moves, and reacts when you touch it.', i.adult.bodies[id]?.lively !== false, set('lively')) : el('p', { class: 'hint' }, 'Send it again from Unity to bring it to life.')),
      el('div', { class: 'row' }, el('span', { class: 'dim' }, `Sent ${ago(m.at)}`), el('button', { class: 'small', onclick: () => removeModel(id) }, 'Remove'))].filter(Boolean);
  }

  async function removeModel(id) {
    try { await invoke('remove_model', { id }); models.delete(id); } catch { /* It stays in the list. */ }
    draw(true);
  }

  /** How big each part is on the avatar, and the slider that says so. */
  function sizesCard(i, here) {
    const found = live().body?.shape ?? [], mine = i.adult.bodies[picked] ?? {}, vore = i.adult.vore;
    let gone = false;
    return card(el('div', { class: 'row head' }, 'Sizes'), ...Object.keys(SIZE).map((id) => {
      const s = found.find((x) => x.part === SIZE[id]), pick = (id === 'balls' ? mine.balls_param : mine.sliders?.[SIZE[id]]) ?? '';
      // Picked in the Vore settings before sliders were only picked here. A new pick takes its place.
      const kinds = VORES[id] ?? [], old = kinds.map((k) => vore[k].slider).find((x) => x && x === s?.slider), own = pick || old || '';
      gone ||= here && !!pick && pick !== NOTHING && !s;
      const save = (v) => saveInteg((n) => {
        const x = n.adult.bodies[picked] = { ...NEW_BODY, ...n.adult.bodies[picked], name: n.adult.bodies[picked]?.name || avatarNow()?.name || '' };
        if (id === 'balls') x.balls_param = v.slice(0, 128);
        else x.sliders = { ...x.sliders, [SIZE[id]]: v.slice(0, 128) };
        if (s && kinds.length) for (const k of kinds) n.adult.vore[k].slider = '';
      });
      return el('div', { class: `row body-size${part === id ? ' on' : ''}`, 'data-size': id }, el('span', { class: 'dim' }, PARTS[id]), el('b', {}, s ? `${s.pct}%` : '-'),
        picked === avId() && pickButton(own, s ? `Automatic: ${s.slider}` : 'Automatic: none found', { title: `Slider for your ${PARTS[id].toLowerCase()}`, auto: 'Find it on the avatar', none: true, fits: (p) => p.kind === 'float' && (p.writable || !vore.enabled) }, save));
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

  /** Which avatars have a model. Asked again now and then, as Unity can send one at any time. */
  async function loadModels() {
    if (Date.now() - modelsAt < MODELS_EVERY) return;
    modelsAt = Date.now();
    try {
      const all = new Map((await invoke('models') ?? []).map((m) => [m.id, m])), news = JSON.stringify([...all]) !== JSON.stringify([...models]);
      models = all;
      if (news) draw();
    } catch { /* The figure shows then. */ }
  }

  function draw(now = false) {
    if (!integ) return;
    const i = integ, on = has(i);
    $('body-tab').hidden = !on;
    // Away from the page it holds no memory of the graphics card: the game needs that.
    if ($('tab-body').hidden) return dropModel();
    if (!on) return showTab('integrations');
    if (i.adult.sps.enabled) loadSums();
    loadSeen(i);
    loadModels();
    const bodies = i.adult.bodies, all = [...new Set([avId(), ...seen.keys(), ...Object.keys(bodies), ...models.keys()].filter(Boolean))];
    if (!all.includes(picked)) picked = all[0] ?? '';
    // Known: worn now, or seen before.
    const here = !!picked && picked === worn(), old = before(), known = here || !!old, l = live(), list = spots(i, known);
    if (part && !list.some((s) => s.id === part)) part = '';
    const key = JSON.stringify([picked, part, all, bodies, i.adult.sps, i.adult.vore, i.adult.pregnancy.enabled, list, i.robot, i.counters, i.adult.kink, i.adult.arousal, old && [old.name, ago(old.at)], known && [sums?.today, sums?.total, sums?.pussy, sums?.cock, sums?.cocks, l.sps?.cocks, l.kink?.milk_ml, l.kink?.milked_ml, l.kink?.heat, l.kink?.heat_until && Math.round((l.kink.heat_until - Date.now()) / 6e4), l.kink?.used, l.preg?.times, l.sps?.shot, l.sps?.tall, l.sps?.full, l.body, l.vore?.ways, l.vore?.boost,
      (l.vore?.inside ?? []).map((p) => [p.kind, p.name]), preg()?.pregnant, l.preg?.ml, l.preg?.others, l.close?.today, l.close?.total, status?.integrations?.body?.holes, status?.integrations?.body?.cocks], pregBook.streaming(), status?.avatar_name, models.get(picked) && [models.get(picked).at, ago(models.get(picked).at), !!avatar?.view, avatar?.error]]);
    follow(i, here);
    // A redraw would close a list that is open.
    if (key === shape || (!now && listOpen($('tab-body')))) return;
    shape = key;
    keepFocus($('tab-body'), () => redraw(i, l, all, here, known, list));
  }

  function redraw(i, l, all, here, known, list) {
    const bodies = i.adult.bodies, old = before();

    const name = (id) => (id === avId() && avatarNow().name) || bodies[id]?.name || seen.get(id)?.name || models.get(id)?.name || 'Unnamed avatar';
    const pick = el('select', { id: 'body-pick', 'aria-label': 'Avatar', onchange: (e) => { picked = e.target.value; part = ''; e.target.blur(); draw(true); } },
      ...all.map((id) => el('option', { value: id }, id === worn() ? `${name(id)} (worn now)` : name(id))));
    pick.value = picked;
    $('body-avatar').replaceChildren(...(all.length ? [pick] : [el('p', { class: 'hint' }, 'Put on an avatar, or add one.')]));
    const species = bodies[picked]?.species ?? 'humanoid';
    const build = buildOf(i), hyper = !!bodies[picked]?.hyper, mine = ownModel(i), model = !!mine && !mine.error;
    if (model) ownFigure(i, mine, list, build, hyper);
    else $('body-figure').replaceChildren(figure(species, list, build, hyper));
    closeup(i, species, list, build, hyper, known, model);
    follow(i, here);
    $('body-note').textContent = mine?.error ? mine.error : here ? (part ? PARTS[part] : `Pick a part.${models.has(picked) || pregBook.streaming() ? '' : ' Send your avatar from Unity to see it here.'}`) : old ? `Last worn ${ago(old.at)}.` : picked ? 'Wear it once to see what its body holds.' : '';

    const about = card(el('div', { class: 'row head' }, 'About this avatar'),
      ...(picked ? bodyRows(i, l, cock(i), picked, name(picked), here) : [el('p', { class: 'hint foot-note' }, 'Put on an avatar to pick its species.')]),
      ...(picked ? figureRows(i, picked, name(picked)) : []),
      picked && !here && (bodies[picked] || old || models.has(picked)) && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Not wearing it any more?'), el('button', { class: 'small', onclick: () => { const id = picked; picked = ''; seen.delete(id); invoke('forget_body', { id }).catch(() => {}); if (models.delete(id)) invoke('remove_model', { id }).catch(() => {}); if (bodies[id]) saveInteg((n) => { delete n.adult.bodies[id]; }); else draw(true); } }, 'Remove')),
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
