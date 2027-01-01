// What makes the wearer's avatar on the Body page lively: it breathes, looks around, answers a touch, and its hair, ears
// and tail swing. Only numbers, no drawing (model.js does that), and nothing here can reach the bridge or VRChat.
'use strict';

const alive = (() => {
  const STEP = 1 / 60, TAU = Math.PI * 2;
  /** A part below 1 that swings never leans further than this from where it belongs. */
  const LEAN = 1.1;

  // --- small maths: vectors and turns (x, y, z, w) ---

  const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]], sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]], times = (a, k) => [a[0] * k, a[1] * k, a[2] * k];
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2], cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const unit = (a) => { const l = Math.hypot(...a); return l > 1e-9 ? times(a, 1 / l) : [0, -1, 0]; };
  const NONE = [0, 0, 0, 1];
  const after = (a, b) => [a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1], a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0], a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3], a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2]];
  const back = (q) => [-q[0], -q[1], -q[2], q[3]];
  const spin = (q, v) => { const t = times(cross(q, v), 2); return add(add(v, times(t, q[3])), cross(q, t)); };
  const even = (q) => { const l = Math.hypot(...q); return l > 1e-9 ? q.map((x) => x / l) : NONE; };
  const about = (axis, a) => { const s = Math.sin(a / 2); return [axis[0] * s, axis[1] * s, axis[2] * s, Math.cos(a / 2)]; };
  /** Forward and back, left and right, and to the side: small turns of the body. */
  const pose = (x, y, z) => after(after(about([0, 1, 0], y), about([1, 0, 0], x)), about([0, 0, 1], z));
  /** The shortest turn from one direction to the other. */
  const arc = (a, b) => {
    const d = dot(a, b);
    if (d < -.9999) return about(unit(cross(a, Math.abs(a[0]) < .9 ? [1, 0, 0] : [0, 1, 0])), Math.PI);
    const c = cross(a, b);
    return even([c[0], c[1], c[2], 1 + d]);
  };
  const part = (q, k) => { const s = q[3] < 0 ? -1 : 1; return even([q[0] * s * k, q[1] * s * k, q[2] * s * k, 1 - k + q[3] * s * k]); };

  const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x)), some = (x, or) => (Number.isFinite(x) ? x : or);
  const soft = (x) => { const t = clamp(x, 0, 1); return t * t * (3 - 2 * t); };

  /** How long each answer to a touch takes, in seconds. */
  const LASTS = { head: 1.6, nose: .8, arm: 2.4, belly: 1.1, kick: 1.1, squeeze: 30 };

  /** `h`: the header of a model with joints. `chance`: Math.random, or something steady for a test. */
  function make(h, chance = Math.random) {
    const torso = h.torso, mid = h.middle, n = h.joints.length;
    const js = h.joints.map((j) => {
      const way = sub(j.tip, j.at), long = Math.hypot(...way), swings = (j.kind === 'swing' || j.kind === 'ear') && long > torso * .004;
      return { ...j, swings, long, way: unit(way), pull: clamp(some(j.pull, .2), 0, 1), spring: clamp(some(j.spring, .2), 0, 1), hang: clamp(some(j.hang, 0), 0, 1),
        q: NONE, to: j.at, p: j.tip, was: j.tip, held: null, side: Math.sign(j.at[0] - mid[0]) || 1 };
    });
    const first = (kind, side) => js.findIndex((j) => j.kind === kind && (side === undefined || j.side === side));
    /** For the shader: each joint as three rows of a matrix. */
    const rows = new Float32Array(n * 12), bumps = new Float32Array(16), much = new Float32Array(4);
    const look = { yaw: 0, tilt: 0 }, going = [], jabs = [];
    let t = 0, left = 0, blinkAt = 2, blinkFrom = -9, shut = 0, hold = 0, held = false, busy = 0;

    const start = (kind, more = {}) => { const old = going.findIndex((g) => g.kind === kind && g.side === more.side); if (old >= 0) going.splice(old, 1); going.push({ kind, at: t, ...more }); if (going.length > 12) going.shift(); busy = t + 1.5; };
    /** How far an answer is: up fast, down slowly. */
    const wave = (kind, side) => going.reduce((m, g) => { if (g.kind !== kind || (side !== undefined && g.side !== side)) return m; const k = (t - g.at) / LASTS[kind]; return Math.max(m, soft(k / .2) * (1 - soft((k - .6) / .4))); }, 0);
    const push = (j, v) => { j.was = sub(j.was, v); busy = t + 1.5; };
    const ears = () => { for (const j of js) if (j.swings && j.kind === 'ear') push(j, [(chance() - .5) * torso * .035, 0, -torso * .025]); };

    /** What each joint does by itself, on top of the one it hangs on. */
    function own(j, w) {
      const big = soft(((w.belly || 0) - .35) / .9), calm = Math.sin(t * TAU * (big ? .3 : .22)), sway = Math.sin(t * .55) + Math.sin(t * .23 + 1) * .7;
      const pat = Math.max(wave('head'), hold), nose = wave('nose'), squeeze = contraction();
      switch (j.kind) {
        case 'spine': return pose(-.09 * big + .05 * squeeze, 0, sway * .009);
        case 'chest': return pose(-.05 * big - .008 * calm, look.yaw * .12, sway * .006);
        case 'neck': return pose(.05 * big + look.tilt * .3, look.yaw * .25, 0);
        case 'head': return pose(.07 * big + look.tilt * .5 + pat * .1 - nose * .2, look.yaw * .4, pat * (.16 + .05 * Math.sin(t * 5)) * -(w.side || 1) - sway * .01);
        case 'eye': return pose(look.tilt * .2, look.yaw * .25, 0);
        case 'arm': case 'elbow': return hail(j);
        default: return NONE;
      }
    }
    const contraction = () => going.reduce((m, g) => (g.kind === 'squeeze' ? Math.max(m, Math.sin(clamp((t - g.at) / LASTS.squeeze, 0, 1) * Math.PI)) : m), 0);

    /** An arm that waves, from however it hangs in the file. */
    function hail(j) {
      const k = wave('arm', j.side), rest = pose(0, 0, -j.side * .012 * Math.sin(t * TAU * .22));
      if (!k) return j.kind === 'arm' ? rest : NONE;
      const arm = js[first('arm', j.side)];
      const upper = arm ? arc(arm.way, unit([j.side * .9, -.15, .35])) : NONE;
      if (j.kind === 'arm') return part(upper, k);
      const fore = spin(upper, j.way), swing = Math.sin(t * 11) * .38;
      return part(after(after(back(upper), arc(fore, unit([j.side * (.25 + swing), 1, .25]))), upper), k);
    }

    function swing(j, base, hung) {
      const goal = add(base, times(unit(add(times(spin(hung, j.way), 1 - j.hang), times(j.way, j.hang))), j.long));
      // The way the wearer pulls it, or nothing.
      const to = j.held ? add(goal, j.held) : goal, speed = times(sub(j.p, j.was), j.held ? .6 : .8 + .15 * j.spring);
      j.was = j.p;
      let p = add(add(j.p, speed), times(sub(to, j.p), j.held ? .3 : .02 + .16 * j.pull));
      let way = unit(sub(p, base));
      const should = unit(sub(goal, base)), off = Math.acos(clamp(dot(way, should), -1, 1));
      if (!(off <= LEAN)) way = spin(part(arc(should, way), LEAN / off), should);
      p = add(base, times(way, j.long));
      if (!p.every(Number.isFinite)) { p = goal; way = should; }
      // Nothing flies faster than its own length in a step.
      const far = Math.hypot(...sub(p, j.was));
      if (!(far <= j.long)) j.was = p;
      j.p = p;
      if (far > j.long * .004) busy = Math.max(busy, t + .1);
      return after(arc(unit(spin(hung, j.way)), way), hung);
    }

    function tick(w) {
      t += STEP;
      const ease = (a, b, k) => a + (b - a) * k;
      look.yaw = ease(look.yaw, clamp(some(w.look?.[0], 0), -1, 1), .07);
      look.tilt = ease(look.tilt, clamp(some(w.look?.[1], 0), -.6, .6), .07);
      hold = ease(hold, held ? 1 : 0, .12);
      if (held) busy = t + .2;
      for (let i = going.length - 1; i >= 0; i--) if (t - going[i].at > LASTS[going[i].kind]) going.splice(i, 1);
      for (let i = jabs.length - 1; i >= 0; i--) if (t - jabs[i].at > LASTS.kick) jabs.splice(i, 1); else if (t >= jabs[i].at) busy = Math.max(busy, t + .1);
      if (going.some((g) => g.kind !== 'squeeze')) busy = Math.max(busy, t + .1);
      if (t > blinkAt) { blinkFrom = t; blinkAt = t + 2 + chance() * 4; }
      shut = Math.max(Math.sin(clamp((t - blinkFrom) / .18, 0, 1) * Math.PI), Math.min(1, Math.max(wave('head'), hold, wave('nose')) * 1.3));

      // The avatar was turned: what swings stays behind a little.
      const turned = clamp(some(w.turned, 0) * .35, -.12, .12);
      w.turned = 0;
      for (const j of js) {
        if (turned && j.swings) { const q = about([0, 1, 0], -turned); j.was = add(mid, spin(back(q), sub(j.was, mid))); busy = t + 1; }
        const on = js[j.parent], hung = on ? on.q : NONE, base = on ? add(on.to, spin(on.q, sub(j.at, on.at))) : j.at;
        j.to = j.kind === 'chest' ? add(base, [0, torso * .003 * Math.sin(t * TAU * .22), 0]) : base;
        j.q = j.swings ? swing(j, base, hung) : even(after(hung, own(j, w)));
      }
    }

    /** Bumps on the belly: where, how far around it, and how much of the belly's own growth is added there. */
    function belly(w) {
      bumps.fill(0);
      much.fill(0);
      const at = h.spots.belly, room = torso * (.16 + .12 * clamp(w.belly || 0, 0, 2));
      const list = jabs.filter((b) => t >= b.at).map((b) => { const k = (t - b.at) / LASTS.kick; return [b.x / (room / torso), b.y / (room / torso), .17, b.ripple ? Math.sin(k * 20) * (1 - k) ** 2 * .1 : soft(k / .15) * (1 - soft((k - .3) / .7)) * b.hard]; });
      if (w.inside) for (const s of [0, 2.4]) list.push([Math.sin(t * .7 + s) * .8, Math.cos(t * .53 + s * 2) * .7, .3, (.5 + .5 * Math.sin(t * .9 + s)) * .14]);
      list.slice(-4).forEach(([x, y, wide, k], i) => { bumps.set([at[0] + x * room, at[1] + y * room, at[2], torso * wide], i * 4); much[i] = k; });
    }

    function write() {
      js.forEach((j, i) => {
        const [x, y, z, w] = j.q, m = [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w), 2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w), 2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)];
        for (let r = 0; r < 3; r++) {
          const row = m.slice(r * 3, r * 3 + 3);
          rows.set([...row, j.to[r] - dot(row, j.at)], i * 12 + r * 4);
        }
      });
    }
    write();

    const me = {
      rows, bumps, much, joints: js,
      get blink() { return shut; },
      /** The belly breathes, and tightens with a contraction. */
      breath: (size) => .012 * (1 + Math.sin(t * TAU * (size > .8 ? .3 : .22))) - contraction() * .07 * Math.min(1, size),
      /** Something moves that should look smooth. */
      get busy() { return busy > t; },
      /** Time goes on by `dt` seconds. `w`: look (to the side and up, in radians), belly (its size), side, turned (since the last time), inside. */
      step(dt, w) {
        left = Math.min(left + Math.max(0, some(dt, 0)), .1);
        while (left >= STEP) { left -= STEP; tick(w); }
        belly(w);
        write();
      },
      /** The wearer touched it. `x` and `y`: from the navel, in lengths of the torso. `week`: of the pregnancy, 0 without one. */
      touch(zone, { side, x = 0, y = 0, week = 0 } = {}) {
        if (zone === 'head') { start('head'); ears(); }
        else if (zone === 'nose') start('nose');
        else if (zone === 'arm') start('arm', { side: side ?? 1 });
        else if (zone === 'belly') {
          start('belly');
          jabs.push({ at: t, x, y, ripple: true });
          if (week >= 16 && chance() < .5) jabs.push({ at: t + .7, x, y, hard: .1 + .1 * Math.min(1, (week - 16) / 24) });
        } else return false;
        return true;
      },
      hold(on) { if (on && !held) ears(); held = on; },
      /** Pulls a joint that swings, and those it hangs on, `by` from where it belongs; null lets go. */
      pull(i, by) {
        if (!js[i]?.swings) return false;
        const far = by && by.every(Number.isFinite) ? Math.hypot(...by) : 0;
        for (let j = js[i]; j?.swings; j = js[j.parent]) j.held = far ? times(by, Math.min(1, j.long * 1.2 / far)) : null;
        busy = t + 1.5;
        return true;
      },
      /** A flick, for a touch without pulling. */
      flick(i) { const j = js[i]; if (j?.swings) push(j, [(chance() - .5) * j.long * .12, 0, -j.long * .1]); },
      /** The baby moved in the game: 1 to 3 is a kick, 4 a contraction, 0 that it is over. */
      moved(movement) {
        if (movement === 4) { start('squeeze'); return; }
        for (let i = going.length - 1; i >= 0; i--) if (going[i].kind === 'squeeze') going.splice(i, 1);
        if (movement >= 1 && movement <= 3) { jabs.push({ at: t, x: (chance() - .5) * .24, y: (chance() - .5) * .2, hard: .08 + movement * .06 }); busy = t + 1.5; }
      },
    };
    return me;
  }

  return { make };
})();
