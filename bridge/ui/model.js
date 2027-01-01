// The wearer's own avatar in 3D, for the Body page. It reads the file our Unity package made (bridge/core/src/models.rs
// has the format and checks it first) and draws it with WebGL. It draws only when something changes.
'use strict';

const model3d = (() => {
  const GROWS = ['chest', 'belly', 'butt', 'thighs'];
  const GLIDE = 500, LENS = 12 * Math.PI / 180;
  /** From where each part is looked at: 0 is the front, a quarter turn is the side. */
  const SIDE = { chest: .85, belly: .95, butt: 2.2, thighs: .7 };
  const VERTEX = `#version 300 es
    layout(location=0) in vec3 p; layout(location=1) in vec3 n; layout(location=2) in vec2 uv;
    layout(location=3) in vec3 p0; layout(location=4) in vec3 p1; layout(location=5) in vec3 p2; layout(location=6) in vec3 p3;
    layout(location=7) in vec3 n0; layout(location=8) in vec3 n1; layout(location=9) in vec3 n2; layout(location=10) in vec3 n3;
    uniform mat4 cam, view; uniform vec4 grown, map; out vec3 at, nn; out vec2 st;
    void main() {
      vec4 w = vec4(p + p0 * grown.x + p1 * grown.y + p2 * grown.z + p3 * grown.w, 1.);
      vec4 k = min(grown, 1.) * 2.;
      at = (view * w).xyz; nn = mat3(view) * (n + n0 * k.x + n1 * k.y + n2 * k.z + n3 * k.w);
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

  function program(gl) {
    const pr = gl.createProgram();
    for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, PIXEL]]) {
      const s = gl.createShader(kind);
      gl.shaderSource(s, text);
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

  /** Loads a model. `moved` is called after each picture, `lost` when it can't be drawn any more. */
  async function open(data, { moved, lost }) {
    const long = new DataView(data).getUint32(8, true), h = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 12, long))), base = 12 + long;
    const canvas = el('canvas', { class: 'model', role: 'img', tabindex: '0' });
    const gl = canvas.getContext('webgl2', { antialias: true, alpha: true });
    if (!gl) throw new Error("This PC can't show it in 3D.");
    let dead = false, frame = 0, size = null;
    const drop = () => { if (dead) return; dead = true; cancelAnimationFrame(frame); size?.disconnect(); gl.getExtension('WEBGL_lose_context')?.loseContext(); };
    canvas.addEventListener('webglcontextlost', () => { if (!dead) { drop(); lost(); } });
    try {
      const pr = program(gl), at = (n) => gl.getUniformLocation(pr, n), u = Object.fromEntries(['cam', 'view', 'grown', 'map', 'tint', 'cut', 'pass'].map((n) => [n, at(n)]));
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

      // A marker moves with the spot of the body it is on.
      const spots = Object.fromEntries(Object.entries(h.spots).map(([id, s]) => {
        let best = 0, least = Infinity;
        for (let v = 0; v < n; v++) {
          const d = (points[v * 3] - s[0]) ** 2 + (points[v * 3 + 1] - s[1]) ** 2 + (points[v * 3 + 2] - s[2]) ** 2;
          if (d < least) [best, least] = [v, d];
        }
        return [id, { at: s, moves: GROWS.map((g) => [...floats(h.grows[g].points, 3).subarray(best * 3, best * 3 + 3)]) }];
      }));
      data = null;

      const [lo, hi, mid, torso] = [h.low, h.high, h.middle, h.torso];
      const rest = GROWS.map((g) => h.grows[g].rest);
      const whole = () => ({ yaw: 0, x: mid[0], y: (lo[1] + hi[1]) / 2, z: mid[2], half: (hi[1] - lo[1]) * .53 });
      /** Everything that glides: where from, how big each part is, and how far the wearer turned it. */
      let now = { ...whole(), turn: 0, tilt: 0, g0: rest[0], g1: rest[1], g2: rest[2], g3: rest[3] }, from = now, to = { ...now }, began = 0, gliding = false, looked = '';

      const mul = (a, b) => Array.from({ length: 16 }, (_, i) => [0, 1, 2, 3].reduce((s, k) => s + a[k * 4 + i % 4] * b[(i >> 2) * 4 + k], 0));
      let seen = null;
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
        seen = { full: mul(cam, view), wide, tall, grown };
        gl.viewport(0, 0, w, t);
        gl.clearColor(0, 0, 0, 0);
        gl.depthMask(true);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
        gl.enable(gl.DEPTH_TEST);
        gl.useProgram(pr);
        gl.uniformMatrix4fv(u.cam, false, cam);
        gl.uniformMatrix4fv(u.view, false, view);
        gl.uniform4fv(u.grown, grown);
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
        paint();
        if (gliding) soon();
      }
      function soon() { if (!frame && !dead) frame = requestAnimationFrame(step); }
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
        soon();
      };
      let hold = null;
      canvas.addEventListener('pointerdown', (e) => { if (e.button === 0) { hold = [e.clientX, e.clientY]; canvas.setPointerCapture(e.pointerId); } });
      canvas.addEventListener('pointermove', (e) => { if (hold) { turn((e.clientX - hold[0]) * .011, (e.clientY - hold[1]) * .007); hold = [e.clientX, e.clientY]; } });
      for (const end of ['pointerup', 'pointercancel', 'lostpointercapture']) canvas.addEventListener(end, () => { hold = null; });
      canvas.addEventListener('dblclick', () => { const full = Math.PI * 2; now = { ...now, turn: now.turn - Math.round(now.turn / full) * full }; go({ turn: 0, tilt: 0 }); });
      canvas.addEventListener('keydown', (e) => {
        const by = { ArrowLeft: [-.25, 0], ArrowRight: [.25, 0], ArrowUp: [0, -.15], ArrowDown: [0, .15] }[e.key];
        if (by) { e.preventDefault(); turn(...by); }
      });
      size = new ResizeObserver(soon);
      size.observe(canvas);

      return {
        canvas, drop, torso,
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
          const c = [0, 1, 3].map((r) => seen.full[r] * p[0] + seen.full[4 + r] * p[1] + seen.full[8 + r] * p[2] + seen.full[12 + r]);
          return [(c[0] / c[2] + 1) / 2 * seen.wide, (1 - c[1] / c[2]) / 2 * seen.tall];
        },
      };
    } catch (e) {
      drop();
      throw e;
    }
  }

  return { open };
})();
