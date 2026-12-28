// Ctrl K: find a page, an integration, a setting, a preset or a switch, and go there or use it.
// Built from what the window shows, so a new setting is found without listing it here.

const finder = (() => {
  let close = null;

  /** The settings of an integration as it is now, by the words on their rows. */
  function rowsOf(x, live) {
    let cards;
    // Some cards read live details that may be missing now; those integrations are still found by name.
    try { cards = x.cards(integ, live); } catch { return []; }
    return cards.flat().filter((c) => c instanceof Element).flatMap((c) => [...c.querySelectorAll('.row')]).map(nameOf).filter(Boolean);
  }

  /** A row's name without its hint and value. */
  function nameOf(row) {
    const first = row.querySelector(':scope > span, :scope > label');
    const own = [...(first ?? row).childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent).join('').trim();
    return own.length > 1 && own.length < 60 ? own : '';
  }

  /** Scrolls until the row is in view. An integration's settings stick to the top, which scrollIntoView can't get past. */
  function reach(node) {
    for (let f = node.closest('details'); f; f = f.parentElement.closest('details')) f.open = true;
    const pane = document.querySelector('.pane');
    for (let y = 0; y <= pane.scrollHeight; y += 80) {
      pane.scrollTop = y;
      const at = node.getBoundingClientRect();
      if (at.top > 60 && at.bottom < innerHeight - 60) return;
    }
  }

  /** Shows the row with this name. Opening a page can draw it once more a moment later, so it looks again. */
  function flash(box, name) {
    let node = null;
    const show = () => {
      if (node?.isConnected) return;
      node = [...box.querySelectorAll('.row')].find((r) => nameOf(r) === name);
      if (node) reach(node);
      node?.classList.add('found');
    };
    show();
    for (const ms of [150, 500]) setTimeout(show, ms);
    setTimeout(() => node?.classList.remove('found'), 1800);
  }

  function entries() {
    const s = status, live = s?.integrations ?? {}, out = [];
    const add = (name, where, run) => out.push({ name, where, run });
    if (!$('share').hidden) add(s.sharing ? 'Stop sharing' : 'Start sharing', 'Action', () => invoke('set_sharing', { on: !s.sharing }));
    add(`Safety mode ${s.safe_mode ? 'off' : 'on'}`, 'Action', () => invoke('set_safe_mode', { on: !s.safe_mode }));
    for (const input of $('safety-locks').querySelectorAll('input')) {
      const name = nameOf(input.closest('.row'));
      if (name) add(`${name} ${input.checked ? 'off' : 'on'}`, 'Safety trigger', () => invoke('set_safety', { n: Number(input.dataset.n), on: !input.checked }));
    }
    if (s.link === 'connected') for (const l of s.looks) add(l.name, `Preset · ${l.panel}`, () => invoke('use_look', { look: l.id }));
    for (const b of document.querySelectorAll('#tabs button')) {
      if (b.hidden) continue;
      const tab = b.dataset.tab, name = [...b.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent).join('').trim();
      add(name, 'Page', () => showTab(tab));
      if (tab !== 'settings' && tab !== 'help') continue;
      const box = $(`tab-${tab}`), seen = new Set();
      for (const r of box.querySelectorAll('.row')) {
        const n = nameOf(r);
        if (n && !seen.has(n) && !r.hidden) { seen.add(n); add(n, name, () => { showTab(tab); flash(box, n); }); }
      }
    }
    if (integ) for (const x of INTEGS) {
      if (x.id !== integSel && !integShown(x, live) && integFilter === 'all') continue;
      const open = () => { goTo(x.id); showTab('integrations'); };
      add(x.name, 'Integration', () => { open(); $('integ-detail').scrollIntoView({ block: 'nearest' }); });
      for (const n of new Set(rowsOf(x, live))) if (n !== x.name) add(n, x.name, () => { open(); flash($('integ-detail'), n); });
    }
    return out;
  }

  /** The best first: how it starts, then a word that starts so, then anywhere. Every word typed must be somewhere. */
  function pick(all, q) {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return all.filter((e) => ['Action', 'Page', 'Safety trigger'].includes(e.where) || e.where.startsWith('Preset')).slice(0, 30);
    return all.map((e) => {
      const name = e.name.toLowerCase(), text = `${name} ${e.where.toLowerCase()}`;
      if (!words.every((w) => text.includes(w))) return null;
      const w = words[0];
      return { e, r: name.startsWith(w) ? 0 : name.includes(` ${w}`) ? 1 : name.includes(w) ? 2 : 3 };
    }).filter(Boolean).sort((a, b) => a.r - b.r || a.e.name.length - b.e.name.length).slice(0, 30).map((x) => x.e);
  }

  function open() {
    if (close || !paired || !status || document.querySelector('.ask-scrim')) return;
    const all = entries(), back = document.activeElement;
    let shown = [], at = 0;
    const list = el('div', { id: 'find-list', class: 'find-list', role: 'listbox', 'aria-label': 'Found' });
    const input = el('input', { type: 'text', placeholder: 'Find a setting, preset or action', 'aria-label': 'Find', role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'find-list', autocomplete: 'off', spellcheck: 'false' });
    const use = (e) => { close(); e.run(); };
    const mark = () => {
      [...list.children].forEach((n, i) => { n.classList.toggle('on', i === at); n.setAttribute('aria-selected', String(i === at)); });
      list.children[at]?.scrollIntoView?.({ block: 'nearest' });
      if (shown[at]) input.setAttribute('aria-activedescendant', `find-${at}`); else input.removeAttribute('aria-activedescendant');
    };
    const draw = () => {
      shown = pick(all, input.value);
      at = 0;
      list.replaceChildren(...(shown.length ? shown.map((e, i) => el('button', { id: `find-${i}`, class: 'find-row', role: 'option', tabindex: '-1', onclick: () => use(e) },
        el('span', { class: 'ellipsis' }, e.name), el('span', { class: 'hint ellipsis' }, e.where))) : [el('p', { class: 'hint empty-s' }, 'Nothing found.')]));
      mark();
    };
    const onKey = (e) => {
      if (e.key === 'Escape' || (e.key.toLowerCase() === 'k' && (e.ctrlKey || e.metaKey))) { e.preventDefault(); e.stopPropagation(); close(); }
      else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (shown.length) at = (at + (e.key === 'ArrowDown' ? 1 : shown.length - 1)) % shown.length; mark(); }
      else if (e.key === 'Enter' && shown[at]) { e.preventDefault(); use(shown[at]); }
      else if (e.key === 'Tab') e.preventDefault();
    };
    const scrim = el('div', { class: 'ask-scrim find-scrim', onclick: (e) => { if (e.target === scrim) close(); } },
      el('div', { class: 'card ask find', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Find' }, input, list));
    close = () => { scrim.remove(); document.removeEventListener('keydown', onKey, true); close = null; if (back?.isConnected) back.focus({ preventScroll: true }); };
    scrim.addEventListener('cancel', () => close?.());
    input.addEventListener('input', draw);
    document.addEventListener('keydown', onKey, true);
    document.body.append(scrim);
    draw();
    input.focus();
  }

  addEventListener('keydown', (e) => {
    if (e.key.toLowerCase() === 'k' && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey) { e.preventDefault(); open(); }
  });
  return { open };
})();
