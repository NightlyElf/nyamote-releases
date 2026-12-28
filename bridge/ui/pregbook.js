// The rest of the Pregnancy page: the other parent, the journal, kicks, scans, others carrying the wearer's baby,
// a calendar, achievements and a card to share. It comes from the bridge's own file on this PC, and is asked for
// again only when the bridge says it changed. Loaded before app.js, like preg.js.
'use strict';

const pregBook = (() => {
  const VIEWS = [['now', 'Now'], ['journal', 'Journal'], ['scans', 'Scans'], ['nursery', 'Nursery'], ['partners', 'Partners'], ['others', 'Carrying yours'], ['calendar', 'Calendar'], ['awards', 'Achievements'], ['check', 'Setup check']];
  const NATURES = {
    dreamer: ['Dreamer', 'Sleeps most of the time.'], gentle: ['Gentle', 'Small, careful nudges.'], bouncy: ['Bouncy', 'Always on the move.'],
    night_owl: ['Night owl', 'Wide awake when you want to sleep.'], early_bird: ['Early bird', 'Up before you are.'], fighter: ['Fighter', 'Every kick counts.'],
  };
  const MOODS = { usual: '', quiet: 'It\'s quiet in there', busy: 'A busy spell', awake: 'Wide awake' };
  const HOUR = 3600e3;

  let view = 'now', book = null, rev = null, busy = false, drawn = '', hid = null, month = null, day = null, card = null, lists = 0;

  /** Someone's name, or not, while the wearer streams. */
  const streaming = () => !!status?.integrations?.streaming;
  const who = (name) => (streaming() ? 'Name hidden' : name);

  async function load() {
    if (busy) return;
    busy = true;
    const want = status?.integrations?.preg?.rev;
    try { book = await invoke('preg_book'); rev = want; } catch { /* asked again with the next change */ }
    busy = false;
    render();
  }

  const weekOf = (x) => Math.floor(x / 10);
  const date = (ms) => new Date(ms).toLocaleDateString(undefined, { dateStyle: 'medium' });
  const time = (ms) => new Date(ms).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
  const line = (k, x) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, k), el('span', {}, x));
  const button = (text, run, cls = 'small') => el('button', { class: cls, onclick: run }, text);
  const section = (title, ...rest) => el('section', { class: 'card pad' }, el('div', { class: 'ch' }, ...[title].flat().filter(Boolean)), ...rest.filter(Boolean));
  const nothing = (text) => el('p', { class: 'empty-s' }, text);

  // --- the other parent -------------------------------------------------------
  /** Pick a name: one who was there, or any other. `send(name)` saves it, `forget()` says they don't know. Both erase the list. */
  function picker({ name, people = [], guessed }, send, forget) {
    if (streaming()) return [nothing(name || people.length ? 'Names are hidden while you stream.' : 'Nobody is set.')];
    const rows = [];
    if (name) rows.push(el('div', { class: 'row flat' }, el('span', {}, el('b', {}, name), guessed && el('span', { class: 'hint' }, people.length === 1 ? 'A guess: nobody else was there.' : people.length ? 'A guess: you had one together before.' : 'A guess.')),
      el('span', { class: 'acts' }, guessed && button('That\'s right', () => send(name), 'small primary'), button(guessed ? 'Not them' : 'Remove', () => send('')))));
    if (people.length) {
      const use = button('Pick', () => select.value && send(select.value), 'small primary');
      use.disabled = true;
      const select = el('select', { 'aria-label': 'Who was there', onchange: () => { use.disabled = !select.value; } },
        el('option', { value: '' }, `Who was there (${people.length})`), ...people.map((n) => el('option', { value: n }, n)));
      rows.push(el('div', { class: 'row flat' }, select, use, !name && button('I don\'t know', forget)));
    }
    if (!name) {
      const before = [...new Set([...(status?.integrations?.meet?.partners ?? []), ...(book.persons ?? []).map((p) => p.name)])].filter((n) => !people.includes(n)), list = `names-${++lists}`;
      const text = el('input', { type: 'text', list, maxlength: '32', spellcheck: 'false', placeholder: people.length ? 'Someone else' : 'Name', 'aria-label': 'Name of the other parent',
        onkeydown: (e) => { if (e.key === 'Enter') save(); } });
      const save = () => text.value.trim() && send(text.value.trim());
      rows.push(el('div', { class: 'row flat' }, text, el('datalist', { id: list }, ...before.map((n) => el('option', { value: n }))), button('Save', save)));
    }
    return rows;
  }

  /** What both parents are: each baby takes after one of them. */
  function looks(n) {
    const kin = status?.integrations?.preg?.kin;
    if (!kin) return [];
    const pick = (title, value, none, key) => {
      const select = el('select', { 'aria-label': title, onchange: () => preg({ do: 'kin', own: kin.own, other: kin.other, [key]: select.value || null }) },
        ...(none ? [el('option', { value: '' }, none)] : []), ...Object.entries(SPECIES).map(([k, [name]]) => el('option', { value: k }, name)));
      select.value = value ?? '';
      return el('div', { class: 'row flat' }, el('span', {}, title), select);
    };
    return [el('div', { class: 'sub-h' }, 'Species'), pick('You', kin.own, kin.own ? '' : 'Not picked', 'own'), pick('The other parent', kin.other, 'Like you', 'other'),
      el('p', { class: 'hint' }, n.eggs ? 'Each egg looks like one of you.' : 'Each baby takes after one of you.')];
  }

  function parent(n) {
    const hint = n.people.length ? 'Names stay on this PC, and are erased once you answer.' : '';
    return section('Other parent', ...picker({ name: n.partner, people: n.people, guessed: n.guessed },
      (name) => preg({ do: 'partner', name }), () => preg({ do: 'forget' })),
      n.shared?.length > 0 && el('p', { class: 'hint' }, `${n.shared.map(who).join(', ')} can follow it too.`), hint && el('p', { class: 'hint' }, hint), ...looks(n));
  }

  // --- kicks ------------------------------------------------------------------
  function kicks(n) {
    const total = n.kicks.reduce((a, b) => a + b, 0), last = Math.floor(Date.now() / HOUR);
    const by = new Map(n.hours.map((h) => [h.hour, h]));
    const hours = Array.from({ length: 24 }, (_, i) => last - 23 + i), most = Math.max(1, ...hours.map((h) => by.get(h)?.n ?? 0));
    const usual = `${count(total, 'kick', 'kicks')} so far`, say = el('span', { class: 'hint' }, usual);
    const STRONG = ['', 'little', 'strong', 'big'];
    const bars = hours.map((h, i) => {
      const x = by.get(h), at = new Date(h * HOUR), hh = at.toLocaleTimeString([], { hour: 'numeric' });
      const text = x ? `${hh}: ${count(x.n, 'kick', 'kicks')}, the strongest was ${STRONG[x.top]}` : `${hh}: quiet`;
      const show = () => { say.textContent = text; }, hide = () => { say.textContent = usual; };
      return el('div', { class: 'bar', tabindex: '0', role: 'img', 'aria-label': text, onmouseenter: show, onmouseleave: hide, onfocus: show, onblur: hide },
        el('span', { class: 'fill', style: `height: ${x ? Math.max(3, Math.round(x.n / most * 90)) : 0}px` }), el('span', { class: 'lbl' }, i % 4 === 2 ? hh : ''));
    });
    return section(['Kicks, last 24 hours', say], total ? el('div', { class: 'bars kick-bars' }, ...bars) : nothing('The first kicks come around week 16.'),
      ...(n.natures.length && total ? n.natures.map((x, i) => el('div', { class: 'stat-line' },
        el('span', {}, el('b', {}, `${n.natures.length > 1 ? `Baby ${i + 1}: ` : ''}${NATURES[x]?.[0] ?? x}`), el('span', { class: 'hint' }, NATURES[x]?.[1] ?? '')),
        el('span', { class: 'mono dim' }, num.format(n.kicks[i] ?? 0)))) : []),
      total > 0 && !n.natures.length && el('p', { class: 'hint' }, 'You get to know what they\'re like from week 20.'));
  }

  // --- journal ----------------------------------------------------------------
  function notes(list, born) {
    if (!list.length) return [nothing('Nothing written yet.')];
    return [el('ul', { class: 'notes' }, ...[...list].sort((a, b) => b.at - a.at).map((x) => {
      const hidden = streaming() && x.kind === 'mine';
      return el('li', { class: x.kind }, el('span', { class: 'when' }, el('b', {}, `Week ${weekOf(x.week10)}`), el('span', { class: 'hint' }, time(x.at))),
        el('span', { class: `text${hidden ? ' dim' : ''}` }, hidden ? 'Hidden while you stream' : x.text),
        button('Delete', async () => {
          if (x.kind !== 'mine' || await ask('', { title: 'Delete this note?', ok: 'Delete', danger: true })) preg({ do: 'erase', at: x.at, born });
        }, 'small link'));
    }))];
  }

  function writer(born) {
    const box = el('textarea', { rows: '3', maxlength: '1000', placeholder: 'What happened today?', 'aria-label': 'New note' });
    return [box, el('div', { class: 'row flat end' }, button('Add note', () => {
      const text = box.value.trim();
      if (!text) return;
      box.value = '';
      box.blur();
      preg({ do: 'note', text, born });
    }, 'small primary'))];
  }

  let opened = null;
  function journal() {
    const out = [];
    if (book.now) out.push(section('Your journal', ...writer(null), ...notes(book.now.notes, null)));
    else out.push(section('Your journal', nothing('It starts with your next pregnancy.')));
    out.push(section(['Past pregnancies', el('span', { class: 'hint' }, 'Kept on this PC')], ...(book.past.length ? book.past.map((p) => {
      const kids = count(p.babies, p.eggs ? 'egg' : 'baby', p.eggs ? 'eggs' : 'babies'), open = opened === p.born;
      const head = el('button', { class: 'past', 'aria-expanded': String(open), onclick: () => { opened = open ? null : p.born; render(true); } },
        el('b', {}, date(p.born)), el('span', { class: 'dim' }, `${kids}, week ${weekOf(p.week10)}`), el('span', { class: 'dim ellipsis' }, p.partner ? `with ${who(p.partner)}${p.guessed ? ' (a guess)' : ''}` : p.people?.length ? 'Other parent not picked' : ''));
      if (!open) return head;
      return el('div', { class: 'past-open' }, head,
        el('div', { class: 'sub-h' }, 'Other parent'), ...picker({ name: p.partner, people: p.people ?? [], guessed: p.guessed }, (name) => preg({ do: 'partner', name, born: p.born }), () => preg({ do: 'forget', born: p.born })),
        p.diary.scans.length > 0 && el('div', { class: 'sub-h' }, 'Scans'), p.diary.scans.length > 0 && el('div', { class: 'scans' }, ...[...p.diary.scans].reverse().map(scanCard)),
        el('div', { class: 'sub-h' }, 'Journal'), ...writer(p.born), ...notes(p.diary.notes, p.born),
        el('div', { class: 'row flat end' }, button('Delete this pregnancy', async () => {
          if (await ask('Its journal, scans and names are deleted for good.', { title: `Delete the one from ${date(p.born)}?`, ok: 'Delete', danger: true })) preg({ do: 'drop_past', born: p.born });
        }, 'small danger')));
    }) : [nothing('Births that Nyamote runs show up here.')])));
    return out;
  }

  // --- scans ------------------------------------------------------------------
  const pictures = new Map();
  function random(seed) {
    let a = (seed ^ 0x6d2b79f5) >>> 0;
    return () => {
      a = (a + 0x6d2b79f5) >>> 0;
      let t = Math.imul(a ^ (a >>> 15), 1 | a);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  /** Where `n` fit in the fan, as big as they can: [x, y, r] in parts of the picture (4 by 3). More rows for more. */
  function places(n) {
    const inside = (x, y) => {
      const dx = (x - 0.5) * 4 / 3, dy = y + 0.16;
      return Math.abs(Math.atan2(dx, dy)) < 0.67 && Math.hypot(dx, dy) < 1.1 && Math.hypot(dx, dy) > 0.27;
    };
    for (let r = 0.33; r > 0.01; r *= 0.96) for (let rows = 1; rows <= n; rows++) for (let mid = 0.75; mid > 0.35; mid -= 0.03) {
      // Fewer above, where the fan is narrow.
      const weight = Array.from({ length: rows }, (_, i) => rows + 2 * i), all = weight.reduce((p, q) => p + q, 0), out = [];
      let left = n;
      for (let i = 0; i < rows; i++) {
        const k = i === rows - 1 ? left : Math.min(left, Math.max(1, Math.round(n * weight[i] / all)));
        left -= k;
        for (let j = 0; j < k; j++) out.push([0.5 + (j - (k - 1) / 2) * r * 1.62, mid + (i - (rows - 1) / 2) * r * 1.9, r]);
      }
      if (out.every(([x, y]) => Array.from({ length: 12 }, (_, i) => i * Math.PI / 6).every((t) => inside(x + Math.cos(t) * r * 0.78, y + Math.sin(t) * r * 0.92)))) return out;
    }
    return [];
  }

  /** A made-up ultrasound: soft shapes on a small canvas, then grain, inside the usual fan. */
  function drawScan(scan) {
    const W = 400, H = 300, rnd = random(scan.at % 0xffffffff), week = scan.week10 / 10;
    const soft = el('canvas', { width: W, height: H }), g = soft.getContext('2d');
    g.fillStyle = '#5a5a5a';
    g.fillRect(0, 0, W, H);
    // Layers of tissue around it.
    g.filter = 'blur(7px)';
    for (let i = 0; i < 26; i++) {
      g.fillStyle = `rgb(${Array(3).fill(Math.round(50 + rnd() * 110)).join()} / .5)`;
      g.beginPath();
      g.ellipse(rnd() * W, rnd() * H, 25 + rnd() * 70, 5 + rnd() * 12, (rnd() - 0.5) * 0.7, 0, 7);
      g.fill();
    }
    const spots = places(scan.babies.length);
    for (const [i, [x, y, r]] of spots.entries()) {
      const b = scan.babies[i], R = r * H, cx = x * W, cy = y * H, grow = Math.min(1, 0.28 + week / 40 * 0.72), turn = [0.15, -0.35, Math.PI - 0.2, 0.7][b.pose];
      const blob = (dx, dy, rx, ry, a, tone, blur = 1.6) => {
        g.filter = `blur(${blur}px)`;
        g.fillStyle = `rgb(${tone} ${tone} ${tone})`;
        g.beginPath();
        g.ellipse(dx, dy, rx, ry, a, 0, 7);
        g.fill();
      };
      g.save();
      g.translate(cx, cy);
      // The dark water around it, with a bright rim; an egg's is an egg shell.
      blob(0, 0, R * 1.04, R * 0.92, 0, scan.eggs ? 215 : 135, scan.eggs ? 2 : 5);
      blob(0, 0, R * 0.95, R * 0.83, 0, 10, 3);
      g.rotate(turn);
      g.scale(b.pose % 2 ? -1 : 1, 1);
      const s = R * 0.8 * grow;
      if (week < 10) {
        // A bean with a bright spot for its heart.
        blob(-s * 0.35, 0, s * 0.62, s * 0.42, 0.2, 165);
        blob(s * 0.35, s * 0.1, s * 0.6, s * 0.34, 0.5, 145);
        blob(0, 0, s * 0.12, s * 0.12, 0, 250);
      } else {
        // Lying on its back, curled up, seen from the side: one outline from the forehead over the face, the
        // chest, the knees and the back to the head again. Then the skull, the spine, an arm and the heart.
        const at = (x, y) => [x * s, y * s];
        const shape = (tone, blur, pts, close = true) => {
          g.filter = `blur(${blur}px)`;
          g.beginPath();
          g.moveTo(...at(...pts[0]));
          for (let k = 1; k < pts.length; k += 3) g.bezierCurveTo(...at(...pts[k]), ...at(...pts[k + 1]), ...at(...pts[k + 2]));
          const c = `rgb(${tone} ${tone} ${tone})`;
          if (close) { g.fillStyle = c; g.fill(); } else { g.strokeStyle = c; g.lineCap = 'round'; g.stroke(); }
        };
        const body = [[-0.98, -0.02], [-1.0, -0.36], [-0.72, -0.56], [-0.46, -0.5], [-0.4, -0.5], [-0.37, -0.52], [-0.33, -0.6], [-0.28, -0.57], [-0.28, -0.5], [-0.26, -0.46],
          [-0.22, -0.46], [-0.2, -0.42], [-0.21, -0.38], [-0.16, -0.36], [-0.17, -0.3], [-0.22, -0.26], [-0.16, -0.2], [-0.08, -0.24], [0.02, -0.28], [0.2, -0.36], [0.4, -0.3], [0.5, -0.2],
          [0.56, -0.36], [0.6, -0.62], [0.74, -0.66], [0.86, -0.68], [0.9, -0.54], [0.86, -0.4], [0.92, -0.42], [1.06, -0.4], [1.04, -0.28], [1.02, -0.18], [0.94, -0.14], [0.9, -0.06],
          [0.96, 0.24], [0.76, 0.5], [0.42, 0.54], [0.1, 0.56], [-0.18, 0.44], [-0.32, 0.32], [-0.6, 0.46], [-0.96, 0.32], [-0.98, -0.02]];
        shape(205, 1.4, body);
        g.save();
        g.scale(0.93, 0.9);
        shape(120, 2.4, body);
        g.restore();
        // The skull, open at the face.
        g.lineWidth = Math.max(1.5, s * 0.06);
        shape(245, 0.9, [[-0.36, -0.46], [-0.7, -0.62], [-1.0, -0.3], [-0.92, 0.02], [-0.86, 0.3], [-0.54, 0.38], [-0.32, 0.22]], false);
        blob(s * -0.62, s * -0.06, s * 0.2, s * 0.2, 0, 60, 3);
        blob(s * -0.38, s * -0.3, s * 0.05, s * 0.05, 0, 25, 0.8);
        g.setLineDash([Math.max(1, s * 0.045), Math.max(2, s * 0.075)]);
        g.lineCap = 'butt';
        g.lineWidth = Math.max(2, s * 0.09);
        shape(240, 0.7, [[-0.26, 0.2], [0.02, 0.42], [0.4, 0.48], [0.72, 0.2]], false);
        g.setLineDash([]);
        g.lineWidth = Math.max(2, s * 0.1);
        shape(215, 1.1, [[0.0, -0.06], [0.1, -0.34], [0.02, -0.5], [-0.12, -0.44]], false);
        blob(s * 0.2, s * 0.06, s * 0.1, s * 0.09, 0, 25, 1.2);
      }
      g.restore();
    }
    // Grain that lies along the beams, and the fan itself.
    const img = g.getImageData(0, 0, W, H), px = img.data, ax = W / 2, ay = -0.16 * H, grain = [];
    for (let i = 0; i < 4096; i++) grain.push(0.55 + rnd() * 0.85);
    for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
      const i = (y * W + x) * 4, dx = x - ax, dy = y - ay, r = Math.hypot(dx, dy), a = Math.atan2(dx, dy);
      const edge = Math.min(1, Math.max(0, (0.68 - Math.abs(a)) * 60)) * Math.min(1, Math.max(0, (r - H * 0.24) / 3)) * Math.min(1, Math.max(0, (H * 1.12 - r) / 3));
      const v = px[i] * grain[(Math.floor(r / 1.6) * 71 + Math.floor((a + 1) * 130) * 29) & 4095] * (1.1 - 0.35 * r / (H * 1.12)) * edge;
      px[i] = v * 0.97; px[i + 1] = v; px[i + 2] = Math.min(255, v * 1.05);
    }
    g.filter = 'none';
    g.putImageData(img, 0, 0);
    return soft;
  }

  const size = (b) => `${b.mm < 10 ? `${b.mm.toFixed(1)} mm` : b.mm < 100 ? `${Math.round(b.mm)} mm` : `${(b.mm / 10).toFixed(1)} cm`}, ${b.g < 1 ? 'under 1 g' : b.g < 1000 ? `${Math.round(b.g)} g` : `${(b.g / 1000).toFixed(2)} kg`}`;
  function scanCard(scan) {
    if (!pictures.has(scan.at)) pictures.set(scan.at, drawScan(scan).toDataURL('image/webp', 0.85));
    const kids = count(scan.babies.length, scan.eggs ? 'egg' : 'baby', scan.eggs ? 'eggs' : 'babies');
    return el('figure', { class: 'scan' }, el('img', { src: pictures.get(scan.at), width: '400', height: '300', alt: `Scan in week ${weekOf(scan.week10)}: ${kids}` }),
      el('figcaption', {}, el('span', { class: 'stat-line' }, el('b', {}, `Week ${weekOf(scan.week10)}`), el('span', { class: 'hint' }, date(scan.at))),
        ...scan.babies.map((b, i) => el('span', { class: 'stat-line' }, el('span', { class: 'dim' }, scan.babies.length > 1 ? `${scan.eggs ? 'Egg' : 'Baby'} ${i + 1}` : 'Heartbeat'), el('span', {}, `${b.bpm} bpm`), el('span', { class: 'dim' }, size(b))))));
  }

  function scans() {
    const n = book.now, early = n && n.week10 < 60;
    const take = n && button('Take a scan', () => preg({ do: 'scan' }), 'small primary');
    if (take && early) take.disabled = true;
    return [section(['Scans', take], el('p', { class: 'hint' }, 'Made up to fit the week. Shows how many there are.'),
      n?.scans.length ? el('div', { class: 'scans' }, ...[...n.scans].reverse().map(scanCard))
        : nothing(!n ? 'You can scan while pregnant. Old scans are in the journal.' : early ? 'There is something to see from week 6.' : 'No scans yet.'))];
  }

  // --- others -----------------------------------------------------------------
  function others() {
    const plan = integ?.adult.pregnancy.plan, on = !!plan?.sire, now = Date.now();
    const head = ['Carrying yours', on && button('I finished inside someone', async () => {
      if (await ask(`${nums().sire}% chance. You find out when the wait is over.`, { title: 'Did you finish inside someone?', ok: 'Yes' })) preg({ do: 'sired' });
    })];
    const intro = el('p', { class: 'hint' }, on ? 'People you got pregnant.'
      : 'Turn on "I can get others pregnant" in Pregnancy first.');
    return [section(head, intro, ...(book.others.length ? book.others.map((o) => {
      const wait = !o.known, left = (ms) => pregPage.long(ms / 1000);
      const kids = o.babies ? count(o.babies, 'baby', 'babies') : 'how many is a surprise until week 12';
      const inside = o.eggs ? count(o.babies, 'egg', 'eggs') : kids, more = o.shared && (o.labor ? 'In labor.' : o.paused ? 'Paused.' : '');
      if (o.missed) return el('div', { class: 'other' }, el('div', { class: 'row flat' }, el('span', {}, el('b', {}, 'It didn\'t take'),
        el('span', { class: 'hint' }, `${date(o.id)}, ${count(o.times, 'time', 'times')}.${o.theirs ? '' : ` Your chance is ${nums().sire}%.`}`)),
      el('span', { class: 'acts' }, button('Close', () => preg({ do: 'other_drop', id: o.id })))));
      return el('div', { class: 'other' },
        el('div', { class: 'row flat' }, el('span', {}, el('b', {}, wait ? 'Will it take?' : o.name ? who(o.name) : 'Someone'), o.shared && ' ', o.shared && el('span', { class: 'status working' }, 'Shared'),
          el('span', { class: 'hint' }, wait ? `${date(o.id)}, ${count(o.times, 'time', 'times')}. The answer is ${o.until > now ? `in ${left(o.until - now)}` : 'coming'}.`
            : o.born ? `Born ${date(o.born)}: ${inside}` : `Week ${weekOf(o.week10)}, ${o.babies ? inside : kids}. ${more || (o.due > now ? `Due in ${left(o.due - now)} (${date(o.due)})` : 'Any time now.')}`)),
        el('span', { class: 'acts' }, wait && !o.shared && button('Find out now', () => preg({ do: 'other_find_out', id: o.id })),
          button('Delete', async () => { if (await ask(o.shared ? 'You stop following it.' : 'It is deleted from this PC.', { title: 'Delete this one?', ok: 'Delete', danger: true })) preg({ do: 'other_drop', id: o.id }); }, 'small danger'))),
        el('div', { class: 'who' }, ...picker({ name: o.name, people: o.people, guessed: o.guessed }, (name) => preg({ do: 'other_name', id: o.id, name }), () => preg({ do: 'forget', id: o.id }))));
    }) : [nothing('Nobody yet.')]))];
  }

  // --- calendar ---------------------------------------------------------------
  const key = (ms) => { const d = new Date(ms); return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`; };
  /** What happened, or will, by day: [kind, text]. */
  function events() {
    const by = new Map(), add = (ms, kind, text) => { const k = key(ms); by.set(k, [...(by.get(k) ?? []), [kind, text]]); };
    const diary = (d) => {
      for (const n of d.notes) add(n.at, n.kind === 'mine' ? 'note' : 'event', n.kind === 'mine' && streaming() ? 'A note, hidden while you stream' : n.text);
      for (const s of d.scans) add(s.at, 'scan', `Scan in week ${weekOf(s.week10)}`);
    };
    if (book.now) {
      diary(book.now);
      const p = status?.integrations?.pregnancy ?? status?.integrations?.preg?.kept;
      if (p?.due_at) add(p.due_at * 1000, 'due', 'Due date');
    }
    for (const p of book.past) diary(p.diary);
    for (const o of book.others) if (o.known && !o.missed) {
      const name = o.name ? who(o.name) : 'Someone';
      add(o.id, 'event', `${name} got pregnant from you`);
      add(o.born ?? o.due, o.born ? 'event' : 'due', o.born ? `${name} had your baby` : `${name} is due`);
    }
    return by;
  }

  function calendar() {
    const today = new Date();
    month ??= new Date(today.getFullYear(), today.getMonth(), 1);
    const by = events(), first = new Date(month), step = (n) => { month = new Date(month.getFullYear(), month.getMonth() + n, 1); day = null; render(true); };
    // The week starts on Monday or Sunday, as this PC has it.
    const info = new Intl.Locale(navigator.language), start = (info.getWeekInfo?.() ?? info.weekInfo)?.firstDay ?? 7;
    first.setDate(1 - ((first.getDay() - start % 7 + 7) % 7));
    const days = Array.from({ length: 42 }, (_, i) => new Date(first.getFullYear(), first.getMonth(), first.getDate() + i));
    const pick = day ?? key(today), list = by.get(pick) ?? [];
    const picked = days.find((d) => key(d) === pick);
    return [section([month.toLocaleDateString(undefined, { month: 'long', year: 'numeric' }), el('span', { class: 'acts' }, button('Back', () => step(-1)), button('Today', () => { month = null; day = null; render(true); }), button('Next', () => step(1)))],
      el('div', { class: 'cal' }, ...days.slice(0, 7).map((d) => el('span', { class: 'hint' }, d.toLocaleDateString(undefined, { weekday: 'short' }))),
        ...days.map((d) => {
          const k = key(d), ev = by.get(k) ?? [];
          return el('button', { class: `${d.getMonth() === month.getMonth() ? '' : 'off '}${k === key(today) ? 'today ' : ''}${k === pick ? 'on' : ''}`, 'aria-label': `${d.toLocaleDateString(undefined, { dateStyle: 'long' })}${ev.length ? `, ${count(ev.length, 'entry', 'entries')}` : ''}`,
            onclick: () => { day = k; render(true); } }, String(d.getDate()), el('span', { class: 'dots' }, ...[...new Set(ev.map(([t]) => t))].map((t) => el('i', { class: t }))));
        })),
      el('div', { class: 'legend hint' }, ...[['event', 'Happened'], ['note', 'Your notes'], ['scan', 'Scans'], ['due', 'Due']].map(([t, x]) => el('span', {}, el('i', { class: t }), x))),
      picked && el('div', { class: 'sub-h' }, picked.toLocaleDateString(undefined, { dateStyle: 'full' })),
      ...(picked ? (list.length ? list.map(([t, x]) => el('div', { class: 'cal-line' }, el('i', { class: t }), el('span', { class: 'text' }, x))) : [nothing('Nothing on this day.')]) : []))];
  }

  // --- achievements and the card ------------------------------------------------
  const awards = () => {
    const list = book.awards;
    return [section(['Achievements', el('span', { class: 'hint' }, `${list.filter((a) => a.at).length} of ${list.length}`)],
      !integ?.adult.sps.enabled && el('p', { class: 'hint' }, 'Some of these need the SPS stats integration.'),
      el('div', { class: 'awards' }, ...[...list].sort((a, b) => !!b.at - !!a.at).map((a) => el('div', { class: a.at ? 'got' : '' },
        el('img', { src: `awards/${a.id}.webp`, width: '64', height: '64', alt: '', loading: 'lazy' }),
        el('div', {}, el('b', {}, a.name), el('span', { class: 'hint' }, a.how), awardStep(a) ?? el('span', { class: 'hint' }, a.at ? date(a.at) : 'Not yet'))))))];
  };

  /** A picture to share. It never has a name on it. */
  async function drawCard() {
    const p = status?.integrations?.pregnancy ?? status?.integrations?.preg?.kept, n = book?.now;
    if (!p?.pregnant) return null;
    const week = pregPage.weekOf(p), W = 1200, H = 630, c = el('canvas', { width: W, height: H }), g = c.getContext('2d');
    const back = g.createLinearGradient(0, 0, W, H);
    back.addColorStop(0, '#2a1626');
    back.addColorStop(1, '#0f0c14');
    g.fillStyle = back;
    g.fillRect(0, 0, W, H);
    const last = n?.scans.at(-1);
    const pic = p.eggs ? drawScan(last?.eggs ? last : { at: n?.began ?? 1, week10: Math.max(60, p.week10 ?? 0), eggs: true, babies: Array.from({ length: Math.max(1, Math.min(40, p.children)) }, (_, i) => ({ pose: i % 4 })) })
      : null;
    g.save();
    g.beginPath();
    g.roundRect(50, 90, 600, 450, 28);
    g.clip();
    if (pic) g.drawImage(pic, 50, 90, 600, 450);
    else await pregPage.paint(g, { week, count: Math.max(1, p.children), kin: p.kin }, [50, 90, 600, 450]);
    g.restore();
    const text = (t, y, font, color) => { g.font = `${font} "Segoe UI", system-ui, sans-serif`; g.fillStyle = color; g.fillText(t, 700, y, 450); };
    text(`Week ${Math.floor(week)}`, 185, '700 84px', '#ffffff');
    text(pregPage.third(week), 235, '400 32px', '#d9b8cc');
    g.fillStyle = '#4a3444';
    g.beginPath(); g.roundRect(700, 270, 450, 18, 9); g.fill();
    g.fillStyle = '#ed79b5';
    g.beginPath(); g.roundRect(700, 270, Math.max(18, 4.5 * Math.min(100, p.progress)), 18, 9); g.fill();
    const rows = [p.children ? count(p.children, p.eggs ? 'egg' : 'baby', p.eggs ? 'eggs' : 'babies') : 'How many is a surprise', pregPage.toGo(week)];
    const total = n?.kicks.reduce((a, b) => a + b, 0);
    if (total) rows.push(count(total, 'kick', 'kicks'));
    if (n?.natures.length === 1) rows.push(NATURES[n.natures[0]]?.[0]);
    rows.forEach((r, i) => text(r, 350 + i * 50, '400 34px', '#f5e9f0'));
    text('nyamote', 590, '600 26px', '#a58a99');
    return c;
  }

  async function makeCard() {
    try { card = await drawCard(); } catch { card = null; }
    render(true);
  }

  function cardPart() {
    const say = el('span', { class: 'hint' });
    return section(['A card to share', button(card ? 'Draw again' : 'Make a card', makeCard)],
      card ? el('div', { class: 'share-card' }, card, el('div', { class: 'row flat' }, say, el('span', { class: 'acts' },
        button('Copy', async () => {
          try {
            await navigator.clipboard.write([new ClipboardItem({ 'image/png': new Promise((ok) => card.toBlob(ok, 'image/png')) })]);
            say.textContent = 'Copied';
          } catch { say.textContent = 'Copying didn\'t work here. Save it instead.'; }
        }), button('Save to Pictures', async () => {
          try { say.textContent = `Saved as ${await invoke('save_card', { png: card.toDataURL('image/png').split(',')[1] })}`; }
          catch (err) { say.textContent = String(err); }
        }, 'small primary'))))
        : el('p', { class: 'hint' }, 'A picture to save or copy, without names.'));
  }

  // --- the page ---------------------------------------------------------------
  /** Draw the picked part again when the book, the view or what it depends on changed. */
  function render(force = false) {
    if ($('tab-preg').hidden || (!force && later(render))) return;
    const v = status?.integrations?.preg ?? {}, p = status?.integrations?.pregnancy ?? v.kept;
    if (book === null || rev !== v.rev) load();
    const mood = $('preg-mood');
    mood.textContent = p?.pregnant && !p.labor && pregPage.weekOf(p) >= 16 ? MOODS[v.mood] ?? '' : '';
    fill($('preg-views'), VIEWS.map(([id, name]) => el('button', { class: id === view ? 'on' : '', 'aria-pressed': String(id === view), onclick: () => { view = id; render(true); } },
      id === 'others' && v.others ? `${name} · ${v.others}` : name)));
    $('preg-now').hidden = view !== 'now';
    $('preg-later').hidden = view !== 'now';
    if (!p?.pregnant) card = null;
    if (!book) return;
    // The times left are in minutes at best; the hour moves the kick chart.
    const k = JSON.stringify([view, rev, streaming(), p?.pregnant, Math.floor(Date.now() / (['others', 'nursery'].includes(view) ? 6e4 : HOUR)), integ?.adult.pregnancy.plan?.sire, integ?.adult.pregnancy.plan?.join, view === 'check' && [v.can_try, v.trying, v.running], view === 'calendar' && p?.due_at]);
    const box = $('preg-more'), typing = box.contains(document.activeElement) && document.activeElement.matches('textarea, input, select') && document.activeElement.value
      || [...box.querySelectorAll('textarea')].some((t) => t.value.trim());
    // A stream that starts hides the names at once, also while something is being written.
    const hides = hid !== streaming(), drafts = hides ? [...box.querySelectorAll('textarea')].map((t) => t.value) : [];
    if (!force && (k === drawn || typing && !hides)) return;
    [drawn, hid] = [k, streaming()];
    const n = book.now;
    const parts = { now: () => [n && p?.pregnant && el('div', { class: 'grid2' }, parent(n), kicks(n)), n && p?.pregnant && v.running && pregFamily.joinIn(n), p?.pregnant && cardPart()],
      journal, scans, others, nursery: () => pregFamily.nursery(book), partners: () => pregFamily.partners(book), check: () => pregFamily.check(), calendar, awards }[view]();
    keepFocus(box, () => box.replaceChildren(...parts.filter(Boolean)));
    if (!force) box.querySelectorAll('textarea').forEach((t, i) => { t.value ||= drafts[i] ?? ''; });
  }

  return { render, open: (v) => { view = v; render(true); }, who, streaming, drawScan, section, button, nothing, date };
})();
