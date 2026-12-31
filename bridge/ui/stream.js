// The Streaming page: start and stop, what each tip or follow does, the platforms, and the widgets for OBS. Uses the
// helpers of app.js, which runs after this file.
'use strict';

const streamPage = (() => {
  const VIEWS = [['live', 'Live'], ['actions', 'Actions'], ['platforms', 'Platforms'], ['widgets', 'Widgets']];
  const LEVELS = [['avatar', 'Avatar only'], ['devices', 'Toys, vest and e-stim'], ['shockers', 'Shockers too']];
  const KINDS = [['tip', 'Tip'], ['tokens', 'Joystick tokens'], ['bits', 'Bits'], ['sub', 'Sub'], ['follow', 'Follow'], ['raid', 'Raid'], ['reward', 'Channel points'], ['command', 'Chat command'], ['hand', 'Only by hand']];
  /** What the amount counts, for the kinds that have one. */
  const UNITS = { tip: null, tokens: 'tokens', bits: 'bits', sub: 'subs', raid: 'raiders' };
  const DOES = {
    dice: ['Roll the dice', 'avatar', () => ({ do: 'dice' })],
    preset: ['Use a preset', 'avatar', () => ({ do: 'preset', look: status?.looks?.[0]?.id ?? 0 })],
    vote: ['Vote in chat', 'avatar', () => ({ do: 'vote', looks: (status?.looks ?? []).slice(0, 4).map((l) => l.id), secs: 60 })],
    control: ['Change a control', 'avatar', () => ({ do: 'control', param: '', value: 1, secs: 30 })],
    wheel: ['Spin the wheel', 'avatar', () => ({ do: 'wheel', actions: (cfg()?.actions ?? []).filter((a) => a.does.do !== 'wheel' && a.id !== open).slice(0, 12).map((a) => a.id) })],
    grow: ['Grow', 'avatar', () => ({ do: 'grow', smaller: false, steps: 1, per: 0 })],
    sweat: ['Sweat', 'avatar', () => ({ do: 'sweat', amount: 80, secs: 60 })],
    heat: ['Heat', 'avatar', () => ({ do: 'heat', minutes: 10 })],
    body: ['Body', 'avatar', () => ({ do: 'body', what: 'kick' })],
    toys: ['Toys', 'devices', () => ({ do: 'toys', shape: 'wave', strength: 50, secs: 10 })],
    pattern: ['Saved pattern', 'devices', () => ({ do: 'pattern', pattern: saved()[0]?.[0] ?? 0, strength: 50, secs: 10 })],
    levels: ['Tip levels for toys', 'devices', () => ({ do: 'levels', steps: LADDER.map(([min, shape, strength, secs]) => ({ min, shape, strength, secs })) })],
    edge: ['Edge', 'devices', () => ({ do: 'edge', strength: 80, rise: 15, deny_s: 30, secs: 600 })],
    deny: ['Deny', 'devices', () => ({ do: 'deny', secs: 30 })],
    vest: ['Haptic vest', 'devices', () => ({ do: 'vest', strength: 50, secs: 3 })],
    tug: ['Tug of war', 'devices', () => ({ do: 'tug', kind: money(), unit: money() === 'tip' ? 5 : 50, step: 10, strength: 80, deny_s: 60, secs: 180 })],
    guess: ['How long will I last?', 'avatar', () => ({ do: 'guess', most: 30, prizes: prizesOf(open).slice(0, 4).map((a) => a.id) })],
    auction: ['Top tip gets control', 'avatar', () => ({ do: 'auction', kind: money(), secs: 120, minutes: 5 })],
    estim: ['E-stim', 'devices', () => ({ do: 'estim', channel: 0, strength: 5, secs: 10 })],
    shock: ['Shocker', 'shockers', () => ({ do: 'shock', shocker: shockers()[0]?.[0] ?? '', action: 'vibrate', intensity: 20, ms: 1000 })],
  };
  const PLATFORMS = { twitch: 'Twitch', joystick: 'Joystick.tv', youtube: 'YouTube', kick: 'Kick', tips: 'Tip pages', address: 'Other tools' };
  const WIDGETS = [['alert', 'Alert'], ['menu', 'Menu'], ['goal', 'Goal'], ['now', 'Running now'], ['queue', 'Queue'], ['vote', 'Vote'], ['wheel', 'Wheel'], ['auction', 'Top tip'], ['top', 'Top supporters'], ['latest', 'Latest supporter'], ['height', 'Height'], ['heart', 'Heart rate'], ['music', 'Music'],
    ['tug', 'Tug of war'], ['guess', 'How long'], ['edge', 'Edge'], ['counts', 'Thrusts and more'], ['belly', 'Pregnancy'], ['prey', 'Vore']];
  /** These are never on an SFW widget. */
  const ADULT = ['tug', 'guess', 'edge', 'counts', 'belly', 'prey'];
  const SHAPES = [['steady', 'Steady'], ['pulse', 'Pulse'], ['wave', 'Wave'], ['climb', 'Climb']];
  const LADDER = [[10, 'steady', 20, 5], [50, 'pulse', 40, 10], [100, 'wave', 60, 20], [500, 'climb', 100, 60]];
  const BODY = [['kick', 'The baby kicks'], ['belly', 'Belly swells'], ['breasts', 'Breasts swell'], ['balls', 'Balls swell'], ['milk', 'Milk me'], ['tickle', 'Tickle me']];
  /** What a combo makes longer. */
  const LASTS = ['control', 'sweat', 'toys', 'pattern', 'levels', 'vest', 'estim'];
  const ALWAYS = ['heat', 'toys', 'pattern', 'levels', 'edge', 'deny', 'tug', 'guess', 'body', 'estim', 'shock'];
  /** What people pay with, and which of these the best guess can pick. */
  const PAID = KINDS.slice(0, 4);
  const BESIDE = ['guess', 'auction'];
  const prizesOf = (id) => (cfg()?.actions ?? []).filter((a) => a.id !== id && !BESIDE.includes(a.does.do));
  const order = (l) => LEVELS.findIndex(([id]) => id === l);

  let view = 'live';
  /** The action whose settings are open. */
  let open = null;
  /** The platform whose page opens as soon as its address is there. */
  let signing = null;
  const widget = { show: 'alert', nsfw: false, colour: '#a970ff', of: '' };

  const cfg = () => integ?.streaming;
  /** The wearer's own toy patterns from the website. */
  const saved = () => status?.integrations?.patterns?.saved ?? [];
  const live = () => status?.integrations?.show ?? {};
  const send = async (cmd, args) => {
    try { await invoke(cmd, args); showError('stream-error', null); } catch (err) { showError('stream-error', err); }
  };
  const run = (cmd) => send('stream', { cmd });
  const btn = (text, onclick, cls = '') => el('button', { class: `small ${cls}`, onclick }, text);
  const logo = (id) => el('img', { class: 'il', src: `logos/${id}.png`, alt: '' });
  const set = (f) => (n, v) => { n.streaming[f] = v; };

  function shockers() {
    const i = integ, os = i.adult.openshock, ps = i.adult.pishock;
    return [...Object.entries(os.enabled ? os.shockers : {}).filter(([, s]) => s.exposed).map(([id, s]) => [id, s.name || id]),
      ...Object.entries(ps.enabled ? ps.shockers : {}).filter(([, s]) => s.caps.exposed).map(([id, s]) => [`ps:${id}`, s.caps.name || `PiShock ${id}`])];
  }

  // --- the tile on Integrations ---

  function state(i, l) {
    const s = i.streaming, links = l.show?.links ?? [];
    if (!s?.enabled) return ['off', 'Off'];
    const bad = links.find((x) => x.is === 'failed');
    if (bad) return ['warn', bad.why];
    if (l.show?.running) return ['ok', 'Running'];
    return ['ok', s.actions.length ? 'Ready' : 'No actions yet'];
  }

  const cards = (i) => [card(toggle('Streaming', 'Tips, follows and chat start things on your avatar.', !!i.streaming?.enabled, set('enabled')),
    i.streaming?.enabled && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Actions, platforms and widgets'), btn('Open', () => showTab('stream'))))];

  // --- live ---

  const secs = (ms) => `${Math.max(0, Math.ceil(ms / 1000))} s`;

  const times = (name, n) => n > 1 ? `${name} ×${n}` : name;
  const unitOf = (kind, currency) => kind === 'tip' ? currency : UNITS[kind];

  function got(kind, n, currency) {
    if (kind === 'follow') return count(n, 'follow', 'follows');
    if (kind === 'reward') return count(n, 'reward', 'rewards');
    return `${num.format(n)} ${n === 1 && kind !== 'tip' ? (unitOf(kind, currency) ?? '').replace(/s$/, '') : unitOf(kind, currency) ?? ''}`.trim();
  }

  /** What one stream came to. */
  function pastRow(p) {
    const mins = Math.round((p.ended - p.started) / 60000), long = mins < 60 ? `${mins} min` : `${Math.floor(mins / 60)} h ${mins % 60} min`;
    const day = new Date(p.started).toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' });
    const paid = p.ran.filter((r) => ['tip', 'tokens', 'bits', 'sub'].includes(r.kind) && r.amount > 0);
    // The most of each kind: tokens and dollars can't be compared.
    const best = ['tip', 'tokens', 'bits', 'sub'].map((k) => paid.filter((r) => r.kind === k).sort((a, b) => b.amount - a.amount)[0]).filter(Boolean);
    return el('div', { class: 'row' }, el('span', {}, `${day}, ${long}`,
      el('span', { class: 'hint' }, p.got.map(([k, n]) => got(k, n, p.currency)).join(' · ')),
      p.ran.length > 0 && el('span', { class: 'hint' }, `Most often: ${p.ran.slice(0, 3).map((r) => times(r.name, r.times)).join(', ')}`),
      best.length > 0 && el('span', { class: 'hint' }, `Earned most: ${best.map((r) => `${r.name}, ${got(r.kind, r.amount, p.currency)}`).join(' · ')}`)));
  }

  const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

  function guessRows(g) {
    const b = g.best, drop = btn('End', () => run({ do: 'drop', what: 'guess' }));
    if (b) return [el('div', { class: 'row head' }, 'How long will I last?'), el('div', { class: 'row' }, el('span', {}, `You lasted ${clock(b.lasted)}`, el('span', { class: 'hint' }, `Best guess: ${b.min} min${b.who ? `, ${b.who}` : ''}`)), el('span', { class: 'dim' }, b.picked ?? (b.prizes.length ? 'They pick now' : '')))];
    return [el('div', { class: 'row head' }, 'How long will I last?'),
      el('div', { class: 'row' }, el('span', {}, clock(Math.max(0, Date.now() - g.from) / 1000), el('span', { class: 'hint' }, plural(g.guesses, 'guess', 'guesses'))), el('span', { class: 'num' }, btn('I came', () => run({ do: 'came' }), 'primary'), drop))];
  }

  function auctionRows(a) {
    const best = a.best ? `${num.format(a.best)} ${unitOf(a.kind, a.currency)}${a.who ? `, ${a.who}` : ''}` : 'No tip yet';
    return [el('div', { class: 'row head' }, 'Top tip'), el('div', { class: 'row' }, el('span', {}, best, el('span', { class: 'hint' }, a.won ? 'They type !join and a code to come in.' : `${secs(a.until - Date.now())} left`)), btn('End', () => run({ do: 'drop', what: 'auction' })))];
  }

  function liveView(l, s) {
    const off = !l.running && !status?.sharing;
    const notes = [...(l.notes ?? [])].reverse();
    const edge = l.edge && (l.edge.level > 0 || l.edge.denied) && l.edge;
    return [
      card(el('div', { class: 'row' }, el('span', {}, el('b', {}, l.paused ? 'On a break' : l.running ? 'Running' : 'Stopped'),
        el('span', { class: 'hint' }, l.paused ? 'Every device is still. What waits goes on after it.' : l.running ? 'Your stream can start your actions.' : off ? 'Start sharing first.' : 'Nothing happens until you start.')),
        el('span', { class: 'num' }, l.running && el('button', { class: l.paused ? 'primary' : '', onclick: () => run({ do: 'break', on: !l.paused }) }, l.paused ? 'Go on' : 'Break'),
          el('button', l.running ? { class: 'danger', onclick: () => run({ do: 'stop' }) } : { class: 'primary', ...(off ? { disabled: '' } : {}), onclick: () => run({ do: 'start' }) }, l.running ? 'Stop' : 'Start'))),
        order(s.level) > 0 && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Devices ran'), el('span', {}, `${l.devices ?? 0} of ${s.most_devices}`)),
        edge && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Edge'), el('span', {}, edge.denied ? `Denied, ${secs(edge.denied - Date.now())}` : `${edge.level}%`)),
        l.target != null && el('div', { class: 'row' }, el('span', { class: 'dim' }, l.title || 'Goal'), el('span', { class: 'num' }, `${num.format(l.goal ?? 0)} of ${num.format(l.target)}`, btn('Reset', () => run({ do: 'reset_goal' }))))),
      card(el('div', { class: 'row head' }, 'Now'),
        l.now ? el('div', { class: 'row' }, el('span', {}, times(l.now.name, l.now.times), el('span', { class: 'hint' }, `${secs(l.now.ends - Date.now())} left`)), btn('Skip', () => run({ do: 'skip' }))) : el('div', { class: 'row dim' }, 'Nothing'),
        l.tug && el('div', { class: 'row' }, el('span', { class: 'dim' }, l.tug.pull > 0 ? 'Let them finish' : l.tug.pull < 0 ? 'Deny' : 'Nobody ahead'), el('span', {}, `${Math.abs(l.tug.pull)}%`)),
        ...(l.vote ?? []).map((o, n) => el('div', { class: 'row' }, el('span', {}, `${n + 1}  ${o.name}`), el('span', {}, plural(o.votes, 'vote', 'votes')))),
        l.queue?.length > 0 && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Next'), el('span', { class: 'ellipsis' }, l.queue.map((q) => times(q.name, q.times)).join(', ')))),
      l.guess && card(...guessRows(l.guess)),
      l.auction && card(...auctionRows(l.auction)),
      card(el('div', { class: 'row head' }, 'Recent'),
        ...(notes.length ? notes.slice(0, 12).map((n) => el('div', { class: 'row' }, el('span', {}, n.text), el('span', { class: 'dim' }, hm(n.at)))) : [el('div', { class: 'row dim' }, 'Nothing yet.')])),
      l.past?.length > 0 && card(el('div', { class: 'row head' }, 'Last streams'), ...l.past.slice(0, 5).map(pastRow)),
    ];
  }

  // --- actions ---

  const nameOf = (a) => a.name || DOES[a.does.do][0];

  function price(a, s) {
    const w = a.when, unit = unitOf(w.kind, s.currency);
    if (a.does.do === 'levels' && unit && a.does.steps.length > 1) return `${num.format(a.does.steps[0].min)} to ${num.format(a.does.steps.at(-1).min)} ${unit}`;
    if (w.kind === 'command') return w.text ? `!${w.text.replace(/^!+/, '')}` : 'No command yet';
    if (w.kind === 'reward') return w.text || 'No reward yet';
    const kind = KINDS.find(([k]) => k === w.kind)?.[1];
    return unit && w.min > 1 ? `${num.format(w.min)} ${unit}` : w.kind === 'tip' || w.kind === 'tokens' ? 'Any tip' : kind;
  }

  /** The tip levels, one line each. */
  function stepRows(a, put, s) {
    const d = a.does, unit = unitOf(a.when.kind, s.currency);
    const cell = (n, k, name, max, after) => {
      const input = el('input', { type: 'number', min: '1', max: String(max), 'aria-label': `${name}, level ${n + 1}`, onchange: (e) => {
        const v = Math.round(Number(e.target.value));
        if (!e.target.value || !Number.isFinite(v)) return draw(true);
        saveInteg((x) => put(x, (y) => { y.does.steps[n][k] = Math.min(max, Math.max(1, v)); }));
      } });
      input.value = String(d.steps[n][k]);
      return el('span', { class: 'num' }, input, el('span', { class: 'dim' }, after));
    };
    return [...d.steps.map((x, n) => {
      const shape = el('select', { 'aria-label': `Pattern, level ${n + 1}`, onchange: (e) => saveInteg((y) => put(y, (z) => { z.does.steps[n].shape = e.target.value; })) }, ...SHAPES.map(([v, t]) => el('option', { value: v }, t)));
      shape.value = x.shape;
      return el('div', { class: 'row steps' }, unit ? cell(n, 'min', 'From', 1000000, unit) : el('span', { class: 'dim' }, `Level ${n + 1}`), shape, cell(n, 'strength', 'Strength', 100, '%'), cell(n, 'secs', 'Lasts', 120, 's'),
        d.steps.length > 1 && el('button', { class: 'small', 'aria-label': `Remove level ${n + 1}`, onclick: () => saveInteg((y) => put(y, (z) => { z.does.steps.splice(n, 1); })) }, '✕'));
    }), el('div', { class: 'row' }, el('span', { class: 'hint' }, unit ? 'The highest one that fits runs.' : 'Only tips, tokens, bits, subs and raids have levels.'),
      d.steps.length < 8 && btn('Add', () => saveInteg((y) => put(y, (z) => { const last = z.does.steps.at(-1); z.does.steps.push({ ...last, min: last.min * 2, strength: Math.min(100, last.strength + 10) }); }))))];
  }

  /** The settings of what an action does. */
  function doesRows(a, put, s) {
    const d = a.does, f = (k) => (n, v) => put(n, (x) => { x.does[k] = v; }), num_ = (k) => (n, v) => put(n, (x) => { x.does[k] = Number(v); });
    const time = (max) => numberRow('Lasts', d.secs, 1, max, f('secs'), 's');
    const looks = status?.looks ?? [];
    switch (d.do) {
      case 'preset': {
        const known = looks.some((l) => l.id === d.look);
        return [selectRow('Preset', String(d.look), [...(known ? [] : [[String(d.look), looks.length ? 'Pick one' : 'None on this avatar']]), ...looks.map((l) => [String(l.id), l.name])], num_('look'))];
      }
      case 'vote':
        return [...looks.map((l) => {
          const on = d.looks.includes(l.id);
          return toggle(l.name, '', on, (n, v) => put(n, (x) => { x.does.looks = v ? [...d.looks, l.id].slice(-4) : d.looks.filter((y) => y !== l.id); }));
        }), el('p', { class: `hint foot-note${d.looks.length < 2 ? ' warn' : ''}` }, looks.length ? 'Pick 2 to 4 presets.' : 'This avatar has no presets.'),
        numberRow('Lasts', d.secs, 10, 300, f('secs'), 's')];
      case 'control': {
        const p = avatarParams.find((x) => x.name === d.param), kind = p?.kind ?? (!Number.isInteger(d.value) ? 'float' : d.value > 1 ? 'int' : 'bool');
        const pick = pickButton(d.param, 'Pick one', { title: 'Control to change', fits: (x) => x.writable }, (name) => {
          saveInteg((n) => put(n, (x) => { x.does.param = name.slice(0, 128); x.does.value = 1; }));
        });
        return [el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Control'), pick),
          paramNote(d.param) && el('p', { class: 'hint warn foot-note' }, paramNote(d.param)),
          d.param && kind === 'bool' && selectRow('Set to', d.value > 0.5 ? '1' : '0', [['1', 'On'], ['0', 'Off']], num_('value')),
          d.param && kind === 'float' && numberRow('Set to', Math.round(d.value * 100), -100, 100, (n, v) => put(n, (x) => { x.does.value = v / 100; }), '%'),
          d.param && kind === 'int' && numberRow('Set to', d.value, 0, 255, f('value')), time(600)];
      }
      case 'toys':
        return [selectRow('Pattern', d.shape, SHAPES, f('shape')), numberRow('Strength', d.strength, 1, 100, f('strength'), '%'), time(120)];
      case 'pattern': {
        const list = saved(), known = list.some(([id]) => id === d.pattern);
        return [selectRow('Pattern', String(d.pattern), [...(known ? [] : [[String(d.pattern), list.length ? 'Pick one' : 'None saved yet']]), ...list.map(([id, name]) => [String(id), name])], num_('pattern')),
          numberRow('Strength', d.strength, 1, 100, f('strength'), '%'), time(120), el('p', { class: 'hint foot-note' }, 'Draw yours on the website, under Patterns.')];
      }
      case 'sweat':
        return [numberRow('How much', d.amount, 1, 100, f('amount'), '%'), time(600), openRow('sweat', !!integ.sweat?.enabled, 'Sweat', 'Turn on Sweat, or nothing happens.')];
      case 'heat':
        return [numberRow('Lasts', d.minutes, 1, 60, f('minutes'), 'min'), !(integ.adult.kink.enabled && integ.adult.kink.heat.on) && openRow('kink', false, 'Kinks', 'Turn on Heat in Kinks first.')];
      case 'levels':
        return stepRows(a, put, s);
      case 'edge':
        return [numberRow(['Each adds', 'It falls again by itself. A bigger tip adds more.'], d.rise, 1, 100, f('rise'), '%'), numberRow('Strength at the top', d.strength, 1, 100, f('strength'), '%'),
          numberRow(['Denied for', 'At 100% every toy stops this long.'], d.deny_s, 1, 300, f('deny_s'), 's'), time(900)];
      case 'deny':
        return [numberRow(['Lasts', 'Every toy stops at once, also for viewers.'], d.secs, 1, 300, f('secs'), 's')];
      case 'tug':
        return [selectRow('They pull with', d.kind, PAID, f('kind')), numberRow(['Each', `${d.step}% to their side.`], d.unit, 1, 1000000, f('unit'), unitOf(d.kind, s.currency)), numberRow('Moves it', d.step, 1, 100, f('step'), '%'),
          numberRow('Strongest', d.strength, 1, 100, f('strength'), '%'), numberRow('Denied for', d.deny_s, 1, 300, f('deny_s'), 's'), time(600),
          el('p', { class: 'hint foot-note' }, 'Chat types 1 to let you finish or 2 to deny you.')];
      case 'guess': {
        const can = prizesOf(a.id), speech = integ.speech;
        return [numberRow('At most', d.most, 1, 60, f('most'), 'min'),
          can.length > 0 && el('div', { class: 'row dim' }, 'The best guess picks from'),
          ...can.map((x) => toggle(nameOf(x), order(DOES[x.does.do][1]) > order(s.level) ? 'Not allowed yet' : '', d.prizes.includes(x.id), (n, v) => put(n, (y) => { y.does.prizes = v ? [...d.prizes, x.id].slice(-4) : d.prizes.filter((z) => z !== x.id); }))),
          el('p', { class: 'hint foot-note' }, speech.enabled && speech.cum.enabled && speech.cum.mic ? 'Your voice stops the clock, or press "I came" on Live.' : 'Press "I came" on Live to stop the clock.'),
          !(speech.enabled && speech.cum.enabled && speech.cum.mic) && openRow('speech', speech.enabled, 'Speech recognition', 'With your microphone, your voice stops it.')];
      }
      case 'auction':
        return [selectRow('Counts', d.kind, PAID, f('kind')), time(600), numberRow('They stay', d.minutes, 1, 60, f('minutes'), 'min'),
          el('p', { class: 'hint foot-note' }, 'They come in through a panel that asks you first.')];
      case 'body':
        return [selectRow('What', d.what, BODY, f('what')), el('p', { class: 'hint foot-note' }, d.what === 'kick' ? 'Kicks on toys or shockers need those allowed above.' : 'Uses your settings under Kinks.')];
      case 'grow':
        return [selectRow('Way', d.smaller ? '1' : '0', [['0', 'Bigger'], ['1', 'Smaller']], (n, v) => put(n, (x) => { x.does.smaller = v === '1'; })),
          numberRow('Steps', d.steps, 1, 20, f('steps')),
          UNITS[a.when.kind] !== undefined && numberRow(['For each', '0: the same for any amount.'], d.per, 0, 1000000, f('per'), unitOf(a.when.kind, s.currency)),
          openRow('height', integ.height.enabled, 'Height', 'Turn on Height, or nothing grows.')];
      case 'wheel': {
        const can = s.actions.filter((x) => x.does.do !== 'wheel');
        return [...can.map((x) => toggle(nameOf(x), order(DOES[x.does.do][1]) > order(s.level) ? 'Not allowed yet' : '', d.actions.includes(x.id), (n, v) => put(n, (y) => { y.does.actions = v ? [...d.actions, x.id].slice(-12) : d.actions.filter((z) => z !== x.id); }))),
          el('p', { class: `hint foot-note${d.actions.filter((id) => can.some((x) => x.id === id)).length < 2 ? ' warn' : ''}` }, can.length < 2 ? 'Add two other actions first.' : 'Pick 2 to 12 actions.')];
      }
      case 'vest':
        return [numberRow('Strength', d.strength, 1, 100, f('strength'), '%'), time(10)];
      case 'estim':
        return [selectRow('Channel', String(d.channel), [['0', 'A'], ['1', 'B']], num_('channel')), numberRow('Strength', d.strength, 1, 200, f('strength')), time(120)];
      case 'shock': {
        const list = shockers(), known = list.some(([id]) => id === d.shocker);
        return [selectRow('Shocker', d.shocker, [...(known ? [] : [[d.shocker, d.shocker ? 'Not on your panels' : 'None on your panels']]), ...list], f('shocker')),
          selectRow('It does', d.action, [['vibrate', 'Vibrate'], ['beep', 'Beep'], ['shock', 'Shock']], f('action')),
          d.action !== 'beep' && numberRow('Strength', d.intensity, 1, 100, f('intensity'), '%'),
          numberRow('Length', d.ms, 300, 30000, f('ms'), 'ms')];
      }
      default:
        return [el('p', { class: 'hint foot-note' }, 'Uses one of the presets of the avatar you wear.')];
    }
  }

  function actionCard(a, s) {
    const put = (n, change) => { const x = n.streaming.actions.find((y) => y.id === a.id); if (x) change(x); };
    const f = (k) => (n, v) => put(n, (x) => { x[k] = v; }), w = (k) => (n, v) => put(n, (x) => { x.when[k] = v; });
    const need = DOES[a.does.do][1], closed = order(need) > order(s.level), always = ALWAYS.includes(a.does.do);
    const unit = unitOf(a.when.kind, s.currency);
    const on = el('input', { type: 'checkbox', 'aria-label': `${nameOf(a)} on`, onchange: (e) => saveInteg((n) => f('on')(n, e.target.checked)) });
    on.checked = a.on;
    const top = el('div', { class: 'row' },
      el('button', { class: 'plain act-name', 'aria-expanded': String(open === a.id), onclick: () => { open = open === a.id ? null : a.id; draw(true); } },
        el('b', {}, nameOf(a)), el('span', { class: `hint${closed ? ' warn' : ''}` }, closed ? 'Not allowed yet' : [price(a, s), DOES[a.does.do][0]].join(' · '))),
      (a.nsfw || always) && el('span', { class: 'chip' }, 'NSFW'),
      btn('Try it', () => run({ do: 'run', id: a.id })),
      el('label', { class: 'switch' }, on, el('span', { class: 'knob' })));
    if (open !== a.id) return card(top);
    return card(top,
      textRow('Name', a.name, f('name'), { maxlength: '40', placeholder: DOES[a.does.do][0] }),
      selectRow('Starts with', a.when.kind, KINDS, (n, v) => put(n, (x) => { x.when = { ...x.when, kind: v, min: 1, text: '' }; })),
      unit && a.does.do !== 'levels' && numberRow('From', a.when.min, 1, 1000000, w('min'), unit),
      a.when.kind === 'command' && textRow('Command', a.when.text, w('text'), { maxlength: '60', placeholder: '!ears' }),
      a.when.kind === 'reward' && textRow('Reward', a.when.text, w('text'), { maxlength: '60', placeholder: 'Its title' }),
      a.when.kind !== 'hand' && selectRow('Platform', a.when.from ?? '', [['', 'Any'], ...Object.entries(PLATFORMS)], (n, v) => put(n, (x) => { x.when.from = v || null; })),
      selectRow('Does', a.does.do, Object.entries(DOES).filter(([k, d]) => k === a.does.do || order(d[1]) <= order(s.level)).map(([k, d]) => [k, d[0]]), (n, v) => put(n, (x) => { x.does = DOES[v][2](); })),
      ...doesRows(a, put, s),
      LASTS.includes(a.does.do) && toggle('Combo', 'The same again makes it longer.', a.combo, f('combo')),
      numberRow('Rest after', a.cooldown_s, 0, 3600, f('cooldown_s'), 's'),
      s.sounds.length > 0 && a.when.kind !== 'hand' && selectRow('Sound', a.sound ?? '', [['', 'Usual'], ...s.sounds.map((x) => [x.id, x.name])], (n, v) => put(n, (x) => { x.sound = v || null; })),
      !always && toggle('NSFW', 'Only NSFW platforms can start it.', a.nsfw, f('nsfw')),
      el('div', { class: 'row' }, el('span'), btn('Remove', async () => {
        if (await ask('', { title: `Remove ${nameOf(a)}?`, ok: 'Remove', danger: true })) saveInteg((n) => { n.streaming.actions = n.streaming.actions.filter((x) => x.id !== a.id); });
      }, 'danger')));
  }

  /** Ready-made actions. They fit the platform that is signed in and the avatar worn now. */
  const SETS = {
    sfw: ['SFW starter', 'Surprise presets, a vote and a wheel.', () => {
      const looks = (status?.looks ?? []).slice(0, 4).map((l) => l.id), all = [{ name: 'Surprise outfit', when: { kind: 'follow' }, does: { do: 'dice' }, cooldown_s: 30 }];
      if (looks.length > 1) all.push({ name: 'Pick my outfit', when: { min: 5 }, does: { do: 'vote', looks, secs: 60 }, cooldown_s: 60 });
      all.push(...parts(/ear|tail|wing|blush/i, 2));
      if (all.length > 1) all.push({ name: 'Spin the wheel', when: { kind: 'sub' }, does: { do: 'wheel', actions: all.map((_, n) => n) }, cooldown_s: 30 });
      return all;
    }],
    toys: ['Toy show', 'Tip levels, edging and denying.', () => [
      { name: 'Buzz', when: {}, does: { do: 'levels', steps: LADDER.map(([min, shape, strength, secs]) => ({ min: money() === 'tip' ? Math.ceil(min / 10) : min, shape, strength, secs })) }, combo: true, cooldown_s: 0 },
      { name: 'Edge me', when: { kind: 'sub' }, does: DOES.edge[2](), cooldown_s: 0 },
      { name: 'Deny me', when: { kind: 'command', text: 'deny' }, does: DOES.deny[2](), cooldown_s: 300 },
    ]],
    giant: ['Giant stream', 'Tips make you grow, and one shrinks you. Needs Height.', () => {
      const unit = money() === 'tip' ? 5 : 100;
      return [{ name: 'Grow', when: { min: money() === 'tip' ? unit : unit / 20 }, does: { do: 'grow', smaller: false, steps: 1, per: unit }, cooldown_s: 0 },
        { name: 'Grow a bit', when: { kind: 'follow' }, does: { do: 'grow', smaller: false, steps: 1, per: 0 }, cooldown_s: 30 },
        { name: 'Growth spurt', when: { kind: 'sub' }, does: { do: 'grow', smaller: false, steps: 3, per: 0 }, cooldown_s: 0 },
        { name: 'Shrink', when: { kind: 'command', text: 'shrink' }, does: { do: 'grow', smaller: true, steps: 1, per: 0 }, cooldown_s: 60 }];
    }],
    pet: ['Pet play', 'Headpats, ears, tail and a treat.', () => [
      { name: 'Headpat', when: { kind: 'follow' }, does: { do: 'vest', strength: 40, secs: 3 }, cooldown_s: 10 },
      ...parts(/ear|tail|paw|collar|leash|muzzle/i, 3),
      { name: 'Treat', when: { min: 5 }, does: { do: 'toys', shape: 'pulse', strength: 40, secs: 10 }, combo: true, cooldown_s: 0 },
    ]],
  };
  const money = () => status?.stream?.signed_in?.includes('joystick') ? 'tokens' : status?.stream?.signed_in?.includes('twitch') ? 'bits' : 'tip';

  /** Switches of the avatar worn now that look like it, each with a command. */
  function parts(like, most) {
    const found = avatarParams.filter((p) => p.kind === 'bool' && p.writable && !p.sensor && like.test(p.name) && !/^Nyamote\//.test(p.name));
    return found.slice(0, most).map((p) => {
      const name = p.name.split('/').pop().replace(/[_-]+/g, ' ').replace(/([a-z])([A-Z])/g, '$1 $2').trim().slice(0, 40);
      return { name, when: { kind: 'command', text: name.replace(/\s+/g, '').toLowerCase() }, does: { do: 'control', param: p.name, value: 1, secs: 30 }, combo: true, cooldown_s: 30 };
    });
  }

  async function addSet(make) {
    await loadParams();
    const all = make();
    await saveInteg((n) => {
      const list = n.streaming.actions, used = new Set(list.map((a) => a.id)), ids = [];
      for (let id = 1; ids.length < all.length; id++) if (!used.has(id)) ids.push(id);
      list.push(...all.map((a, i) => {
        const does = a.does.do === 'wheel' ? { do: 'wheel', actions: a.does.actions.map((x) => ids[x]) } : a.does;
        const scale = a.when.min > 1 && money() !== 'tip' ? 20 : 1;
        return { id: ids[i], on: true, nsfw: false, combo: false, ...a, when: { kind: money(), text: '', ...a.when, min: (a.when.min ?? 1) * scale }, does };
      }));
    });
  }

  async function add() {
    let id = 1;
    while (cfg().actions.some((a) => a.id === id)) id++;
    open = id;
    await saveInteg((n) => { n.streaming.actions.push({ id, name: '', on: true, nsfw: false, when: { kind: 'follow', min: 1, text: '' }, does: DOES.dice[2](), cooldown_s: 10, combo: false }); });
  }

  function actionsView(l, s) {
    const allow = el('select', { 'aria-label': 'Your stream may use', onchange: async (e) => {
      const to = e.target.value;
      if (to === 'shockers' && !await ask('Your stream can then set off your shockers. Your own limits still hold.', { title: 'Allow shockers?', ok: 'Allow', danger: true })) return draw(true);
      saveInteg((n) => { n.streaming.level = to; });
    } }, ...LEVELS.map(([v, t]) => el('option', { value: v }, t)));
    allow.value = s.level;
    return [card(el('div', { class: 'row' }, el('span', {}, 'Your stream may use', el('span', { class: 'hint' }, 'Never your locks.')), allow),
      order(s.level) > 0 && numberRow(['Most per stream', 'How often devices run, all together.'], s.most_devices, 1, 500, set('most_devices'), 'times')),
    ...s.actions.map((a) => actionCard(a, s)),
    el('div', { class: 'row foot' }, el('span', { class: 'hint' }, s.actions.length ? '' : 'Add one, then press Start on Live.'),
      s.actions.length < 40 && el('button', { class: 'primary', onclick: add }, 'Add')),
    s.actions.length < 34 && card(el('div', { class: 'row head' }, 'Ready-made'),
      ...Object.values(SETS).map(([name, hint, make]) => el('div', { class: 'row' }, el('span', {}, name, el('span', { class: 'hint' }, hint)), el('button', { class: 'small', 'aria-label': `Add ${name}`, onclick: () => addSet(make) }, 'Add'))))];
  }

  // --- platforms ---

  function nsfwRow(s, id, name, hint) {
    const pick = el('select', { 'aria-label': `${PLATFORMS[id]} is`, onchange: (e) => {
      const adult = e.target.value === 'nsfw';
      saveInteg((n) => { n.streaming.nsfw = [...n.streaming.nsfw.filter((x) => x !== id), ...(adult ? [id] : [])]; });
    } }, el('option', { value: 'sfw' }, 'SFW'), el('option', { value: 'nsfw' }, 'NSFW'));
    pick.value = s.nsfw.includes(id) ? 'nsfw' : 'sfw';
    return el('div', { class: 'row' }, el('span', { class: 'dim' }, name, hint ? el('span', { class: 'hint' }, hint) : ''), pick);
  }

  function linkText(k) {
    if (!k) return ['', 'Not connected'];
    if (k.is === 'code') return ['', `Type ${k.code} on their page`];
    if (k.is === 'browser') return ['', 'Allow it in your browser'];
    if (k.is === 'connected') return ['ok', k.who ? `Connected as ${k.who}` : 'Connected'];
    if (k.is === 'failed') return ['warn', k.why];
    return ['', k.is === 'lost' ? 'Lost, trying again' : 'Connecting'];
  }

  function account(id, l, s, hint) {
    const k = (l.links ?? []).find((x) => x.service === id), side = status?.stream ?? {}, signed = side.signed_in?.includes(id);
    const [cls, text] = linkText(k), wait = k && ['code', 'browser'].includes(k.is);
    return card(el('div', { class: 'row' }, el('span', { class: 'pl' }, logo(id), el('span', {}, el('b', {}, PLATFORMS[id]), el('span', { class: `hint ${cls}` }, side[id] ? text : 'Not available yet'))),
      side[id] && el('span', { class: 'num' }, wait && btn('Open page', () => send('stream_sign_in', { service: id })),
        signed || wait || k?.is === 'connecting' ? btn(signed ? 'Disconnect' : 'Cancel', () => { signing = null; send('stream_connect', { service: id, on: false }); })
          : btn('Connect', () => { signing = id; send('stream_connect', { service: id, on: true }); }, 'primary'))),
    side[id] && nsfwRow(s, id, 'Your stream there is', hint));
  }

  const copy = (text, make) => async (e) => {
    const b = e.currentTarget;
    try { await navigator.clipboard.writeText(await make()); b.textContent = 'Copied'; } catch { b.textContent = 'Could not copy'; }
    setTimeout(() => { b.textContent = text; }, 1500);
  };

  function platformsView(l, s) {
    const bot = (l.links ?? []).find((x) => x.service === 'bot'), [cls, text] = linkText(bot);
    const pass = el('input', { type: 'password', placeholder: status?.stream?.password ? 'Password saved' : 'Only if it has one', autocomplete: 'off', 'aria-label': 'Streamer.bot password' });
    const flip = el('input', { type: 'checkbox', 'aria-label': 'Streamer.bot', onchange: (e) => saveInteg((n) => { n.streaming.bot.enabled = e.target.checked; }) });
    flip.checked = s.bot.enabled;
    return [account('twitch', l, s, 'Twitch doesn\'t allow sex toys on stream.'), account('joystick', l, s),
      card(el('label', { class: 'row switch' }, el('span', { class: 'pl' }, logo('streamerbot'), el('span', {}, el('b', {}, 'Streamer.bot'), el('span', { class: `hint ${s.bot.enabled ? cls : ''}` }, s.bot.enabled ? text : 'For YouTube, Kick and tip pages.'))), flip, el('span', { class: 'knob' })),
        s.bot.enabled && el('p', { class: 'hint foot-note' }, 'Turn on its WebSocket server, under Servers/Clients.'),
        s.bot.enabled && nsfwRow(s, 'youtube', el('span', { class: 'pl' }, logo('youtube'), 'YouTube')),
        s.bot.enabled && nsfwRow(s, 'kick', el('span', { class: 'pl' }, logo('kick'), 'Kick')),
        s.bot.enabled && nsfwRow(s, 'tips', el('span', { class: 'pl' }, logo('streamlabs'), logo('streamelements'), 'Tip pages')),
        s.bot.enabled && advanced('stream-bot', bot?.is === 'failed',
          numberRow('Port', s.bot.port, 1, 65535, (n, v) => { n.streaming.bot.port = v; }),
          el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Password'), el('span', { class: 'num' }, pass, btn('Save', () => send('set_bot_password', { password: pass.value })))))),
      card(toggle('Other tools', 'Any program on this PC can send events to a private address.', s.address, set('address')),
        s.address && el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Add ?kind=tip&amount=5 to it, or send JSON.'), btn('Copy address', copy('Copy address', async () => (await invoke('stream_addresses', { fresh: false })).inbox))),
        s.address && nsfwRow(s, 'address', 'Your stream there is')),
      card(toggle('Supporters let people in', 'Subscribers and tippers type a waiting person\'s code in chat.', s.supporters.on, (n, v) => { n.streaming.supporters.on = v; }),
        s.supporters.on && numberRow('They may stay', s.supporters.minutes, 1, 720, (n, v) => { n.streaming.supporters.minutes = v; }, 'min'),
        s.supporters.on && el('p', { class: 'hint foot-note' }, 'For panels that ask you first, while your stream runs.'))];
  }

  // --- widgets ---

  const adult = () => widget.nsfw || ADULT.includes(widget.show);
  const query = () => [`show=${widget.show}`, adult() && 'nsfw=1', widget.show === 'top' && widget.of && `of=${widget.of}`, `colour=${widget.colour.slice(1)}`].filter(Boolean).join('&');

  /** The goals, one after the other. */
  function goalRows(s) {
    const g = s.goal, at = (n) => (x) => x.streaming.goal.steps[n];
    return g.steps.flatMap((x, n) => [
      textRow(`Goal ${n + 1}`, x.title, (i, v) => { at(n)(i).title = v; }, { maxlength: '60', placeholder: 'What happens' }),
      numberRow('Reached at', x.target, 1, 10000000, (i, v) => { at(n)(i).target = v; }, unitOf(g.kind, s.currency) ?? ''),
      selectRow('Starts', String(x.action ?? ''), [['', 'Nothing'], ...s.actions.map((a) => [String(a.id), nameOf(a)])], (i, v) => { at(n)(i).action = v ? Number(v) : null; }),
      el('div', { class: 'row' }, el('span'), btn('Remove', () => saveInteg((i) => { i.streaming.goal.steps.splice(n, 1); }))),
    ]);
  }

  const addGoal = (n) => { const all = n.streaming.goal.steps, last = all.at(-1)?.target ?? 0; all.push({ title: '', target: last ? last * 2 : 100, action: null }); };

  function soundCard(s) {
    const file = el('input', { type: 'file', accept: '.mp3,.ogg,.wav', hidden: '', onchange: () => {
      const f = file.files[0];
      if (!f) return;
      if (f.size > 2 * 1024 * 1024) return showError('stream-error', 'The sound may be up to 2 MB.');
      const r = new FileReader();
      r.onload = () => integCall('add_sound', { name: f.name.replace(/\.\w+$/, ''), data: String(r.result).split(',')[1] ?? '' });
      r.readAsDataURL(f);
    } });
    return card(el('div', { class: 'row head' }, 'Sounds'),
      ...s.sounds.map((x) => el('div', { class: 'row' }, el('span', { class: 'ellipsis' }, x.name), btn('Remove', () => saveInteg((n) => { n.streaming.sounds = n.streaming.sounds.filter((y) => y.id !== x.id); })))),
      s.sounds.length > 0 && selectRow('For every alert', s.sound ?? '', [['', 'None'], ...s.sounds.map((x) => [x.id, x.name])], (n, v) => { n.streaming.sound = v || null; }),
      s.sounds.length > 0 && numberRow('Volume', s.volume, 0, 100, set('volume'), '%'),
      el('div', { class: 'row' }, el('span', { class: 'hint' }, s.sounds.length ? 'An action can have its own.' : 'For your alerts. MP3, OGG or WAV, up to 2 MB.'), file, s.sounds.length < 20 && btn('Add', () => file.click())));
  }

  function widgetsView(l, s) {
    const again = () => draw(true);
    const kind = el('select', { 'aria-label': 'Widget', onchange: (e) => { widget.show = e.target.value; again(); } }, ...WIDGETS.map(([v, t]) => el('option', { value: v }, t)));
    kind.value = widget.show;
    const look = el('select', { 'aria-label': 'Shows', onchange: (e) => { widget.nsfw = e.target.value === 'nsfw'; again(); } }, el('option', { value: 'sfw' }, 'SFW'), el('option', { value: 'nsfw' }, 'NSFW'));
    look.value = adult() ? 'nsfw' : 'sfw';
    look.disabled = ADULT.includes(widget.show);
    const of = el('select', { 'aria-label': 'Counts', onchange: (e) => { widget.of = e.target.value; } }, ...[['', 'What came first'], ['tip', 'Tips'], ['tokens', 'Tokens'], ['bits', 'Bits'], ['sub', 'Subs']].map(([v, t]) => el('option', { value: v }, t)));
    of.value = widget.of;
    const colour = el('input', { type: 'color', 'aria-label': 'Colour', onchange: (e) => { widget.colour = e.target.value; } });
    colour.value = widget.colour;
    const down = status?.stream?.widgets === false;
    return [
      card(el('div', { class: 'row head' }, 'Add to OBS'),
        down && el('div', { class: 'row warn' }, 'Another program uses their port. Close it, then switch Streaming off and on.'),
        el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Widget'), kind),
        el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Shows', el('span', { class: 'hint' }, 'SFW leaves NSFW actions out.')), look),
        widget.show === 'top' && el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Counts'), of),
        ['top', 'latest'].includes(widget.show) && !s.names && el('p', { class: 'hint warn foot-note' }, 'Turn on Show names below.'),
        el('div', { class: 'row' }, el('span', { class: 'dim' }, 'Colour'), colour),
        el('div', { class: 'row' }, el('span', { class: 'hint' }, 'In OBS, add a Browser source and paste the address.'),
          el('span', { class: 'num' }, btn('Open', () => send('open_widget', { query: query() })), btn('Copy address', copy('Copy address', async () => `${(await invoke('stream_addresses', { fresh: false })).widgets}?${query()}`), 'primary'))),
        widget.show === 'alert' && el('div', { class: 'row' }, el('span', { class: 'hint' }, 'See one now.'), btn('Test', () => run({ do: 'test', kind: 'follow', amount: 1 }))),
        el('div', { class: 'row' }, el('span', { class: 'hint' }, 'Someone knows the address?'), btn('New address', async () => {
          if (await ask('Your widgets in OBS need the new address, and other tools too.', { title: 'Make new addresses?', ok: 'New address' })) send('stream_addresses', { fresh: true });
        }))),
      card(toggle('Show names', 'Tippers and followers, on the widgets.', s.names, set('names')),
        textRow('Currency', s.currency, set('currency'), { maxlength: '3' })),
      soundCard(s),
      card(toggle('Goals', 'One after the other, while your stream runs.', s.goal.on, (n, v) => { n.streaming.goal.on = v; if (v && !n.streaming.goal.steps.length) addGoal(n); }),
        s.goal.on && selectRow('Count', s.goal.kind, KINDS.filter(([k]) => !['reward', 'command', 'hand'].includes(k)), (n, v) => { n.streaming.goal.kind = v; }),
        ...(s.goal.on ? goalRows(s) : []),
        s.goal.on && s.goal.steps.length < 10 && el('div', { class: 'row' }, el('span', { class: 'hint' }, 'All count from the start.'), btn('Add', () => saveInteg(addGoal))))];
  }

  // --- drawing ---

  const typing = (box) => box.contains(document.activeElement) && document.activeElement.matches('input[type="text"], input[type="number"], input[type="password"]') && document.activeElement.typed;

  /** `all`: the settings changed or a button was pressed, so what is typed is saved already. */
  function draw(all = false) {
    const s = cfg(), l = live();
    $('stream-tab').hidden = !s?.enabled;
    $('stream-dot').hidden = !l.running;
    const link = (l.links ?? []).find((x) => x.service === signing);
    if (link && ['code', 'browser'].includes(link.is)) { signing = null; send('stream_sign_in', { service: link.service }); }
    if (!s?.enabled) { if (!$('tab-stream').hidden) showTab('integrations'); return; }
    if ($('tab-stream').hidden) return;
    const box = $('stream-view');
    if (later(redraw) || listOpen(box) || (!all && typing(box))) return;
    fill($('stream-views'), VIEWS.map(([id, name]) => el('button', { class: view === id ? 'on' : '', 'aria-pressed': String(view === id), onclick: () => { view = id; showError('stream-error', null); draw(true); } }, name)));
    const make = { live: liveView, actions: actionsView, platforms: platformsView, widgets: widgetsView }[view];
    if (all) box.shown = null;
    fill(box, make(l, s).filter(Boolean), [view, s]);
  }
  const redraw = () => draw(true);

  async function show() {
    draw(true);
    await loadParams();
    draw(true);
  }

  // Count the seconds down.
  const wire = () => setInterval(() => { if (view === 'live' && (live().now || live().guess || live().auction || live().edge?.denied) && !$('tab-stream').hidden) draw(); }, 1000);

  return { state, cards, draw, open: show, wire };
})();
