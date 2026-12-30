// The Pregnancy page: where it is now, with a picture (pregbook.js has the rest). The pictures are Nyamote's own, in two
// styles: womb/anime (the same as on the panels' womb card, web/src/lib/components/PregArt.svelte) and womb/cut.
// Loaded before app.js; everything it uses from there is only touched once the window runs.
'use strict';

const pregPage = (() => {
  // --- pictures -------------------------------------------------------------
  // The eggs: the same as web/src/lib/eggs.ts, where it is explained.
  const WOMB = { out: [[49.4,10.1], [40.6,11.8], [31.1,17], [23.4,25.1], [18.2,35.4], [15.8,47.1], [16.6,58.9], [20.3,70.1], [26.5,79.3], [34.9,86.1], [44.2,89.6], [51.3,90.1], [60.4,88.2], [69.4,83.1], [76.6,75], [81.8,64.7], [83.9,53], [83.2,41.2], [79.4,30.1], [73.2,20.8], [64.3,14], [54.8,10.5], [51.2,10.1]], mid: 49.9, deep: 30, tilt: 0.42, steep: 0.4 };
  const CUT = { out: [[47.6,7.8], [39.6,9.1], [29.9,13], [24.3,19.1], [21.8,26.8], [22.4,35.5], [25.6,44.3], [31.7,52.7], [39,59.7], [46.6,64.7], [49.5,67.2], [49.9,67.7], [50.9,66.3], [57,62.4], [64.1,56.3], [71,48.7], [75.8,39.9], [77.8,31.1], [76.8,22.8], [72.6,15.8], [64.9,10.8], [54.3,8.2], [49.7,7.8]], mid: 49.8, deep: 24, tilt: 0.42, steep: 0.4 };
  const NEST = { out: [[20, 61], [23, 48], [31, 38], [40, 32], [49, 30], [58, 32], [67, 38], [75, 48], [78, 61], [76.6, 64.6], [72.5, 67.8], [66, 70.3], [58, 71.9], [49, 72.5], [40, 71.9], [32, 70.3], [25.5, 67.8], [21.4, 64.6]], mid: 49, deep: 26, tilt: 0.36, steep: 0.5 };
  const MOST = 40;
  const WIDE = 0.83, LONG = 1.4;
  const BED = { out: [[13, 66], [14, 40], [24, 22], [50, 14], [76, 22], [86, 40], [87, 66], [82, 73], [69, 78.5], [50, 80.5], [31, 78.5], [18, 73]], mid: 50, deep: 20, tilt: 0.4, steep: 0.3, flat: 66 };
  const thick = (week) => 1 + Math.min(1, week / 20) * 2;
  const top = (b) => Math.min(...b.out.map((p) => p[1]));
  const tall = (b) => Math.max(...b.out.map((p) => p[1])) - top(b);
  function level(count, week, b) {
    const near = week < 12 ? week / 48 : 0.25 + 0.75 * Math.min(1, (week - 12) / 28);
    return top(b) + tall(b) * (1 - 0.8 * near * (0.7 + 0.3 * Math.min(1, count / 12)));
  }
  function edge(b, x) {
    let lo = Infinity, hi = -Infinity;
    b.out.forEach(([x1, y1], i) => {
      const [x2, y2] = b.out[(i + 1) % b.out.length];
      if (x1 === x2 || x < Math.min(x1, x2) || x > Math.max(x1, x2)) return;
      const y = y1 + ((y2 - y1) * (x - x1)) / (x2 - x1);
      lo = Math.min(lo, y);
      hi = Math.max(hi, y);
    });
    return hi < lo ? null : [lo, hi];
  }
  const DOTS = Array.from({ length: 40 }, (_, i) => [Math.sqrt((i + 0.5) / 40), i * 2.4]).map(([r, a]) => [(r * Math.cos(a)) / 2, (r * Math.sin(a)) / 2]);
  function heap(n, h, b, roof, shows) {
    const edges = Array.from({ length: 201 }, (_, i) => edge(b, i / 2)), at = (x) => edges[Math.round(x * 2)];
    const floor = top(b) + tall(b), wide = Math.max(...b.out.map((p) => p[0])) - b.mid;
    const eggs = [];
    const seen = (e, all) => {
      const over = all.filter((o) => o !== e && o.z < e.z);
      return DOTS.filter(([u, v]) => {
        const x = e.s.x + u * e.s.h * WIDE * 0.75, y = e.s.y + v * e.s.h, w = at(x);
        return w && y > w[0] && y < w[1] && !over.some((o) => ((x - o.s.x) / (o.s.h * WIDE * 0.375)) ** 2 + ((y - o.s.y) / (o.s.h / 2)) ** 2 < 1);
      }).length / DOTS.length;
    };
    for (let i = 0; i < n; i++) {
      const size = h * (0.86 + ((i * 4 + 8) % 9) * 0.03), places = [];
      for (let r = -8; r <= 8; r++) {
        const z = (r / 8) * b.deep;
        for (let px = b.mid - wide; px <= b.mid + wide; px += 1) {
          const out = Math.hypot(px - b.mid, (z / b.deep) * wide), wall = at(b.mid + out);
          if (!wall || out > wide * 0.92) continue;
          const x = (px - b.mid) / 0.75;
          let y = floor - (floor - wall[1]) * b.steep - size * 0.46;
          for (let moved = true; moved;) {
            moved = false;
            for (const o of eggs) {
              const reach = ((size + o.h) / 2) * 0.93, k = reach ** 2 - ((x - o.x) ** 2 + (z - o.z) ** 2) / WIDE ** 2;
              if (k > 0 && Math.abs(y - o.y) < Math.sqrt(k) - 1e-6) {
                y = o.y - Math.sqrt(k);
                moved = true;
              }
            }
          }
          const far = (z / b.deep + 1) / 2, sh = size * (1.08 - 0.16 * far), sy = y - z * b.tilt;
          if (sy - sh / 2 < roof) continue;
          const s = { i, x: px, y: sy, h: sh, turn: ((i * 5 + 3) % 9) * 5.5 - 22, flip: i % 2 === 1, far };
          places.push([y - out * 0.12 + ((r * 7 + Math.round(px) * 3 + i * 5 + 90) % 11) * 0.12, { x, y, z, h: size, s }]);
        }
      }
      places.sort((p, q) => q[0] - p[0]);
      let least = -Infinity, next = null;
      for (const [v, e] of places) {
        if (v < least) break;
        if (seen(e, eggs.filter((o) => o.y > e.y)) < shows) continue;
        if (least < 0) least = v - size * 0.35;
        if (eggs.every((o) => seen(o, [...eggs, e]) >= shows) && seen(e, eggs) >= shows) {
          next = e;
          break;
        }
      }
      if (!next) return null;
      eggs.push(next);
    }
    return eggs.sort((p, q) => q.z - p.z).map((e) => e.s);
  }
  function fit(count, b, most, grown = 1) {
    const n = Math.min(count, MOST), roof = top(b) + tall(b) * (n <= 12 ? 0.25 : 0.12), least = n <= 5 ? 0.55 : n <= 12 ? 0.4 : 0.15;
    let full = most, shows = least;
    for (; !heap(n, full, b, roof, shows); shows *= n <= 12 ? 0.98 : 0.88) full *= n <= 12 ? 0.95 : 0.97;
    for (let h = full * grown; ; h *= 0.98, shows *= 0.95) {
      const eggs = heap(n, h, b, roof, shows);
      if (eggs) return eggs;
    }
  }
  const eggSpots = (count, week, b) =>
    fit(count, count > 12 ? { ...b, deep: b.deep * 0.5 } : b, tall(b) * 0.44, week < 12 ? 0.22 + week * 0.019 : 0.45 + 0.55 * Math.min(1, (week - 12) / 28));
  function on(s, x, y, k = 1) {
    const a = (s.turn * Math.PI) / 180, u = (x - s.x) / 0.75, v = y - s.y;
    return ((u * Math.cos(a) + v * Math.sin(a)) / (s.h * LONG * 0.5 * k)) ** 2 + ((v * Math.cos(a) - u * Math.sin(a)) / (s.h * 0.5 * k)) ** 2 < 1;
  }
  function points(s, dots) {
    const a = (s.turn * Math.PI) / 180;
    return dots.map(([u, v]) => [s.x + (u * LONG * Math.cos(a) - v * Math.sin(a)) * s.h * 0.75, s.y + (u * LONG * Math.sin(a) + v * Math.cos(a)) * s.h]);
  }
  const RIM = Array.from({ length: 24 }, (_, i) => [Math.cos((i * Math.PI) / 12) * 0.5, Math.sin((i * Math.PI) / 12) * 0.5]);
  function lay(n, h, b, roof) {
    const edges = Array.from({ length: 201 }, (_, i) => edge(b, i / 2)), at = (x) => edges[Math.round(x * 2)] ?? null;
    const wide = Math.max(...b.out.map((p) => p[0])) - b.mid, all = [];
    const free = (dots) => dots.filter(([x, y]) => !all.some((o) => on(o, x, y))).length / dots.length;
    for (let i = 0; i < n; i++) {
      const size = h * (0.76 + ((i * 4 + 8) % 9) * 0.04), tilt = (((i * 5 + 3) % 9) - 4) * 3.5, flip = i % 2 === 1;
      const face = DOTS.filter(([u]) => (flip ? u > 0.12 : u < -0.12));
      let best = -Infinity, next = null;
      for (let far = 0; far <= (all.length ? 1 : 0); far += 0.125) {
        const s = { i, x: 0, y: 0, h: size * (1.04 - 0.24 * far), turn: 0, flip, far };
        for (s.x = b.mid - wide; s.x <= b.mid + wide; s.x += 1) {
          const l = at(s.x - 6), r = at(s.x + 6);
          if (!l || !r) continue;
          s.turn = Math.max(-40, Math.min(40, ((Math.atan2(r[1] - l[1], 16) * 180) / Math.PI) * (1 - 0.5 * far) + tilt));
          s.y = 0;
          let low = Infinity, high = -Infinity;
          for (const [x, y] of points(s, RIM)) {
            const w = at(x);
            [low, high] = w ? [Math.min(low, w[1] - y), Math.max(high, w[0] - y)] : [-Infinity, Infinity];
            if (!w) break;
          }
          s.y = low - far * (b.flat ? (r[1] + l[1] - 2 * b.flat) * 0.9 : tall(b) * 0.55);
          if (s.y < high || s.y - s.h / 2 < roof) continue;
          if (far && !b.flat && !all.some((o) => points(s, [[-0.2, 0.4], [0.2, 0.4]]).every(([x, y]) => on(o, x, y, 1.05)))) continue;
          const side = Math.abs(Math.abs(s.x - b.mid) - 7) * 0.3;
          if (s.y + 14 - side <= best) continue;
          const shows = free(points(s, DOTS));
          if (free(points(s, face)) < 0.86 || shows < 0.5) continue;
          const good = s.y + shows * 14 - side;
          if (good > best) [best, next] = [good, { ...s }];
        }
      }
      if (!next) return null;
      all.push(next);
    }
    return all.reverse();
  }
  const biggest = new Map();
  function rest(count, b, most, grown = 1) {
    const n = Math.min(count, 8), roof = top(b) + tall(b) * 0.06;
    const key = `${n} ${b.mid} ${most}`;
    let full = biggest.get(key) ?? most;
    while (full > 1 && !lay(n, full, b, roof)) full *= 0.96;
    biggest.set(key, full);
    for (let h = full * grown; h > 0.5; h *= 0.97) {
      const all = lay(n, h, b, roof);
      if (all) return all;
    }
    return [];
  }
  const babySpots = (count, week, b) => rest(count, b, tall(b) * 0.5, 0.2 + 0.8 * Math.min(1, Math.max(0, week - 8) / 32) ** 0.9);
  const bedSpots = (count) => rest(count, BED, 34);
  const nestSpots = (count) => fit(count, NEST, 26);
  const shade = (s, baby) => `brightness(${(1.04 - (baby ? 0.18 : 0.4) * s.far).toFixed(2)}) drop-shadow(0 ${baby ? '3px 4px rgb(60 0 20' : '0 3px rgb(0 40 10'} / 0.55))`;
  const EGGS = ['reptile', 'dragon', 'avian', 'aquatic', 'insectoid', 'robot', 'alien', 'demon', 'slime'];
  function face(i, kin, egg) {
    const of = (j) => kin?.[j % kin.length] ?? 'humanoid', k = of(i);
    const same = Array.from({ length: i }, (_, j) => of(j)).filter((x) => x === k).length;
    return egg ? (EGGS.includes(k) ? `egg-${k}` : 'egg') : `baby-${k}-${same % 2 ? 'b' : 'a'}`;
  }
  const sprite = (name, x, y, h, more = '') => el('img', { class: 'egg', src: `womb/anime/${name}.webp`, alt: '',
    style: `left: ${x}%; top: ${y}%; height: ${h}%; transform: translate(-50%, -50%) ${more}` });

  /** The picture for `scene` (growing, waiting, born, nest or empty), and how many it shows. The same as in PregArt.svelte. */
  function pick(scene, { week = 0, count = 1, eggs = false }) {
    if (scene === 'nest' || (scene === 'born' && eggs)) return ['nest', count, `${count === 1 ? 'An egg' : `${count} eggs`} in a nest`];
    if (scene === 'born') return ['bed', count, count > 1 ? 'Sleeping newborns' : 'A sleeping newborn'];
    if (scene === 'waiting') return ['waiting', count, 'An egg cell with sperm cells around it'];
    if (scene === 'empty') return ['empty', count, 'An empty womb'];
    if (eggs) return [`goo-${week < 10 ? 1 : 2}`, count, `Week ${Math.floor(week)}: ${week < 12 ? 'small green embryos' : 'slimy eggs in the womb'}`];
    if (week < 8) return ['week-04', count, `Week ${Math.floor(week)}: a fertilized egg cell`];
    return ['empty', count, `Week ${Math.floor(week)}: ${count > 1 ? 'the babies' : 'the baby'} lying in the womb`];
  }

  /** The wearer's colour for the womb, or null for its own. */
  const color = () => /^#[0-9a-f]{6}$/i.exec(integ?.adult.pregnancy.womb_color ?? '')?.[0] ?? null;

  /** Where the eggs or babies of a picture lie. */
  function lie(scene, name, count, week, area) {
    if (name === 'nest') return { spots: nestSpots(count || 1), babies: false };
    if (name === 'bed') return { spots: bedSpots(count || 1), babies: true };
    if (name.startsWith('goo')) return { spots: eggSpots(count || 3, week, area), babies: false };
    return { spots: scene === 'growing' && week >= 8 ? babySpots(count || 1, week, area) : [], babies: true };
  }

  /** The babies in the womb on a canvas, in the anime style. */
  async function paint(g, { week, count = 1, kin }, [x, y, w, h]) {
    const image = (n) => new Promise((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = no; i.src = `womb/anime/${n}.webp`; });
    const [name] = pick('growing', { week, count }), { spots } = lie('growing', name, count, week, WOMB);
    const [back, ...babies] = await Promise.all([image(name), ...spots.map((s) => image(face(s.i, kin, false)))]);
    g.drawImage(back, x, y, w, h);
    g.save();
    g.beginPath();
    WOMB.out.forEach(([px, py]) => g.lineTo(x + px * w / 100, y + py * h / 100));
    g.clip();
    spots.forEach((s, k) => {
      const tall = s.h * h / 100, wide = tall * babies[k].width / babies[k].height;
      g.save();
      g.translate(x + s.x * w / 100, y + s.y * h / 100);
      g.rotate(s.turn * Math.PI / 180);
      g.scale(s.flip ? -1 : 1, 1);
      g.filter = shade(s, true);
      g.drawImage(babies[k], -wide / 2, -tall / 2, wide, tall);
      g.restore();
    });
    g.restore();
  }

  function art(scene, o = {}) {
    const [name, shown, alt] = pick(scene, o), count = o.count ?? 1, move = o.movement ?? 0;
    // Birth and the nest look the same in both styles.
    const cut = integ?.adult.pregnancy.cutaway && !/^(bed|nest)/.test(name);
    const area = cut ? CUT : WOMB, week = o.week ?? 0, goo = name.startsWith('goo') ? thick(week) : 0;
    const { spots, babies } = lie(scene, name, count, week, area);
    const layer = (file, style) => el('img', { class: 'layer', src: `womb/${cut ? 'cut' : 'anime'}/${file}.webp`, alt: '', style });
    const eggs = spots.map((s) => sprite(goo && week < 12 ? 'embryo' : face(s.i, o.kin, !babies), s.x, s.y, s.h, `rotate(${s.turn}deg) scaleX(${s.flip ? -1 : 1}); filter: ${shade(s, babies)}`));
    const tint = !/^(bed|nest)/.test(name) && color();
    const at = `top: ${level(count || 3, week, area)}%`;
    return el('div', { class: `preg-art${move === 4 ? ' squeeze' : move ? ' thump' : ''}` },
      el('img', { src: `womb/${cut ? 'cut' : 'anime'}/${name}.webp`, alt, width: '800', height: '600' }),
      goo > 1 && goo < 2 && layer('goo-2', `opacity: ${goo - 1}`),
      // The wearer's own colour for the womb; the mask leaves out babies, cells and goo.
      tint && el('div', { class: 'tint', style: `background: ${tint}; mask-image: url(womb/${cut ? 'cut' : 'anime'}/tint/${goo > 1 ? 'goo-2' : name}.webp)` }),
      // The liquid and the eggs are behind the womb: only its hollow shows them, and the goo on the walls is in front.
      ...(scene === 'growing' && eggs.length ? [el('div', { class: 'hollow', style: `clip-path: polygon(${area.out.map(([x, y]) => `${x}% ${y}%`).join()})` },
        goo > 0 && layer('liquid-back', at), ...eggs, goo > 0 && layer('liquid', at))] : eggs),
      goo > 2 && layer('drip', `opacity: ${goo - 2}`),
      name === 'nest' && el('img', { class: 'rim', src: 'womb/anime/nest.webp', alt: '' }),
      count > 0 && (count !== shown || spots.length > 0 && count > spots.length) && !o.sample && el('span', { class: 'preg-n' }, `×${count}`));
  }

  // --- the cycle ------------------------------------------------------------
  /** The same as web/src/lib/cycle.ts: from, to, color, and a short name for the bar. */
  const PHASES = [['Menstruation', 0, 5 / 28, '#c0263f', 'Period'], ['Follicular phase', 5 / 28, 13 / 28, '#e889a6', 'Follicular'], ['Ovulation', 13 / 28, 15 / 28, '#f2c14e', 'Ovul.'], ['Luteal phase', 15 / 28, 1, '#a77bd6', 'Luteal']];
  /** Where in the wearer's cycle `now` is; null when it is off. */
  function cycleAt(cycle, now) {
    if (!cycle) return null;
    const [start, length] = cycle, t = (((now - start) % length) + length) % length / length;
    const i = Math.max(0, PHASES.findIndex(([, , to]) => t < to)), [name, from, to] = PHASES[i];
    const [n, unit] = length % 86400 === 0 ? [length / 86400, 'Day'] : length % 3600 === 0 ? [length / 3600, 'Hour'] : [0, ''];
    return { t, phase: i, name, phaseT: (t - from) / (to - from), left: (to - t) * length, next: PHASES[(i + 1) % PHASES.length][0],
      when: n ? `${unit} ${Math.floor(t * n) + 1} of ${n}` : `${Math.round(t * 100)}%`, fertile: t >= 10 / 28 && t < 16 / 28 };
  }
  /** The womb in this phase: the same pictures as in web/src/lib/components/CycleArt.svelte, or the womb cut open. */
  function cycleArt({ phase, t }) {
    const [name, alt, over, shown, mask] = [['period-heavy', 'The womb during a period', 'period-light', t, 'period-heavy'], ['empty', 'The womb after a period', null, 0, 'empty'],
      ['ovulation', 'An egg cell, ready', null, 0, 'ovulation'], ['empty', 'The womb with a thick, soft lining', 'luteal', Math.min(1, 0.4 + t * 2), 'empty']][phase];
    if (integ?.adult.pregnancy.cutaway) {
      // Always the same womb, with see-through layers on it. The wearer's colour is under the blood and the egg cell.
      const layer = (file, opacity = 1) => el('img', { class: 'layer', src: `womb/cut/${file}.webp`, alt: '', style: `opacity: ${opacity}` });
      return el('div', { class: 'preg-art' }, el('img', { src: 'womb/cut/empty.webp', alt, width: '800', height: '600' }),
        phase === 3 && layer('luteal', shown),
        color() && el('div', { class: 'tint', style: `background: ${color()}; mask-image: url(womb/cut/tint/empty.webp)` }),
        ...(phase === 0 ? [layer('period-heavy', 1 - t), layer('period-light')] : phase === 2 ? [layer('ovulation')] : []));
    }
    return el('div', { class: 'preg-art' }, el('img', { src: `womb/anime/${name}.webp`, alt, width: '800', height: '600' }),
      over && el('img', { class: 'layer', src: `womb/anime/${over}.webp`, alt: '', style: `opacity: ${shown}` }),
      color() && el('div', { class: 'tint', style: `background: ${color()}; mask-image: url(womb/anime/tint/${mask}.webp)` }));
  }
  const cycleBar = (c) => [el('div', { class: 'cycle-bar', role: 'img', 'aria-label': `${c.name}, ${c.when}` }, ...PHASES.map(([, from, to, color]) => el('span', { style: `width: ${(to - from) * 100}%; background: ${color}` })), el('i', { style: `left: ${c.t * 100}%` })),
    el('div', { class: 'cycle-names', 'aria-hidden': 'true' }, ...PHASES.map(([, from, to, , short]) => el('span', { style: `width: ${(to - from) * 100}%` }, short)))];

  // --- words ----------------------------------------------------------------
  /** From this week: about as big as what, how long (cm) and how heavy (g). The same list as web/src/lib/pregnancy.ts. */
  const SIZES = [
    [4, 'a poppy seed', 0.1, 0], [5, 'a sesame seed', 0.2, 0], [6, 'a lentil', 0.5, 0], [7, 'a blueberry', 1, 1], [8, 'a raspberry', 1.6, 1],
    [9, 'a cherry', 2.3, 2], [10, 'a strawberry', 3.1, 4], [11, 'a fig', 4.1, 7], [12, 'a lime', 5.4, 14], [13, 'a peach', 7.4, 23],
    [14, 'a lemon', 8.7, 43], [15, 'an apple', 10, 70], [16, 'an avocado', 12, 100], [17, 'a pear', 13, 140], [18, 'a bell pepper', 14, 190],
    [19, 'a mango', 15, 240], [20, 'a banana', 25, 300], [22, 'a papaya', 28, 430], [24, 'an ear of corn', 30, 600], [26, 'a head of lettuce', 36, 760],
    [28, 'an eggplant', 38, 1000], [30, 'a cabbage', 40, 1300], [32, 'a pineapple', 42, 1700], [34, 'a cantaloupe', 45, 2100], [36, 'a honeydew melon', 47, 2600],
    [38, 'a pumpkin', 50, 3100], [40, 'a small watermelon', 51, 3500],
  ];
  function sizeText(week) {
    const s = SIZES.filter(([w]) => week >= w).pop();
    if (!s) return null;
    const [, thing, cm, g] = s;
    const long = cm < 1 ? `${Math.round(cm * 10)} mm` : `${cm} cm`;
    return `Like ${thing} (${long}${g < 1 ? '' : g < 1000 ? `, ${g} g` : `, ${(g / 1000).toFixed(1)} kg`})`;
  }
  const weekOf = (p) => (p.week10 != null ? p.week10 / 10 : p.progress / 100 * 40);
  const third = (week) => (week >= 40 ? 'Full term' : week < 13 ? 'First trimester' : week < 27 ? 'Second trimester' : 'Third trimester');
  function toGo(week) {
    const days = Math.round((40 - week) * 7), n = Math.abs(days);
    const say = n >= 14 ? `${Math.round(n / 7)} weeks` : n === 1 ? '1 day' : `${n} days`;
    return days > 0 ? `${say} to go` : days < 0 ? `${say} overdue` : 'Due now';
  }
  /** A real length of time, in seconds. */
  function long(secs) {
    const s = Math.max(0, Math.round(secs));
    return s < 90 ? `${s} s` : s < 5400 ? `${Math.round(s / 60)} min` : s < 129600 ? `${Math.round(s / 3600)} h` : `${Math.round(s / 86400)} days`;
  }
  /** An amount in ml, in words: 12 ml, 2.5 L, 61K L. */
  function volume(ml) {
    const n = (x) => new Intl.NumberFormat('en', { maximumSignificantDigits: x < 1 ? 1 : 2, notation: x < 10000 ? 'standard' : 'compact' }).format(x);
    return ml < 0.01 ? 'less than 0.01 ml' : ml < 995 ? `${n(ml)} ml` : `${n(ml / 1000)} L`;
  }
  /** On a robot, with Robot support's words on: the same list as in engine/robot.rs. */
  const robot = () => !!status?.integrations?.robot?.words;
  const SAYS = {
    'Not pregnant': 'No build running', 'No pregnancy': 'No build system', 'Waiting to find out': 'Checking compatibility', Born: 'Unit deployed', 'The eggs are laid': 'Eggs deployed', Laid: 'Deployed',
    'Early labor': 'Final checks', 'Water broke': 'Coolant leak', Pushing: 'Deploying', Laying: 'Deploying', 'In labor': 'Final checks',
    'First trimester': 'Phase 1 of 3', 'Second trimester': 'Phase 2 of 3', 'Third trimester': 'Phase 3 of 3', 'Full term': 'Ready to deploy',
    'A little kick': 'Small movement', 'A strong kick': 'Strong movement', 'A big kick': 'Big movement', Contraction: 'Test cycle',
    Babies: 'Units', Births: 'Builds done', 'Babies born': 'Units deployed', 'Eggs laid': 'Eggs deployed', 'Kicks this session': 'Movements this session',
    'Other parent': 'Co-developer', 'Size of each': 'Size of each unit', 'Carrying yours': 'Compiling yours', Fertility: 'Compatibility',
  };
  const say = (t) => (robot() ? SAYS[t] ?? t.replace(/^Week /, 'Compiling: week ') : t);
  const steps = (eggs) => (eggs ? [[1, 'Early labor'], [3, 'Laying'], [4, 'Laid']] : [[1, 'Early labor'], [2, 'Water broke'], [3, 'Pushing'], [4, 'Born']]);
  const MOVES = ['', 'A little kick', 'A strong kick', 'A big kick', 'Contraction'];
  const FERTILITY = ['Low', 'Medium', 'High', 'Peak'];
  const STAGES = [4, 8, 16, 24, 32, 40];

  // --- the page -------------------------------------------------------------
  let artKey = '', stagesKey = '', sumsKey = '';

  function facts(p, v, view, now) {
    const week = weekOf(p), lines = [];
    const add = (k, x) => lines.push([say(k), x]);
    if (view === 'pregnant') {
      if (p.due_at != null && !p.labor) add(p.due_at > now ? 'Due in' : 'Was due', `${long(Math.abs(p.due_at - now))}${p.due_at > now ? '' : ' ago'} (${when(p.due_at)})`);
      if (p.children > 0) add(p.eggs ? 'Eggs' : 'Babies', String(p.children));
      else if (p.source && p.source !== 'avatar' && week < 12) add(p.eggs ? 'Eggs' : 'Babies', 'A surprise until week 12');
      const size = !p.eggs && sizeText(week);
      if (size) add(p.children > 1 ? 'Size of each' : 'Size', size);
      if (week >= 16 && (p.kicks || (p.source && p.source !== 'avatar'))) add('Kicks this session', p.kicks ? num.format(p.kicks) : 'Quiet so far');
      if (p.extra) add('Extra belly', `+${p.extra}%`);
      if (v.partner) add('Other parent', pregBook.who(v.partner) + (v.guessed ? ' (a guess)' : ''));
      else if (v.unnamed) add('Other parent', 'Not picked yet');
    } else if (view === 'waiting') {
      add('The answer', p.wait_until > now ? `In ${long(p.wait_until - now)}` : 'Soon');
      // Another app doesn't tell how often.
      if (v.times) add('Fluid inside', `About ${volume(v.ml)} (${count(v.times, 'time', 'times')})`);
    }
    if (p.clutch) add('Eggs keeping warm', p.hatch_at == null ? String(p.clutch) : `${p.clutch}, ${p.hatch_at > now ? `hatching in ${long(p.hatch_at - now)}` : 'hatching any moment'}`);
    if (p.fertile != null && view !== 'pregnant') add('Fertility', `${FERTILITY[p.fertile] ?? '-'}${v.fertile_hour ? ', your fertile hours' : ''}`);
    if (v.others) add('Carrying yours', String(v.others));
    if (p.hidden) add('Belly', 'Hidden in VRChat');
    return lines;
  }

  function render() {
    if (later(render)) return;
    const on = !!integ?.adult.pregnancy.enabled;
    $('preg-tab').hidden = !on;
    if ($('tab-preg').hidden) return;
    if (!on) return showTab('integrations');
    const live = status?.integrations ?? {}, v = live.preg ?? {};
    const p = live.pregnancy ?? v.kept ?? null;
    const labor = p?.labor ?? 0, now = Date.now() / 1000, week = p ? weekOf(p) : 0;
    const view = !p ? 'empty' : labor === 4 ? 'born' : p.pregnant ? 'pregnant' : p.waiting ? 'waiting' : p.clutch ? 'nest' : 'empty';

    const last = v.past?.[0]?.babies ?? 1;
    // The cycle shows while there is nothing else to show.
    const c = view === 'empty' ? cycleAt(v.cycle, now) : null;
    const scene = c ? 'cycle' : view === 'pregnant' ? 'growing' : view;
    const o = c ? { phase: c.phase, t: Math.round(c.phaseT * 50) / 50 } : view === 'pregnant' ? { week: Math.floor(week), count: p.children, eggs: !!p.eggs, kin: p.kin, movement: p.paused ? 0 : p.movement ?? 0 }
      : view === 'born' ? { count: last, eggs: !!p.eggs, kin: p.kin } : view === 'nest' ? { count: p.clutch, kin: p.kin } : {};
    const cutaway = !!integ.adult.pregnancy.cutaway;
    $('preg-anime').checked = !cutaway;
    if (document.activeElement !== $('preg-color')) $('preg-color').value = color() ?? '#e8788a';
    $('preg-color-reset').hidden = !color();
    const key = JSON.stringify([scene, o, cutaway, color()]);
    // Drawn again only when it looks different, so its movement goes on.
    if (key !== artKey) { artKey = key; $('preg-art').replaceChildren(c ? cycleArt(o) : art(scene, o)); }

    $('preg-title').textContent = c ? c.name : say(!p ? 'No pregnancy' : {
      born: p.eggs ? 'The eggs are laid' : 'Born', waiting: 'Waiting to find out', nest: p.clutch === 1 ? 'An egg keeping warm' : `${p.clutch} eggs keeping warm`, empty: 'Not pregnant',
      pregnant: labor ? steps(p.eggs).find(([n]) => n === labor)?.[1] ?? 'In labor' : week >= 41 ? `Week ${Math.floor(week)}` : `Week ${Math.floor(week)} of 40`,
    }[view]);
    $('preg-pct').textContent = view === 'pregnant' ? `${p.progress}%` : c?.when ?? '';
    $('preg-pills').replaceChildren(...[p?.movement && view === 'pregnant' && MOVES[p.movement], p?.paused && 'Paused', c?.fertile && p?.fertile == null && 'Fertile'].filter(Boolean).map((t) => el('span', { class: 'status' }, say(t))));
    $('preg-bar').hidden = view !== 'pregnant' || labor > 0;
    if (p) { $('preg-bar').value = p.progress; }
    $('preg-cycle').hidden = !c;
    $('preg-cycle').replaceChildren(...(c ? cycleBar(c) : []));
    $('preg-steps').hidden = view !== 'pregnant' || !labor;
    if (labor) $('preg-steps').replaceChildren(...steps(p.eggs).map(([n, t]) => el('li', { class: n < labor ? 'done' : n === labor ? 'on' : '' }, say(t))));
    $('preg-sub').textContent = view === 'pregnant' && !labor ? `${say(third(week))} · ${toGo(week)}`
      : live.pregnancy || v.kept || c ? '' : `${unworn('Not on this avatar')}.`;
    $('preg-away').hidden = !!live.pregnancy || !v.kept;

    const lines = p ? facts(p, v, view, now) : [];
    if (c) lines.unshift([c.next, `In ${long(c.left)}`]);
    lines.push(['Run by', pregBy(live)]);
    $('preg-facts').replaceChildren(...lines.map(([k, x]) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, k), el('span', {}, x))));

    // How far it has come, one picture for each stage.
    const eggs = !!(p?.pregnant ? p.eggs : integ.adult.pregnancy.plan?.eggs);
    const at = view === 'pregnant' ? STAGES.filter((w) => week >= w).pop() ?? 0 : -1;
    const kin = p?.kin ?? (live.body?.species ? [live.body.species] : undefined);
    const sk = JSON.stringify([eggs, at, cutaway, color(), p?.children, kin, robot()]);
    if (sk !== stagesKey) {
      stagesKey = sk;
      $('preg-stages').replaceChildren(...STAGES.map((w) => el('div', { class: `stage${w === at ? ' on' : ''}${at >= 0 && w > at ? ' later' : ''}` },
        art('growing', { week: w, eggs, kin, count: p?.children || (eggs ? 3 : 1), sample: true }), el('b', {}, `Week ${w}`), el('span', { class: 'hint' }, w === at ? 'Now' : say(third(w))))));
    }

    const sums = JSON.stringify([v.births, v.babies, v.eggs, robot()]);
    if (sums !== sumsKey) {
      sumsKey = sums;
      const box = (title, n) => el('section', { class: 'card pad' }, el('span', { class: 'hint' }, say(title)), el('b', {}, num.format(n ?? 0)));
      $('preg-sums').replaceChildren(box('Births', v.births), box('Babies born', v.babies), box('Eggs laid', v.eggs));
    }
    pregBook.render();
  }

  // The times left go on between status updates.
  setInterval(() => { if (!$('tab-preg').hidden) render(); }, 5000);
  /** The picture file of an egg of this species. */
  const eggFile = (k) => (EGGS.includes(k) ? `egg-${k}` : 'egg');
  return { render, art, paint, eggFile, volume, long, weekOf, third, toGo };
})();
