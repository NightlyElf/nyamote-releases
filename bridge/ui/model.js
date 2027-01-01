// The wearer's own avatar in 3D, for the Body page. It reads the file our Unity package made (bridge/core/src/models.rs
// has the format and checks it first) and draws it with WebGL. One with joints is lively (alive.js) while the window is in
// front; otherwise it draws only when something changes.
'use strict';

const model3d = (() => {
  const GROWS = ['chest', 'belly', 'butt', 'thighs'];
  const GLIDE = 500, LENS = 12 * Math.PI / 180;
  /** From where each part is looked at: 0 is the front, a quarter turn is the side. */
  const SIDE = { chest: .85, belly: .95, butt: 2.2, thighs: .7 };
  const VERTEX = `
    layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec2 uv;
    layout(location=3) in vec3 p0; layout(location=4) in vec3 p1; layout(location=5) in vec3 p2; layout(location=6) in vec3 p3;
    layout(location=7) in vec3 n0; layout(location=8) in vec3 n1; layout(location=9) in vec3 n2; layout(location=10) in vec3 n3;
    #ifdef JOINTS
    layout(location=11) in uvec4 jn; layout(location=12) in vec4 jw; layout(location=13) in vec3 lid;
    uniform highp sampler2D bones; uniform vec4 bumps[4], much; uniform float shut;
    #endif
    uniform mat4 cam, view; uniform vec4 grown, map; out vec3 at, nn; out vec2 st;
    void main() {
      vec3 w = p + p0 * grown.x + p1 * grown.y + p2 * grown.z + p3 * grown.w;
      vec4 k = max(min(grown, 1.), 0.) * 2.;
      vec3 m = n + n0 * k.x + n1 * k.y + n2 * k.z + n3 * k.w;
      #ifdef JOINTS
      w += lid * shut;
      // A bump on the belly is a bit more of its own growth, so clothes move along.
      for (int i = 0; i < 4; i++) {
        if (much[i] == 0.) continue;
        vec2 d = (p.xy - bumps[i].xy) / bumps[i].w; float g = much[i] * exp(-dot(d, d));
        w += p1 * g; m += vec3(d * 2. * g / bumps[i].w * max(dot(p1, n), 0.), 0.);
      }
      vec3 w2 = w * (1. - dot(jw, vec4(1.))), m2 = m * (1. - dot(jw, vec4(1.)));
      for (int i = 0; i < 4; i++) {
        if (jw[i] == 0.) continue;
        int b = int(jn[i]); mat4x3 j = transpose(mat3x4(texelFetch(bones, ivec2(0, b), 0), texelFetch(bones, ivec2(1, b), 0), texelFetch(bones, ivec2(2, b), 0)));
        w2 += jw[i] * (j * vec4(w, 1.)); m2 += jw[i] * (mat3(j) * m);
      }
      w = w2; m = m2;
      #endif
      at = (view * vec4(w, 1.)).xyz; nn = mat3(view) * m;
      st = uv * map.xy + map.zw; st.y = 1. - st.y; gl_Position = cam * vec4(at, 1.);
    }`;
  // Both sides are drawn, and lit as if they face you: clothes and hair are often one sided.
  const PIXEL = `#version 300 es
    precision highp float; in vec3 at, nn; in vec2 st; uniform sampler2D skin; uniform vec4 tint; uniform float cut, pass; out vec4 o;
    void main() {
      vec4 c = texture(skin, st) * tint; if (cut < 0.) c.a = 1.;
      if (pass < 1. ? c.a < max(cut, .004) : pass < 2. ? c.a < .98 : c.a < .01 || c.a >= .98) discard;
      vec3 n = normalize(nn + vec3(0., 0., 1e-5)), eye = normalize(-at); if (dot(n, eye) < 0.) n = -n;
      float l = dot(n, normalize(vec3(-.45, .65, .7))) * .5 + .5;
      vec3 lit = c.rgb * mix(vec3(.5, .5, .58), vec3(1.06, 1.03, 1.), smoothstep(.1, .85, l)) + .08 * pow(1. - max(dot(n, eye), 0.), 3.);
      float a = pass < 2. ? 1. : c.a; o = vec4(lit * a, a);
    }`;

  function program(gl, joints) {
    const pr = gl.createProgram();
    for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, PIXEL]]) {
      const s = gl.createShader(kind);
      gl.shaderSource(s, kind === gl.VERTEX_SHADER ? `#version 300 es\n${joints ? '#define JOINTS' : ''}${text}` : text);
      gl.compileShader(s);
      gl.attachShader(pr, s);
    }
    gl.linkProgram(pr);
    if (!gl.getProgramParameter(pr, gl.LINK_STATUS)) throw new Error(`The model can't be drawn: ${gl.getProgramInfoLog(pr)}`);
    return pr;
  }

  const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

  /** Past 100% (hyper) a part grows slower. */
  const much = (k) => (k > 1 ? 1 + (k - 1) * .5 : k);

  /** A triangle under a spot of the picture, by its three corners there: how far into it, or nothing. */
  function covers(x, y, ax, ay, bx, by, cx, cy) {
    const all = (bx - ax) * (cy - ay) - (cx - ax) * (by - ay), a = ((bx - x) * (cy - y) - (cx - x) * (by - y)) / all, b = ((cx - x) * (ay - y) - (ax - x) * (cy - y)) / all;
    return a >= 0 && b >= 0 && a + b <= 1 ? [a, b, 1 - a - b] : null;
  }

  /** Loads a model. `moved` is called after each picture, `lost` when it can't be drawn any more, `picked` when the wearer
   *  pressed on a part that gives no answer of its own. */
  async function open(data, { moved, lost, picked = () => {} }) {
    const long = new DataView(data).getUint32(8, true), h = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 12, long))), base = 12 + long;
    const canvas = el('canvas', { class: 'model', role: 'img', tabindex: '0' });
    const gl = canvas.getContext('webgl2', { antialias: true, alpha: true });
    if (!gl) throw new Error("This PC can't show it in 3D.");
    const joined = h.joints?.length > 0, ends = new AbortController();
    let dead = false, frame = 0, size = null;
    const drop = () => { if (dead) return; dead = true; cancelAnimationFrame(frame); size?.disconnect(); ends.abort(); gl.getExtension('WEBGL_lose_context')?.loseContext(); };
    canvas.addEventListener('webglcontextlost', () => { if (!dead) { drop(); lost(); } });
    try {
      const pr = program(gl, joined), at = (n) => gl.getUniformLocation(pr, n), u = Object.fromEntries(['cam', 'view', 'grown', 'map', 'tint', 'cut', 'pass', 'skin', 'bones', 'bumps', 'much', 'shut'].map((n) => [n, at(n)]));
      const images = await Promise.all(h.images.map((i) => createImageBitmap(new Blob([new Uint8Array(data, base + i.at, i.size)], { type: i.type }), { premultiplyAlpha: 'none', colorSpaceConversion: 'none' })));
      const texture = (fill) => {
        const t = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, t);
        fill();
        gl.generateMipmap(gl.TEXTURE_2D);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
        return t;
      };
      const white = texture(() => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([255, 255, 255, 255])));
      const skins = images.map((img) => { const t = texture(() => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img)); img.close(); return t; });

      const n = h.vertices, floats = (from, per) => new Float32Array(data, base + from, n * per);
      gl.bindVertexArray(gl.createVertexArray());
      const attr = (i, block, per, kind) => {
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, block, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(i);
        gl.vertexAttribPointer(i, per, kind, kind === gl.BYTE, kind === gl.BYTE ? 4 : 0, 0);
      };
      const bytes = (from) => new Int8Array(data, base + from, n * 4), points = floats(h.at.points, 3);
      attr(0, points, 3, gl.FLOAT);
      attr(1, bytes(h.at.normals), 3, gl.BYTE);
      attr(2, floats(h.at.uv, 2), 2, gl.FLOAT);
      GROWS.forEach((g, i) => { attr(3 + i, floats(h.grows[g].points, 3), 3, gl.FLOAT); attr(7 + i, bytes(h.grows[g].normals), 3, gl.BYTE); });
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, new Uint32Array(data, base + h.at.indices, h.indices), gl.STATIC_DRAW);

      // Kept apart from the file, which is let go of: what is needed to find the spot under a press.
      const own = joined && { points: points.slice(), indices: new Uint32Array(data, base + h.at.indices, h.indices).slice(), jn: new Uint8Array(data, base + h.skin.joints, n * 4).slice(), jw: new Uint8Array(data, base + h.skin.weights, n * 4).slice(), grows: GROWS.map((g) => floats(h.grows[g].points, 3).slice()) };
      let life = null;
      if (joined) {
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, own.jn, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(11);
        gl.vertexAttribIPointer(11, 4, gl.UNSIGNED_BYTE, 0, 0);
        gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
        gl.bufferData(gl.ARRAY_BUFFER, own.jw, gl.STATIC_DRAW);
        gl.enableVertexAttribArray(12);
        gl.vertexAttribPointer(12, 4, gl.UNSIGNED_BYTE, true, 0, 0);
        const lid = new Float32Array(n * 3);
        if (h.blink?.count) {
          const [which, by] = [new Uint32Array(data, base + h.blink.index, h.blink.count), new Float32Array(data, base + h.blink.points, h.blink.count * 3)];
          which.forEach((v, i) => lid.set(by.subarray(i * 3, i * 3 + 3), v * 3));
        }
        attr(13, lid, 3, gl.FLOAT);
        gl.activeTexture(gl.TEXTURE1);
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        for (const [k, v] of [[gl.TEXTURE_MIN_FILTER, gl.NEAREST], [gl.TEXTURE_MAG_FILTER, gl.NEAREST], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, v);
        gl.activeTexture(gl.TEXTURE0);
        life = alive.make(h);
      }

      // A marker moves with the spot of the body it is on.
      const spots = Object.fromEntries(Object.entries(h.spots).map(([id, s]) => {
        let best = 0, least = Infinity;
        for (let v = 0; v < n; v++) {
          const d = (points[v * 3] - s[0]) ** 2 + (points[v * 3 + 1] - s[1]) ** 2 + (points[v * 3 + 2] - s[2]) ** 2;
          if (d < least) [best, least] = [v, d];
        }
        return [id, { at: s, v: best, moves: GROWS.map((g) => [...floats(h.grows[g].points, 3).subarray(best * 3, best * 3 + 3)]) }];
      }));
      data = null;

      const [lo, hi, mid, torso] = [h.low, h.high, h.middle, h.torso];
      const rest = GROWS.map((g) => h.grows[g].rest);
      const whole = () => ({ yaw: 0, x: mid[0], y: (lo[1] + hi[1]) / 2, z: mid[2], half: (hi[1] - lo[1]) * .53 });
      /** Everything that glides: where from, how big each part is, and how far the wearer turned it. */
      let now = { ...whole(), turn: 0, tilt: 0, g0: rest[0], g1: rest[1], g2: rest[2], g3: rest[3] }, from = now, to = { ...now }, began = 0, gliding = false, looked = '';

      const mul = (a, b) => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((s, k) => s + a[k * 4 + i % 4] * b[(i >> 2) * 4 + k], 0));
      let seen = null;

      /** What the model does by itself. `lively`: the wearer's switch. */
      const world = { look: null, belly: 0, side: 1, turned: 0, inside: false };
      let lively = true, looked_at = 0, painted = 0, last = 0, due = true, told = null, wasCalm = false;
      const still = () => !life || !lively || calm();
      /** In front only: the game needs the graphics card. */
      const living = () => !still() && document.visibilityState === 'visible' && document.hasFocus();
      /** A point of the model as it stands now, from its place in the file and the joints of vertex `v`. */
      function posed(p, v) {
        if (!life) return p;
        let free = 255;
        const sum = [0, 0, 0];
        for (let i = v * 4; i < v * 4 + 4; i++) {
          const w = own.jw[i], r = own.jn[i] * 12;
          if (!w) continue;
          free -= w;
          for (let k = 0; k < 3; k++) sum[k] += w * (life.rows[r + k * 4] * p[0] + life.rows[r + k * 4 + 1] * p[1] + life.rows[r + k * 4 + 2] * p[2] + life.rows[r + k * 4 + 3]);
        }
        return sum.map((s, k) => (s + free * p[k]) / 255);
      }
      const onto = (p) => { const c = [0, 1, 3].map((r) => seen.full[r] * p[0] + seen.full[4 + r] * p[1] + seen.full[8 + r] * p[2] + seen.full[12 + r]); return [(c[0] / c[2] + 1) / 2 * seen.wide, (1 - c[1] / c[2]) / 2 * seen.tall, c[2]]; };

      /** What is under a spot of the canvas: the part, the joint that swings there, and where on it. */
      function under(sx, sy) {
        if (!own || !seen) return null;
        const flat = new Float32Array(n * 3), { grown: g, full: f, wide, tall } = seen, { points: at, grows: [g0, g1, g2, g3], jn, jw } = own, m = life.rows;
        for (let v = 0, i = 0; v < n; v++, i += 3) {
          const px = at[i] + g0[i] * g[0] + g1[i] * g[1] + g2[i] * g[2] + g3[i] * g[3], py = at[i + 1] + g0[i + 1] * g[0] + g1[i + 1] * g[1] + g2[i + 1] * g[2] + g3[i + 1] * g[3], pz = at[i + 2] + g0[i + 2] * g[0] + g1[i + 2] * g[1] + g2[i + 2] * g[2] + g3[i + 2] * g[3];
          let x = 0, y = 0, z = 0, free = 1;
          for (let k = v * 4; k < v * 4 + 4; k++) {
            if (!jw[k]) continue;
            const w = jw[k] / 255, r = jn[k] * 12;
            free -= w;
            x += w * (m[r] * px + m[r + 1] * py + m[r + 2] * pz + m[r + 3]);
            y += w * (m[r + 4] * px + m[r + 5] * py + m[r + 6] * pz + m[r + 7]);
            z += w * (m[r + 8] * px + m[r + 9] * py + m[r + 10] * pz + m[r + 11]);
          }
          x += free * px; y += free * py; z += free * pz;
          const far = f[3] * x + f[7] * y + f[11] * z + f[15];
          flat[i] = ((f[0] * x + f[4] * y + f[8] * z + f[12]) / far + 1) / 2 * wide;
          flat[i + 1] = (1 - (f[1] * x + f[5] * y + f[9] * z + f[13]) / far) / 2 * tall;
          flat[i + 2] = far;
        }
        let near = Infinity, hit = null;
        const d = own.indices;
        for (let i = 0; i < d.length; i += 3) {
          const a = d[i] * 3, b = d[i + 1] * 3, c = d[i + 2] * 3, ax = flat[a] - sx, bx = flat[b] - sx, cx = flat[c] - sx, ay = flat[a + 1] - sy, by = flat[b + 1] - sy, cy = flat[c + 1] - sy;
          // Most are not near it at all.
          if ((ax < 0 && bx < 0 && cx < 0) || (ax > 0 && bx > 0 && cx > 0) || (ay < 0 && by < 0 && cy < 0) || (ay > 0 && by > 0 && cy > 0)) continue;
          const k = covers(sx, sy, flat[a], flat[a + 1], flat[b], flat[b + 1], flat[c], flat[c + 1]);
          if (!k) continue;
          const far = flat[a + 2] * k[0] + flat[b + 2] * k[1] + flat[c + 2] * k[2];
          if (far > 0 && far < near) [near, hit] = [far, { k, at: [a, b, c] }];
        }
        // Ears and arms are thin: just beside counts too.
        if (!hit) {
          let least = 12;
          for (let i = 0; i < n * 3; i += 3) { const away = Math.hypot(flat[i] - sx, flat[i + 1] - sy); if (away < least && flat[i + 2] > 0) [least, hit] = [away, { k: [1, 0, 0], at: [i, i, i] }]; }
        }
        if (!hit) return null;
        const v = hit.at[hit.k.indexOf(Math.max(...hit.k))] / 3, p = [0, 1, 2].map((k) => hit.at.reduce((s, a, i) => s + own.points[a + k] * hit.k[i], 0));
        let most = 255 - own.jw.subarray(v * 4, v * 4 + 4).reduce((a, b) => a + b, 0), joint = -1;
        for (let i = v * 4; i < v * 4 + 4; i++) if (own.jw[i] > most) [most, joint] = [own.jw[i], own.jn[i]];
        const js = life.joints, pull = js[joint]?.swings ? joint : -1;
        let on = js[joint];
        while (on?.swings) on = js[on.parent];
        const gap = (s) => Math.hypot(...s.map((x, k) => x - p[k])), side = Math.sign(p[0] - mid[0]) || 1;
        if (on?.kind === 'eye' || on?.kind === 'head') return { zone: h.spots.nose && pull < 0 && gap(h.spots.nose) < torso * .09 ? 'nose' : 'head', pull, side };
        if (pull >= 0) return { zone: '', pull, side };
        if (on?.kind === 'arm' || on?.kind === 'elbow') return { zone: 'arm', pull, side: on.side };
        const [id, far] = ['chest', 'belly', 'butt', 'thighs', 'groin'].map((s) => [s, Math.min(gap(h.spots[s]), gap([2 * mid[0] - h.spots[s][0], h.spots[s][1], h.spots[s][2]]))]).reduce((a, b) => (b[1] < a[1] ? b : a));
        return far > torso * .38 ? null : { zone: id, pull, side, x: (p[0] - h.spots.belly[0]) / torso, y: (p[1] - h.spots.belly[1]) / torso };
      }

      function paint() {
        const wide = canvas.clientWidth, tall = canvas.clientHeight, dots = Math.min(2, devicePixelRatio || 1);
        if (!wide || !tall || dead) return;
        const [w, t] = [Math.round(wide * dots), Math.round(tall * dots)];
        if (canvas.width !== w || canvas.height !== t) [canvas.width, canvas.height] = [w, t];
        const far = now.half / Math.tan(LENS) + torso * .5, [cy, sy, cx, sx] = [Math.cos(now.yaw + now.turn), Math.sin(now.yaw + now.turn), Math.cos(now.tilt), Math.sin(now.tilt)];
        // Turned around the middle, tilted, and then put in front of the eye.
        const view = mul(mul([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, -far, 1], mul([1, 0, 0, 0, 0, cx, sx, 0, 0, -sx, cx, 0, 0, 0, 0, 1], [cy, 0, -sy, 0, 0, 1, 0, 0, sy, 0, cy, 0, 0, 0, 0, 1])), [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -now.x, -now.y, -now.z, 1]);
        const reach = Math.hypot(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]) + torso, near = Math.max(far * .05, far - reach), end = far + reach, f = 1 / Math.tan(LENS);
        const cam = [f * t / w, 0, 0, 0, 0, f, 0, 0, 0, 0, (end + near) / (near - end), -1, 0, 0, 2 * end * near / (near - end), 0];
        const grown = [now.g0, now.g1, now.g2, now.g3].map(much);
        if (!still()) grown[1] += life.breath(grown[1]);
        seen = { full: mul(cam, view), view, wide, tall, grown };
        gl.viewport(0, 0, w, t);
        gl.clearColor(0, 0, 0, 0);
        gl.depthMask(true);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        gl.enable(gl.DEPTH_TEST);
        gl.useProgram(pr);
        gl.uniformMatrix4fv(u.cam, false, cam);
        gl.uniformMatrix4fv(u.view, false, view);
        gl.uniform4fv(u.grown, grown);
        if (life) {
          gl.uniform1i(u.skin, 0);
          gl.uniform1i(u.bones, 1);
          gl.uniform4fv(u.bumps, life.bumps);
          gl.uniform4fv(u.much, life.much);
          gl.uniform1f(u.shut, life.blink);
          gl.activeTexture(gl.TEXTURE1);
          gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, 3, h.joints.length, 0, gl.RGBA, gl.FLOAT, life.rows);
          gl.activeTexture(gl.TEXTURE0);
        }
        // What is solid first, then the solid bits of see-through parts, and what shines through last.
        for (const pass of [0, 1, 2]) {
          const last = pass === 2;
          gl.depthMask(!last);
          if (last) { gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA); } else gl.disable(gl.BLEND);
          for (const p of h.parts) {
            if ((p.mode === 2) !== pass > 0) continue;
            gl.bindTexture(gl.TEXTURE_2D, skins[p.image] ?? white);
            gl.uniform4fv(u.tint, p.tint);
            gl.uniform4fv(u.map, p.map);
            gl.uniform1f(u.cut, p.mode === 0 ? -1 : p.mode === 1 ? p.cut : 0);
            gl.uniform1f(u.pass, pass);
            gl.drawElements(gl.TRIANGLES, p.count, gl.UNSIGNED_INT, p.from * 4);
          }
        }
        moved();
      }
      function step(t) {
        frame = 0;
        if (gliding) {
          const k = calm() ? 1 : Math.min(1, Math.max(0, (t - began) / GLIDE)), e = 1 - (1 - k) ** 3;
          now = Object.fromEntries(Object.keys(to).map((x) => [x, from[x] + (to[x] - from[x]) * e]));
          gliding = k < 1;
        }
        const on = living(), quiet = life && calm();
        // Motion was switched off in Windows: back to how it was sent.
        if (quiet && !wasCalm) life = alive.make(h);
        wasCalm = quiet;
        if (on) {
          world.belly = now.g1;
          if (t - looked_at > 8000) world.look = null;
          life.step(Math.min(.1, (t - last) / 1000), world);
        }
        last = t;
        // Idle, half the pictures are enough.
        if (due || gliding || !on || life.busy || t - painted > 30) { due = false; painted = t; paint(); }
        if (gliding || on) next();
      }
      function next() { if (!frame && !dead) frame = requestAnimationFrame(step); }
      function soon() { due = true; next(); }
      function go(next, at_once) {
        const goal = { ...to, ...next };
        if (JSON.stringify(goal) === JSON.stringify(to)) return;
        [from, to, began, gliding] = [now, goal, performance.now(), true];
        if (at_once) { [now, gliding] = [{ ...goal }, false]; }
        soon();
      }

      /** Turning by hand, or with the arrow keys. */
      const turn = (x, y) => {
        const d = { turn: now.turn + x, tilt: Math.max(-.6, Math.min(.9, now.tilt + y)) };
        [now, from, to] = [now, from, to].map((s) => ({ ...s, ...d }));
        world.turned += x;
        soon();
      };
      // A press on the model is a touch, a drag turns it. What swings is pulled, and a hand that stays on the head pats it.
      let hold = null;
      const spot = (e) => { const b = canvas.getBoundingClientRect(); return [e.clientX - b.left, e.clientY - b.top]; };
      const letGo = (tap) => {
        if (!hold) return;
        const { hit, moved: dragged, timer, pats } = hold;
        hold = null;
        clearTimeout(timer);
        if (life) { life.hold(false); if (hit?.pull >= 0) life.pull(hit.pull, null); }
        if (tap && !dragged && !pats && hit) touch(hit);
        soon();
      };
      function touch(hit) {
        if (['chest', 'butt', 'thighs', 'groin'].includes(hit.zone)) return picked(hit.zone);
        if (still()) return;
        world.side = hit.side;
        if (hit.pull >= 0) life.flick(hit.pull);
        if (hit.zone) life.touch(hit.zone, { ...hit, week: told?.week ?? 0 });
      }
      canvas.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) return;
        letGo();
        const mine = hold = { x: e.clientX, y: e.clientY, from: [e.clientX, e.clientY], hit: under(...spot(e)), moved: false, pats: false };
        if (mine.hit?.zone === 'head' && !still()) mine.timer = setTimeout(() => { if (hold === mine && !mine.moved) { mine.pats = true; world.side = mine.hit.side; life.hold(true); soon(); } }, 250);
        canvas.setPointerCapture(e.pointerId);
      });
      canvas.addEventListener('pointermove', (e) => {
        if (!hold || hold.pats || (!hold.moved && Math.hypot(e.clientX - hold.from[0], e.clientY - hold.from[1]) < 5)) return;
        hold.moved = true;
        if (hold.hit?.pull >= 0 && !still()) {
          const k = 2 * now.half / (seen?.tall || 1), by = [(e.clientX - hold.from[0]) * k, (hold.from[1] - e.clientY) * k], m = seen.view;
          life.pull(hold.hit.pull, [0, 1, 2].map((c) => m[c * 4] * by[0] + m[c * 4 + 1] * by[1]));
          soon();
        } else turn((e.clientX - hold.x) * .011, (e.clientY - hold.y) * .007);
        [hold.x, hold.y] = [e.clientX, e.clientY];
      });
      canvas.addEventListener('pointerup', () => letGo(true));
      for (const end of ['pointercancel', 'lostpointercapture']) canvas.addEventListener(end, () => letGo(false));
      if (life) {
        // It looks at the mouse while that is near, and not over its own shoulder.
        window.addEventListener('pointermove', (e) => {
          const b = canvas.getBoundingClientRect(), head = life.joints.find((j) => j.kind === 'head');
          if (!head || !seen || e.clientX < b.left - 200 || e.clientX > b.right + 200 || e.clientY < b.top - 200 || e.clientY > b.bottom + 200) { world.look = null; return; }
          const [x, y] = onto(head.to.map((v, i) => v + (i === 1 ? torso * .2 : 0))), k = 2 * now.half / seen.tall, full = Math.PI * 2;
          let yaw = Math.atan2((e.clientX - b.left - x) * k, torso * 1.6) - now.yaw - now.turn;
          yaw -= Math.round(yaw / full) * full;
          world.look = Math.abs(yaw) > 1.9 ? null : [yaw, Math.atan2((e.clientY - b.top - y) * k, torso * 2.2)];
          looked_at = performance.now();
        }, { signal: ends.signal });
        window.addEventListener('focus', soon, { signal: ends.signal });
        document.addEventListener('visibilitychange', soon, { signal: ends.signal });
      }
      canvas.addEventListener('dblclick', () => { const full = Math.PI * 2; now = { ...now, turn: now.turn - Math.round(now.turn / full) * full }; go({ turn: 0, tilt: 0 }); });
      canvas.addEventListener('keydown', (e) => {
        const by = { ArrowLeft: [-.25, 0], ArrowRight: [.25, 0], ArrowUp: [0, -.15], ArrowDown: [0, .15] }[e.key];
        if (by) { e.preventDefault(); turn(...by); }
        if (e.key === 'Enter' && life) { e.preventDefault(); touch({ zone: 'head', pull: -1, side: 1 }); soon(); }
      });
      size = new ResizeObserver(soon);
      size.observe(canvas);

      return {
        canvas, drop, torso, joined,
        /** The wearer's switch. Off, it stands as it was sent. */
        set lively(on) {
          if (on === lively) return;
          lively = on;
          if (life && !on) life = alive.make(h);
          soon();
        },
        /** What the systems say now: week, movement (1–3 a kick, 4 a contraction), inside, pats and boops so far. */
        tell(say) {
          const was = told;
          told = say;
          world.inside = say.inside;
          if (!was || still()) return;
          if (say.movement !== was.movement) life.moved(say.movement);
          if (say.pats > was.pats) life.touch('head');
          if (say.boops > was.boops) life.touch('nose');
          soon();
        },
        /** How much it has of each part in Unity, 0 to 1, for a part that no slider tells about. */
        rest: Object.fromEntries(GROWS.map((g, i) => [g, rest[i]])),
        /** How big each part is, and which one to look at from near ('' for all of it). `first`: no gliding. */
        show(grown, part, first) {
          let near = whole();
          if (SIDE[part] !== undefined) {
            // It steps back and follows as the part grows, so all of it stays in the picture.
            const s = spots[part], m = s.moves[GROWS.indexOf(part)].map((x) => x * much(grown[part]));
            near = { yaw: SIDE[part], x: mid[0] + (s.at[0] - mid[0]) * .4 + m[0] * .5, y: s.at[1] + m[1] * .5, z: mid[2] + (s.at[2] - mid[2]) * .5 + m[2] * .5, half: torso * .56 + Math.hypot(...m) * .6 };
          }
          const other = part !== looked;
          looked = part;
          go({ ...near, ...(other && { turn: 0, tilt: 0 }), ...Object.fromEntries(GROWS.map((g, i) => [`g${i}`, grown[g]])) }, first);
        },
        /** Where a spot is on the canvas, in CSS pixels. `off`: moved sideways and up, in lengths of the torso. */
        where(id, off = [0, 0]) {
          if (!seen) return null;
          const s = spots[id], p = [0, 1, 2].map((i) => s.at[i] + s.moves.reduce((a, m, k) => a + m[i] * seen.grown[k], 0) + (i < 2 ? off[i] * torso : 0));
          return onto(posed(p, s.v)).slice(0, 2);
        },
      };
    } catch (e) {
      drop();
      throw e;
    }
  }

  return { open };
})();
