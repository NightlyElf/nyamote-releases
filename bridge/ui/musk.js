// Musk: the avatar's musk comes from cum, heat, sweat and feet. Uses the helpers of app.js, which runs after this file.
'use strict';

const muskPage = (() => {
  const SPOTS = [['breath', 'Breath'], ['arms', 'Arms'], ['body', 'Body'], ['groin', 'Groin'], ['rear', 'Rear'], ['feet', 'Feet']];
  const of = (l, spot) => (l.musk?.spots ?? []).find((s) => s.spot === spot) ?? { found: [], pct: 0 };
  const none = (l) => SPOTS.every(([s]) => !of(l, s).found.length);

  function state(i, l) {
    if (!i.adult.musk?.enabled) return ['off', 'Off'];
    if (!status?.avatar_id) return ['warn', 'Waiting for VRChat'];
    if (none(l)) return ['warn', 'Not on this avatar'];
    const now = SPOTS.map(([s, name]) => [name, of(l, s).pct]).filter(([, pct]) => pct);
    return ['ok', now.length ? now.map(([name, pct]) => `${name} ${pct}%`).join(', ') : 'Nothing now'];
  }

  /** `LEFT PAW` from a whole menu path, and how many more there are. */
  function names(found) {
    if (!found.length) return '';
    const short = found[0].split('/').pop().replace(/_?Toggle$/, '').replaceAll('_', ' ').trim() || found[0];
    return found.length > 1 ? `${short} +${found.length - 1}` : short;
  }

  function cards(i, l) {
    const s = i.adult.musk, a = i.adult, set = (f) => (n, v) => { n.adult.musk[f] = v; };
    const needs = (on, what) => (on ? '' : ` Needs ${what}.`);
    const pick = (spot) => (n, v) => { if (v.trim()) n.adult.musk.picks[spot] = v; else delete n.adult.musk.picks[spot]; };
    const main = card(toggle('Musk', 'Your avatar\'s musk comes from cum, and more if you want.', !!s?.enabled, set('enabled')),
      s?.enabled && liveRow('Now', 'live-musk'),
      s?.enabled && numberRow(['Fades after', 'A bigger load lasts longer.'], s.minutes, 1, 60, set('minutes'), 'min'),
      s?.enabled && numberRow(['Most', 'For musk with a strength slider.'], s.most, 1, 100, set('most'), '%'),
      s?.enabled && avId() && none(l) && el('p', { class: 'hint warn foot-note' }, 'No musk found. Pick it below, or add ours with the Unity package.'),
      s?.enabled && advanced('musk', avId() && none(l), ...SPOTS.map(([spot, name]) =>
        foundRow(name, s.picks?.[spot] ?? '', names(of(l, spot).found), { title: `Musk: ${name.toLowerCase()}`, fits: (p) => p.kind !== 'int' && p.writable }, pick(spot)))));
    if (!s?.enabled) return [main];
    const kink = !!a.kink?.enabled, sps = a.sps.enabled;
    return [main,
      card(el('div', { class: 'row head' }, 'Musk from'),
        toggle('Finishing', `At your groin.${needs(sps, 'SPS stats')}`, s.came, set('came')),
        toggle('Finished inside', `Where they came in you.${needs(sps, 'SPS stats')}`, s.inside, set('inside')),
        toggle('Full balls', `More the longer you wait.${needs(sps, 'SPS stats')}`, s.balls, set('balls')),
        toggle('Arousal', `More as you get closer.${needs(sps || a.arousal?.enabled, 'SPS stats')}`, s.aroused, set('aroused')),
        toggle('Heat', `While you are in heat.${needs(kink && a.kink.heat.on, 'Heat in Kinks')}`, s.heat, set('heat')),
        toggle('Sweat', i.sweat?.enabled ? 'For the same reasons as Sweat.' : 'From your heart rate and the SPS pace.', s.sweat, set('sweat')),
        toggle('Feet', `While someone is at your feet.${needs(kink && a.kink.feet.on, 'Foot play')}`, s.feet, set('feet')))];
  }

  function draw(l) {
    const n = $('live-musk'), text = state(integ ?? {}, l)[1];
    if (n && n.textContent !== text) n.textContent = text;
  }

  return { state, cards, draw, shape: (l) => [avId(), SPOTS.map(([s]) => of(l, s).found)] };
})();
