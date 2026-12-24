// More of the Pregnancy page: the nursery with the family tree, the partners, what viewers may join in with, and
// the setup check. All of it comes from the bridge on this PC. Loaded before pregbook.js, which draws the tabs.
'use strict';

const pregFamily = (() => {
  const NATURES = { dreamer: 'Dreamer', gentle: 'Gentle', bouncy: 'Bouncy', night_owl: 'Night owl', early_bird: 'Early bird', fighter: 'Fighter' };
  const PAGE = 24;
  const kind = (k) => SPECIES[k]?.[0] ?? 'Humanoid';
  const babies = (n, eggs) => count(n, eggs ? 'egg' : 'baby', eggs ? 'eggs' : 'babies');
  const redraw = () => pregBook.render(true);
  let shown = PAGE, opened = null;

  // --- nursery ----------------------------------------------------------------
  const now = (steps) => steps.filter((s) => s.at <= Date.now()).pop();
  /** Bigger with age, never as big as its box. */
  const SIZE = { Newborn: 62, Baby: 74, Toddler: 86 };
  function picture(k) {
    return el('img', { src: `womb/anime/baby-${k.species}-${k.look ? 'b' : 'a'}.webp`, alt: '', style: `height: ${SIZE[now(k.stages)?.name] ?? 96}%` });
  }
  const nameOf = (k) => k.name ?? 'No name yet';
  const parentOf = (k) => (k.parent ? pregBook.who(k.parent) : null);
  const from = (k, side) => (side === 'own' ? 'from you' : `from ${parentOf(k) ?? 'the other parent'}`);

  function naming(k) {
    const text = el('input', { type: 'text', maxlength: '32', spellcheck: 'false', placeholder: 'Give a name', 'aria-label': 'Name', onkeydown: (e) => { if (e.key === 'Enter') save(text.value); } });
    text.value = k.name ?? '';
    const save = (name) => { text.value = ''; text.blur(); preg({ do: 'kid_name', id: k.id, name: name.trim() }); };
    return [el('div', { class: 'row flat' }, text, pregBook.button('Save', () => save(text.value))),
      k.ideas.length > 0 && el('div', { class: 'ideas' }, el('span', { class: 'hint' }, 'Your ideas, by votes:'), ...k.ideas.map((n) => pregBook.button(n, () => save(n))))];
  }

  function kid(k) {
    const stage = now(k.stages), last = now(k.firsts), next = k.firsts.find((f) => f.at > Date.now()), open = opened === k.id;
    const card = el('article', { class: `kid${open ? ' open' : ''}` },
      el('div', { class: 'crib' }, picture(k)),
      el('div', { class: 'about' },
        el('div', { class: 'stat-line' }, el('b', { class: k.name ? '' : 'dim' }, nameOf(k)), el('span', { class: 'hint' }, stage?.name ?? 'Newborn')),
        el('span', { class: 'hint' }, `${kind(k.species)}${parentOf(k) ? `, with ${parentOf(k)}` : ''}${k.mine ? '' : ', carried by them'}`),
        el('span', { class: 'hint' }, last ? `${last.name}, ${pregBook.date(last.at)}` : `${k.egg ? 'Hatched' : 'Born'} ${pregBook.date(k.born)}`),
        !k.name && !open && el('div', {}, ...naming(k).filter(Boolean)),
        el('div', { class: 'row flat' }, pregBook.button(k.cuddles ? `Cuddle · ${num.format(k.cuddles)}` : 'Cuddle', (e) => {
          e.target.closest('.kid').classList.add('loved');
          preg({ do: 'cuddle', id: k.id });
        }), el('button', { class: 'small link', 'aria-expanded': String(open), onclick: () => { opened = open ? null : k.id; redraw(); } }, open ? 'Less' : 'More'))));
    if (!open) return card;
    const line = (a, b) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, a), el('span', {}, b));
    card.append(el('div', { class: 'more' }, ...naming(k).filter(Boolean),
      line('Nature', NATURES[k.nature] ?? k.nature), line('Eyes', k.eyes),
      ...k.habits.map(([text, side]) => line(text, from(k, side))),
      el('div', { class: 'sub-h' }, 'Firsts'),
      ...k.firsts.filter((f) => f.at <= Date.now()).map((f) => line(f.name, pregBook.date(f.at))),
      next && line('Next', `${next.name}, in ${pregPage.long((next.at - Date.now()) / 1000)}`),
      el('div', { class: 'row flat end' }, pregBook.button('Delete', async () => {
        if (await ask('Their name, cuddles and firsts are deleted from this PC. This can\'t be undone.', { title: k.name ? `Delete ${k.name}?` : 'Delete this little one?', ok: 'Delete', danger: true })) preg({ do: 'kid_drop', id: k.id });
      }, 'small danger'))));
    return card;
  }

  function nests(book) {
    if (!book.nests.length) return null;
    return pregBook.section('Eggs keeping warm', ...book.nests.map((n) => el('div', { class: 'nest-line' },
      el('span', { class: 'clutch' }, ...n.kin.map((k) => el('img', { src: `womb/anime/${pregPage.eggFile(k)}.webp`, alt: '' }))),
      el('span', {}, el('b', {}, babies(n.kin.length, true)), el('span', { class: 'hint' }, `Laid ${pregBook.date(n.laid)}, ${n.hatch > Date.now() ? `hatching in ${pregPage.long((n.hatch - Date.now()) / 1000)}` : 'hatching any moment'}`)))));
  }

  /** Who had whom: one branch for each other parent. */
  function tree(book) {
    const by = new Map();
    for (const k of book.kids) by.set(k.parent, [...(by.get(k.parent) ?? []), k]);
    const list = [...by].sort((a, b) => (a[0] === null) - (b[0] === null) || b[1][0].born - a[1][0].born);
    return pregBook.section('Family tree', el('div', { class: 'tree' }, ...list.map(([name, kids]) => el('div', { class: 'branch' },
      el('div', { class: 'pair' }, el('span', {}, 'You'), el('span', { class: name ? '' : 'dim' }, name ? pregBook.who(name) : 'Someone')),
      el('ul', {}, ...[...kids].reverse().slice(-40).map((k) => el('li', { title: `${nameOf(k)}, ${kind(k.species)}` }, el('img', { src: `womb/anime/baby-${k.species}-${k.look ? 'b' : 'a'}.webp`, alt: '' }), el('span', { class: k.name ? '' : 'dim' }, k.name ?? '-'))),
        kids.length > 40 && el('li', { class: 'dim' }, `and ${num.format(kids.length - 40)} older`))))));
  }

  function nursery(book) {
    const kids = book.kids, nest = nests(book);
    const head = ['Nursery', kids.length > 0 && el('span', { class: 'hint' }, count(kids.length, 'little one', 'little ones'))];
    if (!kids.length) return [nest, pregBook.section(head, pregBook.nothing(nest ? 'They move in when they hatch.' : 'Your babies move in when they are born, and grow up here.'))];
    return [nest, pregBook.section(head, el('p', { class: 'hint' }, 'They grow up as fast as the pregnancy went. Kept on this PC.'),
      el('div', { class: 'kids' }, ...kids.slice(0, shown).map(kid)),
      kids.length > shown && el('div', { class: 'row flat end' }, pregBook.button('Show more', () => { shown += PAGE; redraw(); }))), tree(book)];
  }

  // --- partners ---------------------------------------------------------------
  function person(p) {
    const hidden = pregBook.streaming(), set = (more) => preg({ do: 'person', name: p.name, species: p.species, fav: p.fav, ...more });
    const pick = el('select', { 'aria-label': `Species of ${pregBook.who(p.name)}`, onchange: () => set({ species: pick.value || null }) },
      el('option', { value: '' }, 'Not picked'), ...Object.entries(SPECIES).map(([k, [name]]) => el('option', { value: k }, name)));
    pick.value = p.species ?? '';
    const said = (h) => (h.mine ? (h.born ? `You ${h.eggs ? 'laid' : 'had'} ${babies(h.babies, h.eggs)}` : 'You got pregnant') : h.born ? `They had ${babies(h.babies)}` : 'They got pregnant');
    const line = (a, b) => el('div', { class: 'stat-line' }, el('span', { class: 'dim' }, a), el('span', {}, b));
    return el('article', { class: 'person' },
      el('div', { class: 'row flat' }, el('span', {}, el('b', {}, pregBook.who(p.name)), el('span', { class: 'hint' }, [p.now && 'You carry theirs now', p.now_theirs > 0 && 'Carries yours now'].filter(Boolean).join('. '))),
        !hidden && el('span', { class: 'acts' }, el('button', { class: `small${p.fav ? ' primary' : ''}`, 'aria-pressed': String(p.fav), onclick: () => set({ fav: !p.fav }) }, 'Favorite'))),
      p.carried > 0 && line('You had with them', `${count(p.carried, 'birth', 'births')}, ${count(p.carried_babies, 'little one', 'little ones')}`),
      p.gave > 0 && line('They had with you', `${count(p.gave, 'birth', 'births')}, ${count(p.gave_babies, 'little one', 'little ones')}`),
      el('div', { class: 'row flat' }, el('span', { class: 'dim' }, 'Species'), pick),
      p.history.length > 0 && el('details', {}, el('summary', {}, 'History'), ...p.history.map((h) => line(pregBook.date(h.at), said(h)))),
      !hidden && el('div', { class: 'row flat end' }, pregBook.button('Rename', () => rename(p)), pregBook.button('Forget them', async () => {
        if (await ask('Their name is deleted everywhere on this PC. Your pregnancies and little ones stay.', { title: `Forget ${p.name}?`, ok: 'Forget', danger: true })) preg({ do: 'person_name', name: p.name, to: '' });
      }, 'small danger')));
  }

  let renaming = null;
  const rename = (p) => { renaming = p.name; redraw(); };
  function partners(book) {
    const box = renaming && !pregBook.streaming() && (() => {
      const text = el('input', { type: 'text', maxlength: '32', spellcheck: 'false', 'aria-label': `New name of ${renaming}` });
      text.value = renaming;
      const old = renaming, done = () => { renaming = null; redraw(); };
      return pregBook.section(`Rename ${old}`, el('p', { class: 'hint' }, 'If you already have someone with the new name, the two become one.'), el('div', { class: 'row flat' }, text,
        pregBook.button('Save', () => { const to = text.value.trim(); if (to && to !== old) preg({ do: 'person_name', name: old, to }); done(); }, 'small primary'), pregBook.button('Cancel', done)));
    })();
    return [box, pregBook.section(['Partners', book.persons.length > 0 && el('span', { class: 'hint' }, count(book.persons.length, 'person', 'people'))],
      el('p', { class: 'hint' }, 'Everyone you confirmed as the other parent, only on this PC. They aren\'t told, and names are hidden while you stream.'),
      book.persons.length ? el('div', { class: 'persons' }, ...book.persons.map(person)) : pregBook.nothing('Pick the other parent of a pregnancy, and they show up here.'))];
  }

  // --- viewers ----------------------------------------------------------------
  function joinIn(n) {
    const join = integ?.adult.pregnancy.plan?.join ?? {}, save = (names) => preg({ do: 'names', names });
    if (!join.pat && !join.guess && !join.vote) {
      return pregBook.section(['Viewers join in', pregBook.button('Set it up', () => { goTo('pregnancy'); })], el('p', { class: 'hint' }, 'Let viewers pat your belly, guess how many and when, or vote on names. It is off.'));
    }
    const parts = [];
    if (join.vote) {
      const text = el('input', { type: 'text', maxlength: '24', spellcheck: 'false', placeholder: 'An idea for a name', 'aria-label': 'Idea for a name', onkeydown: (e) => { if (e.key === 'Enter') add(); } });
      const add = () => { const name = text.value.trim(); text.value = ''; text.blur(); if (name) save([...n.names, name]); };
      parts.push(el('div', { class: 'sub-h' }, 'Names to vote on'),
        ...n.names.map((x, i) => el('div', { class: 'row flat' }, el('span', {}, x), el('span', { class: 'acts' }, el('span', { class: 'hint' }, count(n.votes[i] ?? 0, 'vote', 'votes')), pregBook.button('Remove', () => save(n.names.filter((y) => y !== x)))))),
        n.names.length < 6 ? el('div', { class: 'row flat' }, text, pregBook.button('Add', add)) : el('p', { class: 'hint' }, 'Six is the most.'));
    }
    if (join.guess) {
      const said = (g) => [g.count && count(g.count, 'baby', 'babies'), g.day && `${Math.floor(g.day / 7)} weeks + ${g.day % 7}`].filter(Boolean).join(', ');
      parts.push(el('div', { class: 'sub-h' }, `Guesses (${n.guesses.length})`), ...(n.guesses.length ? n.guesses.slice(0, 30).map((g) => el('div', { class: 'stat-line' }, el('span', {}, pregBook.streaming() ? 'Name hidden' : g.name), el('span', { class: 'dim' }, said(g)))) : [pregBook.nothing('No guesses yet.')]),
        n.guesses.length > 30 && el('p', { class: 'hint' }, `and ${num.format(n.guesses.length - 30)} more`));
    }
    if (join.pat) parts.push(el('p', { class: 'hint' }, 'Viewers can pat your belly.'));
    return pregBook.section('Viewers join in', ...parts);
  }

  // --- the check ----------------------------------------------------------------
  let list = null, asking = false, checkedAt = 0;
  async function look() {
    if (asking) return;
    asking = true;
    const was = JSON.stringify(list);
    try { list = await invoke('preg_check'); } catch { /* tried again in a moment */ }
    [asking, checkedAt] = [false, Date.now()];
    if (JSON.stringify(list) !== was) redraw();
  }
  setInterval(() => { if (document.querySelector('.checks') && !$('tab-preg').hidden) look(); }, 2000);

  const STATE = { ok: 'Works', warn: 'Look at this', bad: 'Doesn\'t work', off: 'Off' };
  function check() {
    if (!list || Date.now() - checkedAt > 2000) look();
    const v = status?.integrations?.preg ?? {}, bad = list?.filter((c) => c.state === 'bad').length, warn = list?.filter((c) => c.state === 'warn').length;
    const sum = !list ? 'Checking' : bad ? `${count(bad, 'thing doesn\'t', 'things don\'t')} work` : warn ? `It works. ${count(warn, 'thing', 'things')} to look at` : 'Everything works';
    const test = v.running && pregBook.button(v.trying ? 'Watch your belly' : v.can_try ? 'Test the belly' : 'Try a kick', () => preg({ do: v.can_try ? 'trial' : 'kick' }), 'small primary');
    if (test && v.trying) test.disabled = true;
    return [pregBook.section([sum, test], el('ul', { class: 'checks' }, ...(list ?? []).map((c) => el('li', { class: c.state }, el('span', { class: 'state' }, c.id === 'contact' && c.state === 'off' ? 'Not tested' : STATE[c.state]), el('span', {}, el('b', {}, c.title), el('span', { class: 'hint' }, c.text))))),
      v.running && el('p', { class: 'hint' }, v.can_try || v.trying ? 'The test grows your belly for 8 seconds, with a kick. Look down or in a mirror. Panels don\'t show it.' : 'You\'re pregnant, so the test is only a kick.'))];
  }

  return { nursery, partners, joinIn, check };
})();
