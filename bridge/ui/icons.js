// The menu's icons, our own drawings. One moves once when it is pointed at or its page opens, then rests; only
// recording keeps moving. The classes in the pictures are for style.css. app.js runs after this file.
'use strict';

const menuIcons = (() => {
  const ICONS = {
    home: '<path class="f" d="M5.2 10.6v8a1.9 1.9 0 0 0 1.9 1.9h9.8a1.9 1.9 0 0 0 1.9-1.9v-8L12 5.2z"/><path class="f earl" d="M4.6 10.4V4.2l4.6 2.6"/><path class="f earr" d="M19.4 10.4V4.2l-4.6 2.6"/><path d="M2.6 12.3 12 4.8l9.4 7.5"/><path class="p heart" d="M12 17.8c-2-1.3-3.1-2.4-3.1-3.7a1.6 1.6 0 0 1 3.1-.6 1.6 1.6 0 0 1 3.1.6c0 1.3-1.1 2.4-3.1 3.7z"/>',
    viewers: '<g class="lid"><path class="f" d="M1.8 12C4.6 7.2 8 5 12 5s7.4 2.2 10.2 7C19.4 16.8 16 19 12 19S4.6 16.8 1.8 12z"/><g class="slit"><circle cx="12" cy="12" r="4"/><ellipse class="p" cx="12" cy="12" rx="1.3" ry="3.2"/></g></g>',
    record: '<circle class="f" cx="12" cy="12" r="6.6" stroke="none"/><path class="ring" d="M12 2.8a9.2 9.2 0 0 1 9.2 9.2M12 21.2A9.2 9.2 0 0 1 2.8 12M5.5 5.5A9.2 9.2 0 0 1 8 3.7M18.5 18.5a9.2 9.2 0 0 1-2.5 1.8"/><circle class="p" cx="12" cy="12" r="4"/>',
    integrations: '<g class="plug"><path d="M1.5 12h2.7"/><rect class="f" x="4.2" y="6.3" width="5.3" height="11.4" rx="2.2"/><path class="pl" d="M9.7 9.8h2.5M9.7 14.2h2.5"/></g><path class="f" d="M15 6.3h2.6a2.2 2.2 0 0 1 2.2 2.2v7a2.2 2.2 0 0 1-2.2 2.2H15z"/><path d="M19.8 12h2.7"/><path class="pl spark h" d="M12.3 4V1.6M9.6 4.3 8.3 2.4M15 4.3l1.3-1.9"/>',
    body: '<path class="f" d="M9.3 4.4V1.3l1.7 1.1a3.5 3.5 0 0 1 2 0l1.7-1.1v3.1a2.7 2.7 0 0 1-5.4 0z"/><path class="f" d="M9.6 8.7h4.8a2.9 2.9 0 0 1 2.9 2.5l.7 4.3-1.7.3L15 12v9.6h-2.3L12 16.4l-.7 5.2H9V12l-1.3 3.8-1.7-.3.7-4.3a2.9 2.9 0 0 1 2.9-2.5z"/><path class="pl scan h" d="M3.5 3.5h17"/>',
    stats: '<rect class="f b1" x="3.5" y="13" width="4.4" height="7.5" rx="1.3"/><rect class="f b2" x="9.8" y="8.8" width="4.4" height="11.7" rx="1.3"/><rect class="f b3" x="16.1" y="3.5" width="4.4" height="17" rx="1.3"/><circle class="p" cx="5.7" cy="9.6" r="1.2"/><circle class="p" cx="12" cy="5.4" r="1.2"/>',
    preg: '<g class="rock"><path class="f" d="M3.2 11.2h17.6c0 4.7-3.6 7-8.8 7s-8.8-2.3-8.8-7z"/><path class="f" d="M13.2 11.2c0-4.3 2.9-6.9 7.6-6.9v6.9z"/><path d="M4.5 19.8c4.5 2.2 10.5 2.2 15 0"/></g><path class="p lift" d="M7.8 8.6C5.9 7.3 4.9 6.3 4.9 5a1.5 1.5 0 0 1 2.9-.6A1.5 1.5 0 0 1 10.7 5c0 1.3-1 2.3-2.9 3.6z"/>',
    vore: '<g class="jaw"><path class="f" d="M3.2 11.8C3.2 6.5 7 3.3 12 3.3s8.8 3.2 8.8 8.5l-2.7 0-1.5 2.6-1.6-2.6H9l-1.6 2.6-1.5-2.6z"/><circle class="p" cx="8.7" cy="7.9" r="1.25"/><circle class="p" cx="15.3" cy="7.9" r="1.25"/></g><g class="chin"><path class="f" d="M3.6 15.4c.9 3.5 4.1 5.5 8.4 5.5s7.5-2 8.4-5.5l-7 .6-1.4 0z" /><path class="p" d="M9.3 18.7c.4-1.2 1.4-1.7 2.7-1.7s2.3.5 2.7 1.7c-.7.5-1.6.7-2.7.7s-2-.2-2.7-.7z"/></g>',
    stream: '<rect class="f" x="2.5" y="5" width="19" height="12.5" rx="2.6"/><path class="p" d="M10 8.4v5.7l5-2.85z"/><path d="M8 20.8h8"/>',
    help: '<g class="bub"><path class="f" d="M5.8 3.5h12.4a2.8 2.8 0 0 1 2.8 2.8v7.4a2.8 2.8 0 0 1-2.8 2.8h-5.4l-4.6 4v-4H5.8A2.8 2.8 0 0 1 3 13.7V6.3a2.8 2.8 0 0 1 2.8-2.8z"/><g class="q"><path class="pl" stroke-width="2" d="M9.7 8.1a2.3 2.3 0 1 1 3.5 2c-.8.5-1.2.8-1.2 1.5"/><circle class="p" cx="12" cy="13.9" r="1.1"/></g></g>',
    settings: '<g class="gear"><circle cx="12" cy="12" r="8.9" stroke-width="2.6" stroke-linecap="butt" stroke-dasharray="3.5 3.49"/><circle class="f" cx="12" cy="12" r="7.3"/></g><path class="p" d="M12 11.9c1.7 0 3 1.5 3 2.7 0 1-.8 1.4-1.6 1.3-.9-.2-1.9-.2-2.8 0-.8.1-1.6-.3-1.6-1.3 0-1.2 1.3-2.7 3-2.7z"/><circle class="p" cx="8.7" cy="10.7" r="1.15"/><circle class="p" cx="12" cy="9" r="1.25"/><circle class="p" cx="15.3" cy="10.7" r="1.15"/>',
    share: '<circle class="p" cx="12" cy="12" r="2.4"/><g class="w1"><path d="M8 16a5.6 5.6 0 0 1 0-8M16 8a5.6 5.6 0 0 1 0 8"/></g><g class="w2"><path d="M5 19a9.9 9.9 0 0 1 0-14M19 5a9.9 9.9 0 0 1 0 14"/></g>',
  };
  const LOOKS = ['soft', 'line'];
  const nav = document.getElementById('tabs');
  const mark = document.createElement('i');
  let shown = null;
  let viewers = null;

  function icon(name) {
    const box = document.createElement('template');
    box.innerHTML = `<svg class="ic i-${name}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;
    return box.content.firstChild;
  }

  function play(svg) {
    if (!svg || svg.classList.contains('play')) return;
    svg.classList.add('play');
    setTimeout(() => svg.classList.remove('play'), 1300);
  }

  /** The highlight sits behind the page that is open. */
  function place() {
    const on = nav.querySelector('button.on');
    if (!on?.offsetHeight) return;
    mark.style.height = `${on.offsetHeight}px`;
    mark.style.transform = `translateY(${on.offsetTop}px)`;
  }

  function open(name) {
    if (name === shown) return;
    if (shown) play(nav.querySelector(`.i-${name}`));
    shown = name;
    place();
  }

  /** Filled or outline. */
  function look(id) {
    const pick = LOOKS.includes(id) ? id : LOOKS[0];
    document.documentElement.dataset.icons = pick;
    localStorage.setItem('icons', pick);
    document.getElementById('icon-look').value = pick;
  }

  /** Someone came in, or sharing began. */
  function people(n, sharing) {
    const was = viewers;
    viewers = { n, sharing };
    if (!was) return;
    if (n > was.n) {
      play(nav.querySelector('.i-viewers'));
      const count = document.getElementById('viewer-count');
      count.classList.add('pop');
      setTimeout(() => count.classList.remove('pop'), 500);
    }
    if (n > was.n || (sharing && !was.sharing)) play(document.querySelector('#share .ic'));
  }

  mark.className = 'mark';
  nav.prepend(mark);
  for (const b of nav.querySelectorAll('button')) {
    const name = b.dataset.tab;
    b.prepend(icon(name));
    b.addEventListener('pointerenter', (e) => { if (e.pointerType === 'mouse') play(b.firstChild); });
    document.querySelector(`#tab-${name} > .page-h`)?.prepend(icon(name));
  }
  document.querySelector('.share-top').prepend(icon('share'));
  // Pages come and go in the menu with their integrations.
  new ResizeObserver(place).observe(nav);
  document.getElementById('icon-look').addEventListener('change', (e) => look(e.target.value));
  look(localStorage.getItem('icons'));

  return { open, people, recording: (on) => document.documentElement.classList.toggle('recording', on) };
})();
