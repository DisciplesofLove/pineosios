// Joy Space home screen: the phone's apps float around ATOM in a small 3D space,
// like Joy Space in JoyCreate on the PC. Drag to look around, pinch to zoom, tap to open,
// tap ATOM to talk to Joy. bridge.js hands the home screen's tiles to build() and puts
// the page it returns in the pager, after the rundown.
(function () {
  // Where the camera is. Kept across redraws (the app sends a new screen every few seconds).
  const cam = { yaw: 0, tilt: 0, zoom: 1.2 };
  let cur = 0;             // which home screen the space shows
  let hinted = false;
  // Each screen's name and world, the character in the middle, and what has been shown once.
  let names = [], themes = [], avatarId = 'atom', played = 0, pendingWalk = null;
  // A door being stepped through when the app redraws: the new space starts on the other side.
  let goTarget = null;
  // The character outlives redraws (the app sends a new screen every few seconds), so a
  // walk or a wave carries on: the same element moves into each new space.
  let botEl = null, walking = false;
  const botAt = { x: 0, z: 0 };
  // What the character wears ({ hat, glasses, cape }), and its moods.
  let outfit = {}, dressKey = '';
  const mood = { coldAt: 0, cheerFor: null, happyT: 0 };
  // The sky and weather: the hour and the weather line (pineSpace.debug or "make it snow" can change them).
  const sky = { weather: '', force: null, forceUntil: 0, hour: null };
  // Tilting the phone looks around a little (parallax); off in the studio.
  const par = { y: 0, t: 0 };
  let tiltOn = true;
  try { tiltOn = localStorage.getItem('pm-tilt') !== '0'; } catch (_) {}
  // Where each tile was drawn, so after a tidy (or a move) the apps glide to their new places.
  const prevPos = new Map();
  // How far each thing is moved from where the camera puts it, so nothing covers anything (tidyUp).
  // Kept across redraws. `dropped` is the app put down last: it keeps its place, others make room.
  const nudge = new Map();
  let dropped = null;
  let glideUntil = 0, lastSaved = {}, tapT = 0;
  // Build 3: news per app (counts), held while focusing; the morning show; ATOM's jobs on the PC.
  let seenNews = null, heldNews = new Set(), lastGlance = {}, atomBusy = 0;
  let focusUntil = 0, focusFrom = 0;
  // Build 4: the Memory Garden's photos (ids; pictures fetched once), and visiting a friend's space.
  let garden = [], visiting = null, hostEl = null;
  const photoUrl = new Map();
  try { focusUntil = +(localStorage.getItem('pm-focus-until') || 0); focusFrom = +(localStorage.getItem('pm-focus-from') || 0); } catch (_) {}
  const live = () => document.querySelector('.pm-spacepage');
  // `long`: Joy's answer, a few lines in a wider bubble.
  const say = (text, ms, long) => {
    const b = botEl && botEl.querySelector('.pm-say'); if (!b) return;
    b.textContent = text; botEl.classList.add('pm-saying'); botEl.classList.toggle('pm-long', !!long);
    if (long) botEl.classList.remove('pm-thinking');
    clearTimeout(say.t); say.t = setTimeout(() => botEl.classList.remove('pm-saying'), ms || 1600);
  };
  const wait = ms => new Promise(r => setTimeout(r, ms));
  // Walk to (x, z) on the floor of whichever space is showing.
  const stroll = (x, z) => new Promise(done => {
    const fx = botAt.x, fz = botAt.z, d = Math.hypot(x - fx, z - fz), dur = 420 + d * 260, t0 = performance.now();
    const pg = live(), P = pg && pg._lens && pg._lens();
    const sx = P ? P({ x: fx, y: 0, z: fz }).x : 0, ex = P ? P({ x, y: 0, z }).x : 0;
    botEl.dataset.dir = ex < sx - 2 ? 'l' : 'r';
    walking = true; botEl.classList.add('pm-walking');
    const step = now => {
      const t = Math.min(1, (now - t0) / dur), e = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2;
      botAt.x = fx + (x - fx) * e; botAt.z = fz + (z - fz) * e;
      const p = live(); if (p && p._place) p._place();
      if (t < 1) requestAnimationFrame(step); else { botEl.classList.remove('pm-walking'); done(); }
    };
    requestAnimationFrame(step);
  });
  // Walk over to each app Joy used, tap it, say what was done, and come back.
  async function walk(list) {
    if (walking) return;
    walking = true;
    for (const item of list) {
      if (!window.pineSpace.face(item.key)) continue;
      await wait(380);
      const p = live(), at = p && p._spot && p._spot(item.key);
      if (!at) continue;
      const r = Math.hypot(at.x, at.z), k = r > 0.01 ? Math.max(0, (r - 0.85) / r) : 0;
      await stroll(at.x * k, at.z * k);
      const poke = () => { const t = document.querySelector(`.pm-spacepage .p-app[data-key="${CSS.escape(item.key)}"]`); if (t) t.classList.add('pm-poked'); return t; };
      poke(); if (!(botEl.classList.contains('pm-long') && botEl.classList.contains('pm-saying'))) say(item.say || 'Done!', 1500);
      await wait(1500);
      const t = poke(); if (t) t.classList.remove('pm-poked');
    }
    await stroll(0, 0);
    walking = false; botEl.dataset.dir = '';
    const p = live(); if (p && p._place) p._place();
  }
  let lastTouch = Date.now(), greeted = false, hiddenAt = 0, pointer = null;

  // Joy Space's worlds: the sky (three colors, middle out), the nebula, the floor's
  // rings, the stars (bubbles under the sea, fireflies in the forest) and the doors.
  const WORLDS = {
    galaxy: { name: 'Galaxy', sky: ['#2a1d6b', '#160f3d', '#0a0918'], neb: ['139,124,255', '255,95,163', '46,227,199'], ring: '139,124,255', ring2: '46,227,199', star: '#e9e6ff', door: ['#2ee3c7', '#169e8a'] },
    ocean: { name: 'Ocean', sky: ['#11608f', '#0a3357', '#041526'], neb: ['46,200,240', '120,255,220', '60,120,255'], ring: '90,210,255', ring2: '140,255,225', star: '#c9f3ff', door: ['#3ec8ff', '#1677b8'] },
    forest: { name: 'Forest', sky: ['#24663f', '#113322', '#06140d'], neb: ['140,230,120', '255,220,110', '60,180,120'], ring: '150,235,130', ring2: '255,222,120', star: '#fff3a8', door: ['#8be36a', '#3f9a3a'] },
    sunset: { name: 'Sunset', sky: ['#ff8a5b', '#8a2f6e', '#1f0b30'], neb: ['255,170,110', '255,95,163', '255,210,120'], ring: '255,180,120', ring2: '255,110,170', star: '#ffe6c9', door: ['#ffb067', '#e0573d'] },
    neon: { name: 'Neon city', sky: ['#33004d', '#14001f', '#05000a'], neb: ['255,60,200', '0,240,255', '160,60,255'], ring: '255,70,210', ring2: '0,240,255', star: '#ff9cf0', door: ['#ff4fd8', '#7a1fff'] },
    candy: { name: 'Candy land', sky: ['#ff9fd6', '#b882ef', '#4b2a7a'], neb: ['255,255,255', '255,200,240', '190,240,255'], ring: '255,255,255', ring2: '255,214,240', star: '#ffffff', door: ['#ff8ccf', '#c25bd6'] },
  };
  const worldOf = n => WORLDS[themes[n]] ? themes[n] : 'galaxy';
  addEventListener('pointerdown', e => { lastTouch = Date.now(); pointer = { x: e.clientX, y: e.clientY, t: Date.now() }; }, true);
  addEventListener('pointermove', e => { pointer = { x: e.clientX, y: e.clientY, t: Date.now() }; }, true);
  document.addEventListener('visibilitychange', () => { if (document.hidden) hiddenAt = Date.now(); else if (hiddenAt && Date.now() - hiddenAt > 60000) greeted = false; });

  // Built-in apps get pictures, like Joy Space's 3D icons.
  const EMOJI = { clock: '⏰', weather: '⛅', notes: '📝', calc: '🧮', contacts: '👥', files: '📂', store: '🛍️',
    settings: '⚙️', create: '✨', plan: '📶', phone: '📞', messages: '💬', browser: '🌐', camera: '📷' };
  const JOY = ['create', 'store', 'plan'];
  const SUB = { joy: 'Joy', app: 'App', phone: 'Phone app', web: 'Web app' };
  const kindOf = b => b.classList.contains('pm-group') ? 'group' : b.dataset.pkg ? 'phone' : b.dataset.app ? (JOY.includes(b.dataset.app) ? 'joy' : 'app') : 'web';

  function calendarIcon(i) {
    const d = new Date();
    i.textContent = '';
    const m = document.createElement('small'); m.textContent = d.toLocaleDateString([], { month: 'short' }).toUpperCase();
    const n = document.createElement('b'); n.textContent = d.getDate();
    i.appendChild(m); i.appendChild(n); i.classList.add('pm-cal');
  }

  // Dress a tile for the space: its picture, its kind (the glow color) and a line under its name.
  function dress(b, glance) {
    const kind = kindOf(b), i = b.querySelector('i');
    b.classList.add('pm-st', 'pm-k-' + kind);
    const app = b.dataset.app;
    if (i && app === 'calendar') calendarIcon(i);
    else if (i && EMOJI[app]) { i.textContent = EMOJI[app]; i.classList.add('pm-emo'); }
    let sub = glance[app];
    if (!sub && kind === 'group') { const n = Number(b.dataset.count || 0); sub = n === 1 ? '1 app' : n + ' apps'; }
    if (!b.querySelector('.pm-sub')) {
      const s = document.createElement('small'); s.className = 'pm-sub'; s.textContent = sub || SUB[kind] || '';
      b.appendChild(s);
    }
    return kind;
  }

  // The dock's apps get the same pictures.
  function dock(root) {
    root.querySelectorAll('.p-dock .p-app[data-app]').forEach(b => {
      const i = b.querySelector('i'), e = EMOJI[b.dataset.app];
      if (i && e && !i.classList.contains('pm-emo')) { i.textContent = e; i.classList.add('pm-emo'); }
    });
  }

  // Tiles sit on rings around ATOM, a little above the floor, each at its own height.
  const RINGS = [{ r: 2.2, n: 7 }, { r: 3.4, n: 10 }, { r: 4.6, n: 14 }, { r: 5.7, n: 17 }];
  // Each home screen is its own space around ATOM; its apps fill rings from the middle out.
  // A tile the owner put somewhere (by dragging it) stays there; the rest take the
  // free places on the rings, away from the ones that were put.
  function spots(screens, saved) {
    const out = [];
    screens.forEach((list, screen) => {
      const put = list.map(b => { const p = saved[b.dataset.key]; return Array.isArray(p) && p.length === 2 && isFinite(p[0]) && isFinite(p[1]) ? p : null; });
      const taken = put.filter(Boolean);
      const free = ringsFrom(0, list.length + taken.length * 2, screen).filter(q => taken.every(([x, z]) => Math.hypot(q.x - x, q.z - z) > 1.05));
      let k = 0;
      put.forEach((p, n) => {
        if (p) out.push({ screen, a: Math.atan2(p[0], p[1]), x: p[0], z: p[1], y: 0.4 + 0.18 * Math.sin(n * 1.9) });
        else out.push(free[k++] || ringsFrom(0, list.length, screen)[n]);
      });
    });
    return out;
  }
  const screenName = n => names[n] || (n === 0 ? 'Home' : 'Screen ' + (n + 1));
  function ringsFrom(ring, count, screen) {
    const out = [];
    let left = count;
    for (; left > 0; ring++) {
      const R = RINGS[Math.min(ring, RINGS.length - 1)], r = R.r + Math.max(0, ring - RINGS.length + 1) * 0.7;
      const n = Math.min(left, R.n), turn = ring === 0 ? Math.PI / 6 : ring * 0.45;
      for (let k = 0; k < n; k++) {
        const a = turn + (k / n) * Math.PI * 2;
        out.push({ screen, a, x: Math.sin(a) * r, z: Math.cos(a) * r, y: 0.3 + ring * 0.12 + 0.18 * Math.sin(k * 1.9 + ring * 1.3) });
      }
      left -= n;
    }
    return out;
  }

  // A tiny perspective camera that circles ATOM and looks down at it from above.
  // lens() projects with a focal length of 1 around (0, 0); camera() sizes that so the
  // farthest ring fits between the top bar and the ask bar, whichever way it is turned.
  function lens(zoom, tilt, yaw) {
    const D = 2.6 / zoom, H = (6.6 + tilt * 1.5) / zoom, look = 0.1;
    const L = Math.hypot(H - look, D), sa = (H - look) / L, ca = D / L;
    const c = Math.cos(yaw), s = Math.sin(yaw);
    const fn = p => {
      const xr = p.x * c - p.z * s, zr = p.x * s + p.z * c;
      const py = p.y - H, pz = zr - D;
      const yv = py * ca - pz * sa, depth = -(py * sa + pz * ca);
      return { x: xr / depth, y: -yv / depth, s: L / depth, depth };
    };
    fn.k = { H, D, sa, ca, yaw };
    return fn;
  }
  function camera(w, h, reach) {
    // The outer ring, all the way round: its widest and its nearest and farthest points.
    const base = lens(1, 0, 0);
    let minX = 0, maxX = 0, minY = 0, maxY = 0;
    for (let k = 0; k < 48; k++) {
      const a = (k / 48) * Math.PI * 2, q = base({ x: Math.sin(a) * reach, y: 0.45, z: Math.cos(a) * reach });
      minX = Math.min(minX, q.x); maxX = Math.max(maxX, q.x); minY = Math.min(minY, q.y); maxY = Math.max(maxY, q.y);
    }
    const top = 128, bottom = Math.max(top + 200, h - 220);
    const f = Math.min((w / 2 - 52) / Math.max(0.01, maxX, -minX), (bottom - top) / Math.max(0.01, maxY - minY));
    const cx = w / 2, cy = (top + bottom) / 2 - f * (maxY + minY) / 2;
    const P = lens(cam.zoom, Math.max(-1.6, Math.min(1.2, cam.tilt + par.t)), cam.yaw + par.y);
    // How big a tile is: about 0.8 of a floor unit across, so tiles keep their spacing
    // however much the space had to shrink to fit.
    const unit = f * base({ x: 0, y: 0.45, z: 0 }).s / base({ x: 0, y: 0.45, z: 0 }).depth / base({ x: 0, y: 0.45, z: 0 }).s;
    const size = Math.max(0.5, Math.min(1.2, unit * 1.05 / 56));
    const fn = p => { const q = P(p); return { x: cx + f * q.x, y: cy + f * q.y, s: q.s * size, depth: q.depth }; };
    // The other way: the point at height y0 under a spot on the screen (null above the horizon).
    fn.back = (sx, sy, y0) => {
      const x = (sx - cx) / f, y = (sy - cy) / f;
      const k = P.k, py = y0 - k.H, den = y * k.ca + k.sa;
      if (den <= 0.02) return null;
      const pz = py * (k.ca - y * k.sa) / den, depth = -(py * k.sa + pz * k.ca);
      if (depth <= 0.05) return null;
      const xr = x * depth, zr = pz + k.D, c = Math.cos(k.yaw), s = Math.sin(k.yaw);
      return { x: xr * c + zr * s, z: -xr * s + zr * c };
    };
    return fn;
  }

  // Keep things from covering each other on the screen. Each item is a box around the point (x, y)
  // the camera gives it: l/t/r/b reach out from that point. Items with m = 0 never move; the
  // rest give way by their weight m (heavier moves less), and stay inside `area`.
  // Sets each item's dx, dy. Returns false when they can't all fit. `rows`: pack them in rows if need be.
  function tidyUp(items, area, rows) {
    const free = items.filter(i => i.m > 0), GAP = 3;
    items.forEach(i => { i.dx = 0; i.dy = 0; });
    // Everything stays in the open part, until the owner zooms in: then things may be off the screen.
    const out = Math.max(0, Math.min(1, (cam.zoom - 1.25) / 0.3));
    const keepIn = i => {
      const lx = area.l + i.l, rx = area.r - i.r, ty = area.t + i.t, by = area.b - i.b;
      const x0 = lx - out * Math.max(0, lx - i.x), x1 = rx + out * Math.max(0, i.x - rx), y0 = ty - out * Math.max(0, ty - i.y), y1 = by + out * Math.max(0, i.y - by);
      i.dx = Math.max(x0, Math.min(x1, i.x + i.dx)) - i.x;
      i.dy = Math.max(y0, Math.min(y1, i.y + i.dy)) - i.y;
    };
    let clear = false;
    for (let round = 0; round < 90 && !clear; round++) {
      clear = true;
      for (let a = 0; a < items.length; a++) for (let b = a + 1; b < items.length; b++) {
        const p = items[a], q = items[b];
        if (!p.m && !q.m) continue;
        const px = p.x + p.dx, qx = q.x + q.dx, ox = Math.min(px + p.r - qx + q.l, qx + q.r - px + p.l) + GAP;
        if (ox <= 0.5) continue;
        const py = p.y + p.dy, qy = q.y + q.dy, oy = Math.min(py + p.b - qy + q.t, qy + q.b - py + p.t) + GAP;
        if (oy <= 0.5) continue;
        clear = false;
        // The shorter way out, shared by weight.
        const k = !p.m ? 0 : !q.m ? 1 : q.m / (p.m + q.m);
        if (ox < oy) {
          const mid = (p.x + p.dx + (p.r - p.l) / 2) - (q.x + q.dx + (q.r - q.l) / 2), dir = mid < 0 || (mid === 0 && a < b) ? -1 : 1;
          p.dx += dir * ox * k; q.dx -= dir * ox * (1 - k);
        } else {
          const mid = (p.y + p.dy + (p.b - p.t) / 2) - (q.y + q.dy + (q.b - q.t) / 2), dir = mid < 0 || (mid === 0 && a < b) ? -1 : 1;
          p.dy += dir * oy * k; q.dy -= dir * oy * (1 - k);
        }
      }
      free.forEach(keepIn);
    }
    if (clear) return true;
    // Boxed in: anything still covered goes to the nearest open place.
    const open = (i, among, packed) => {
      let best = null, bd = Infinity;
      const w = i.l + i.r, h = i.t + i.b;
      const boxes = among.filter(o => o !== i).map(o => [o.x + o.dx - o.l, o.x + o.dx + o.r, o.y + o.dy - o.t, o.y + o.dy + o.b]);
      // The nearest open place is in line with its own place, or right against something.
      const xs = [i.x, area.l + i.l, area.r - i.r], ys = [i.y, area.t + i.t, area.b - i.b];
      for (const q of boxes) { xs.push(q[0] - i.r - 1, q[1] + i.l + 1); ys.push(q[2] - i.b - 1, q[3] + i.t + 1); }
      const inX = xs.filter(x => x >= area.l + i.l && x <= area.r - i.r), inY = ys.filter(y => y >= area.t + i.t && y <= area.b - i.b);
      for (const y of inY) for (const x of inX) {
        const d = packed ? (y - i.t) * 1000 + x - i.l : (x - i.x) * (x - i.x) + (y - i.y) * (y - i.y);
        if (d >= bd) continue;
        const l = x - i.l + 0.5, t = y - i.t + 0.5;
        let hit = false;
        for (const q of boxes) if (l < q[1] && l + w - 1 > q[0] && t < q[3] && t + h - 1 > q[2]) { hit = true; break; }
        if (hit) continue;
        bd = d; best = [x - i.x, y - i.y];
      }
      return best;
    };
    const covered = i => items.some(o => o !== i && i.x + i.dx + i.r - 0.5 > o.x + o.dx - o.l && o.x + o.dx + o.r - 0.5 > i.x + i.dx - i.l && i.y + i.dy + i.b - 0.5 > o.y + o.dy - o.t && o.y + o.dy + o.b - 0.5 > i.y + i.dy - i.t);
    let all = true;
    free.slice().sort((p, q) => p.m - q.m).forEach(i => {
      if (!covered(i)) return;
      const at = open(i, items);
      if (at) [i.dx, i.dy] = at; else all = false;
    });
    if (all) return true;
    // Still no room: lay everything out again, the biggest first, each as near its own place as it can be.
    const was = free.map(i => [i.dx, i.dy]);
    const order = [i => (i.l + i.r) * (i.t + i.b), i => i.t + i.b];
    for (const packed of rows ? [false, true] : [false]) {
      const down = items.filter(i => !i.m), size = order[+packed];
      const fits = free.slice().sort((p, q) => size(q) - size(p)).every(i => {
        const at = open(i, down, packed);
        if (at) { [i.dx, i.dy] = at; down.push(i); }
        return !!at;
      });
      if (fits) return true;
    }
    free.forEach((f, n) => { [f.dx, f.dy] = was[n]; });
    return false;
  }

  // Stars stay put; the floor's rings and spokes turn with the camera.
  const STARS = Array.from({ length: 90 }, (_, n) => {
    const r = v => { const t = Math.sin(n * 127.1 + v * 311.7) * 43758.5453; return t - Math.floor(t); };
    return { x: r(1), y: r(2) * 0.8, s: 0.4 + r(3) * 1.3, a: 0.25 + r(4) * 0.6 };
  });
  function floor(cv, P, W, hr) {
    W = W || WORLDS.galaxy;
    if (hr === undefined) hr = hourNow();
    const ph = phase(hr), starK = { night: 1.25, dawn: 0.6, dusk: 0.7, day: 0.3 }[ph];
    const w = cv.clientWidth, h = cv.clientHeight, dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext('2d');
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const drift = cam.yaw * 18;
    for (const s of STARS) {
      const x = ((s.x * w + drift) % w + w) % w;
      g.globalAlpha = Math.min(1, s.a * starK); g.fillStyle = W.star;
      g.beginPath(); g.arc(x, s.y * h, s.s, 0, 7); g.fill();
    }
    g.globalAlpha = 1;
    // The sun crosses the sky in the day; the moon at night.
    const sp = sunAt(w, h, hr), wk = weatherKind();
    // Hidden behind the clouds in rain, storms and fog; dimmer when it's cloudy.
    g.globalAlpha = wk === 'rain' || wk === 'storm' || wk === 'fog' ? 0 : wk === 'cloud' ? 0.45 : 1;
    if (!g.globalAlpha) {} else if (sp.sun) {
      const glow = g.createRadialGradient(sp.x, sp.y, 0, sp.x, sp.y, 70);
      glow.addColorStop(0, 'rgba(255,236,170,.75)'); glow.addColorStop(0.25, 'rgba(255,200,110,.35)'); glow.addColorStop(1, 'rgba(255,170,90,0)');
      g.fillStyle = glow; g.beginPath(); g.arc(sp.x, sp.y, 70, 0, 7); g.fill();
      g.fillStyle = ph === 'day' ? '#fff6d6' : '#ffc27a'; g.beginPath(); g.arc(sp.x, sp.y, 17, 0, 7); g.fill();
    } else {
      const glow = g.createRadialGradient(sp.x, sp.y, 0, sp.x, sp.y, 46);
      glow.addColorStop(0, 'rgba(220,230,255,.35)'); glow.addColorStop(1, 'rgba(220,230,255,0)');
      g.fillStyle = glow; g.beginPath(); g.arc(sp.x, sp.y, 46, 0, 7); g.fill();
      g.fillStyle = '#f1f3ff'; g.beginPath(); g.arc(sp.x, sp.y, 13, 0, 7); g.fill();
      g.globalCompositeOperation = 'destination-out';
      g.beginPath(); g.arc(sp.x + 6, sp.y - 4, 11.5, 0, 7); g.fill();
      g.globalCompositeOperation = 'source-over';
    }
    g.globalAlpha = 1;
    const ring = (r, style, width) => {
      g.beginPath();
      let started = false;
      for (let k = 0; k <= 96; k++) {
        const a = (k / 96) * Math.PI * 2, q = P({ x: Math.sin(a) * r, y: 0, z: Math.cos(a) * r });
        if (q.depth < 0.4) { started = false; continue; }
        if (!started) { g.moveTo(q.x, q.y); started = true; } else g.lineTo(q.x, q.y);
      }
      g.strokeStyle = style; g.lineWidth = width; g.stroke();
    };
    // Spokes out from the middle.
    g.lineWidth = 1;
    for (let k = 0; k < 16; k++) {
      const a = (k / 16) * Math.PI * 2, q1 = P({ x: Math.sin(a) * 0.7, y: 0, z: Math.cos(a) * 0.7 }), q2 = P({ x: Math.sin(a) * 6.6, y: 0, z: Math.cos(a) * 6.6 });
      if (q1.depth < 0.4 || q2.depth < 0.4) continue;
      const grad = g.createLinearGradient(q1.x, q1.y, q2.x, q2.y);
      grad.addColorStop(0, `rgba(${W.ring},.22)`); grad.addColorStop(1, `rgba(${W.ring},0)`);
      g.strokeStyle = grad; g.beginPath(); g.moveTo(q1.x, q1.y); g.lineTo(q2.x, q2.y); g.stroke();
    }
    ring(6.6, `rgba(${W.ring},.10)`, 1);
    ring(5.7, `rgba(${W.ring},.14)`, 1);
    ring(4.6, `rgba(${W.ring},.2)`, 1);
    ring(3.4, `rgba(${W.ring2},.24)`, 1.2);
    ring(2.2, `rgba(${W.ring},.34)`, 1.4);
    // The pad in the middle: a glowing ring on the floor.
    ring(0.55, `rgba(${W.ring2},.55)`, 2);
    ring(0.42, `rgba(${W.ring},.35)`, 6);
  }


  // The hour (with a fraction), unless pineSpace.debug set one.
  const hourNow = () => { if (sky.hour !== null) return sky.hour; const d = new Date(); return d.getHours() + d.getMinutes() / 60; };
  const phase = h => h >= 5 && h < 7.5 ? 'dawn' : h >= 7.5 && h < 17.5 ? 'day' : h >= 17.5 && h < 20 ? 'dusk' : 'night';
  // Where the sun (6 AM to 8 PM) or the moon is: an arc over the space, drifting as it turns.
  function sunAt(w, h, hr) {
    const day = hr >= 6 && hr < 20, t = day ? (hr - 6) / 14 : ((hr + 4) % 24) / 10;
    const k = Math.max(0, Math.min(1, t)), span = w + 160;
    const x = (((w * (0.12 + 0.76 * k) + cam.yaw * 30) % span) + span) % span - 80;
    return { sun: day, x, y: 150 + (1 - Math.sin(Math.PI * k)) * 110 };
  }
  // The weather in the space: "make it snow" for a while, else the weather app's line.
  function weatherKind() {
    const w = (Date.now() < sky.forceUntil && sky.force ? sky.force : sky.weather).toLowerCase();
    return /thunder|storm/.test(w) ? 'storm' : /snow|sleet|flurr/.test(w) ? 'snow' : /rain|drizzle|shower/.test(w) ? 'rain'
      : /fog|mist|haze/.test(w) ? 'fog' : /cloud|overcast/.test(w) ? 'cloud' : /clear|sun/.test(w) ? 'clear' : '';
  }
  function greeting() {
    const h = hourNow(), wk = weatherKind();
    if (h >= 22 || h < 5) return 'Up late? Hi!';
    if (wk === 'snow') return 'It\'s snowing! ❄️';
    if (wk === 'rain' || wk === 'storm') return 'Rainy day! Stay dry ☔';
    if (wk === 'clear' && h >= 7.5 && h < 17.5) return 'Sunny day! ☀️';
    return h < 12 ? 'Good morning!' : h < 17.5 ? 'Good afternoon!' : 'Good evening!';
  }
  const playOn = (cls, ms) => { if (!botEl) return; botEl.classList.remove(cls); void botEl.offsetWidth; botEl.classList.add(cls); clearTimeout(botEl['_t' + cls]); botEl['_t' + cls] = setTimeout(() => botEl.classList.remove(cls), ms); };
  // Little things that float up from the character: hearts, notes, confetti.
  function sprinkle(chars, n, cls) {
    if (!botEl) return;
    for (let k = 0; k < n; k++) {
      const e = document.createElement('i'); e.className = 'pm-fly ' + (cls || '');
      e.textContent = chars[k % chars.length];
      e.style.left = (20 + Math.random() * 60) + '%';
      e.style.setProperty('--dx', ((Math.random() - 0.5) * 70).toFixed(0) + 'px');
      e.style.animationDelay = (k * 90) + 'ms';
      botEl.appendChild(e); setTimeout(() => e.remove(), 1600 + k * 90);
    }
  }
  const happy = () => { playOn('pm-happy', 4000); };
  function giggle() {
    if (!botEl || walking) return;
    playOn('pm-giggle', 900); happy();
    sprinkle(['💖', '💕', '💗'], 4);
    const lines = ['Hehe! That tickles!', 'Hee hee!', 'More pets please!', 'I love that!', 'Purr... I mean, beep!'];
    say(lines[Math.floor(Math.random() * lines.length)], 1500);
    if (navigator.vibrate) try { navigator.vibrate(15); } catch (_) {}
  }
  function dance() {
    if (!botEl || walking) return;
    playOn('pm-dance', 2500); happy();
    sprinkle(['♪', '♫', '♪', '✨'], 6, 'pm-note');
    const lines = ['Dance party!', 'Watch my moves!', 'Woo hoo!', 'Boogie time!'];
    say(lines[Math.floor(Math.random() * lines.length)], 2200);
  }
  function cheer() {
    if (!botEl) return;
    playOn('pm-cheer', 2200); happy();
    sprinkle(['🎉', '✨', '⭐', '🎊', '✨'], 8, 'pm-confetti');
    say('All done! 🎉', 2400);
  }
  function spin() { if (!botEl) return; playOn('pm-spin', 1000); sprinkle(['✨', '✨', '✨'], 3); }
  // A new outfit: swap the picture, keep the character where it is (mid-walk too).
  function redress() {
    if (!botEl || !window.pineAvatars) return;
    const old = botEl.querySelector('svg'), t = document.createElement('div');
    t.innerHTML = pineAvatars.svg(avatarId, outfit);
    if (old) old.replaceWith(t.firstElementChild); else botEl.prepend(t.firstElementChild);
    botEl.dataset.dress = dressKey;
    const f = document.querySelector('.pm-joyface');
    if (f) f.innerHTML = pineAvatars.svg(avatarId, outfit);
  }

  // Weather inside the space: rain, snow, a storm's flashes, sunbeams, clouds, fog, shooting stars.
  // One loop for whichever space is showing; it stops while the space can't be seen.
  const fx = { page: null, cv: null, flash: null, kind: '', drops: [], flakes: [], clouds: [], star: null, nextBolt: 0, nextStar: 0, last: 0, run: 0, t: 0 };
  function weatherFx(page, cv, flash) {
    fx.page = page; fx.cv = cv; fx.flash = flash;
    if (!fx.run) fx.run = requestAnimationFrame(fxStep);
  }
  function fxStep(now) {
    fx.run = 0;
    const page = fx.page, cv = fx.cv;
    if (!page || !page.isConnected) return;
    // Out of sight (in the background, or Joy's chat over it): check again in a while.
    const off = document.hidden || document.querySelector('.p-sheet') || page.getBoundingClientRect().left > innerWidth / 2 || page.getBoundingClientRect().right < innerWidth / 2;
    if (off) { setTimeout(() => { if (!fx.run) fx.run = requestAnimationFrame(fxStep); }, 1000); return; }
    // Nothing in the sky right now: look again in a second instead of drawing every frame.
    const k0 = weatherKind(), p0 = phase(hourNow());
    if (!k0 && p0 !== 'night') { if (fx.kind !== '') { fx.kind = ''; page.dataset.weather = ''; cv.getContext('2d').clearRect(0, 0, cv.width, cv.height); } setTimeout(() => { if (!fx.run) fx.run = requestAnimationFrame(fxStep); }, 1000); return; }
    fx.run = requestAnimationFrame(fxStep);
    if (now - fx.last < 45) return;
    const dt = Math.min(0.1, (now - (fx.last || now)) / 1000); fx.last = now; fx.t += dt;
    const w = cv.clientWidth, h = cv.clientHeight; if (!w || !h) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext('2d'); g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, w, h);
    const kind = weatherKind(), hr = hourNow(), ph = phase(hr);
    if (kind !== fx.kind) { fx.kind = kind; page.dataset.weather = kind; }
    if (page.dataset.weather !== kind) page.dataset.weather = kind;
    const R = Math.random;
    if (kind === 'rain' || kind === 'storm') {
      const want = kind === 'storm' ? 150 : 100;
      while (fx.drops.length < want) fx.drops.push({ x: R() * w, y: R() * h, v: 520 + R() * 380, l: 9 + R() * 12, a: 0.25 + R() * 0.35 });
      fx.drops.length = want;
      const wind = kind === 'storm' ? -110 : -40;
      g.lineWidth = 1.2; g.lineCap = 'round';
      for (const d of fx.drops) {
        d.y += d.v * dt; d.x += wind * dt;
        if (d.y > h) { d.y = -d.l; d.x = R() * (w + 60); if (R() < 0.3) fx.splash = (fx.splash || []).concat([{ x: d.x, y: h * (0.55 + R() * 0.4), r: 1, a: 0.5 }]).slice(-14); }
        if (d.x < -20) d.x += w + 40;
        g.strokeStyle = `rgba(190,215,255,${d.a})`;
        g.beginPath(); g.moveTo(d.x, d.y); g.lineTo(d.x + wind * 0.02, d.y + d.l); g.stroke();
      }
      for (const sp of fx.splash || []) { sp.r += 30 * dt; sp.a -= 1.1 * dt; if (sp.a > 0) { g.strokeStyle = `rgba(200,225,255,${sp.a})`; g.beginPath(); g.ellipse(sp.x, sp.y, sp.r * 2, sp.r * 0.6, 0, 0, 7); g.stroke(); } }
      if (fx.splash) fx.splash = fx.splash.filter(sp => sp.a > 0);
      if (kind === 'storm') {
        if (!fx.nextBolt) fx.nextBolt = now + 2500 + R() * 4000;
        if (now > fx.nextBolt) {
          fx.nextBolt = now + 5000 + R() * 8000;
          fx.flash.classList.remove('pm-flashing'); void fx.flash.offsetWidth; fx.flash.classList.add('pm-flashing');
          if (botEl && !walking && R() < 0.5) { playOn('pm-startle', 700); setTimeout(() => say(R() < 0.5 ? 'Whoa!' : 'Eek, thunder!', 1200), 150); }
        }
      }
    } else fx.drops.length = 0;
    if (kind === 'snow') {
      while (fx.flakes.length < 80) fx.flakes.push({ x: R() * w, y: R() * h, r: 1.2 + R() * 2.6, v: 28 + R() * 40, ph: R() * 6 });
      g.fillStyle = '#ffffff';
      for (const f of fx.flakes) {
        f.y += f.v * dt; f.x += Math.sin(fx.t * 1.3 + f.ph) * 18 * dt;
        if (f.y > h) { f.y = -4; f.x = R() * w; }
        g.globalAlpha = 0.55 + f.r / 8; g.beginPath(); g.arc(f.x, f.y, f.r, 0, 7); g.fill();
      }
      g.globalAlpha = 1;
    } else fx.flakes.length = 0;
    if (kind === 'cloud' || kind === 'rain' || kind === 'storm') {
      while (fx.clouds.length < 5) fx.clouds.push({ x: R() * w, y: 110 + R() * 150, s: 50 + R() * 60, v: 6 + R() * 10 });
      const dark = kind === 'cloud' ? (ph === 'day' ? '255,255,255' : '190,190,220') : '120,125,150';
      for (const c of fx.clouds) {
        c.x += c.v * dt; if (c.x - c.s * 2 > w) { c.x = -c.s * 2; c.y = 110 + R() * 150; }
        for (const [ox, oy, k] of [[0, 0, 1], [-0.8, 0.25, 0.7], [0.85, 0.2, 0.75], [0.3, -0.35, 0.65]]) {
          const x = c.x + ox * c.s, y = c.y + oy * c.s, r = c.s * k;
          const gr = g.createRadialGradient(x, y, 0, x, y, r);
          gr.addColorStop(0, `rgba(${dark},.22)`); gr.addColorStop(1, `rgba(${dark},0)`);
          g.fillStyle = gr; g.beginPath(); g.arc(x, y, r, 0, 7); g.fill();
        }
      }
    } else fx.clouds.length = 0;
    if (kind === 'fog') {
      for (let k = 0; k < 4; k++) {
        const y = h * (0.35 + k * 0.15) + Math.sin(fx.t * 0.4 + k) * 12, x = ((fx.t * (12 + k * 6)) % (w * 2)) - w;
        const gr = g.createLinearGradient(0, y - 40, 0, y + 40);
        gr.addColorStop(0, 'rgba(220,225,240,0)'); gr.addColorStop(0.5, 'rgba(220,225,240,.16)'); gr.addColorStop(1, 'rgba(220,225,240,0)');
        g.fillStyle = gr; g.fillRect(x, y - 40, w * 2, 80);
      }
    }
    if (kind === 'clear' && ph !== 'night') {
      // Sunbeams fanning out from the sun, turning slowly.
      const sp = sunAt(w, h, hr);
      if (sp.sun) for (let k = 0; k < 7; k++) {
        const a = fx.t * 0.08 + k * (Math.PI * 2 / 7), len = Math.max(w, h);
        const gr = g.createRadialGradient(sp.x, sp.y, 20, sp.x, sp.y, len * 0.7);
        gr.addColorStop(0, 'rgba(255,236,170,.16)'); gr.addColorStop(1, 'rgba(255,236,170,0)');
        g.fillStyle = gr; g.beginPath(); g.moveTo(sp.x, sp.y);
        g.arc(sp.x, sp.y, len, a - 0.09, a + 0.09); g.closePath(); g.fill();
      }
    }
    if ((kind === 'clear' || kind === '') && ph === 'night') {
      // Now and then, a shooting star.
      if (!fx.nextStar) fx.nextStar = now + 3000 + R() * 6000;
      if (!fx.star && now > fx.nextStar) { fx.star = { x: R() * w * 0.8 + w * 0.1, y: 90 + R() * 120, vx: 380 + R() * 200, vy: 120 + R() * 60, life: 0.9 }; fx.nextStar = now + 7000 + R() * 12000; }
      const st = fx.star;
      if (st) {
        st.x += st.vx * dt; st.y += st.vy * dt; st.life -= dt;
        const gr = g.createLinearGradient(st.x, st.y, st.x - st.vx * 0.16, st.y - st.vy * 0.16);
        gr.addColorStop(0, `rgba(255,255,255,${Math.max(0, st.life)})`); gr.addColorStop(1, 'rgba(255,255,255,0)');
        g.strokeStyle = gr; g.lineWidth = 2; g.beginPath(); g.moveTo(st.x, st.y); g.lineTo(st.x - st.vx * 0.16, st.y - st.vy * 0.16); g.stroke();
        if (st.life <= 0) fx.star = null;
      }
    }
  }

  // Tilt the phone: the space shifts a little, as if looking around it. It slowly re-centers
  // on however the phone is held.
  let tiltBase = null;
  addEventListener('deviceorientation', e => {
    if (!tiltOn || e.beta == null || e.gamma == null) return;
    const b = Math.max(-80, Math.min(80, e.beta)), gm = Math.max(-60, Math.min(60, e.gamma));
    if (!tiltBase) tiltBase = { b, g: gm };
    tiltBase.b += (b - tiltBase.b) * 0.015; tiltBase.g += (gm - tiltBase.g) * 0.015;
    const ty = Math.max(-0.32, Math.min(0.32, (gm - tiltBase.g) * 0.014)), tt = Math.max(-0.28, Math.min(0.28, (b - tiltBase.b) * 0.011));
    const ny = par.y + (ty - par.y) * 0.3, nt = par.t + (tt - par.t) * 0.3;
    if (Math.abs(ny - par.y) + Math.abs(nt - par.t) < 0.0015) return;
    par.y = ny; par.t = nt;
    const p = live(); if (p && p._later && !document.querySelector('.pm-lifting')) p._later();
  });
  // Shake the phone: this screen's apps fly back onto their rings.
  let peaks = [], lastShake = 0;
  addEventListener('devicemotion', e => {
    const a = e.accelerationIncludingGravity || e.acceleration;
    if (!a || a.x == null) return;
    const m = Math.hypot(a.x, a.y || 0, a.z || 0), now = Date.now();
    if (Math.abs(m - 9.81) > 12 && (!peaks.length || now - peaks[peaks.length - 1] > 110)) peaks.push(now);
    peaks = peaks.filter(t => now - t < 1000);
    if (peaks.length >= 3 && now - lastShake > 2500) { peaks = []; lastShake = now; shook(); }
  });
  function shook() {
    const p = live();
    if (!p || document.querySelector('.p-sheet, .pm-studio, .pm-lifting, .p-menu')) return;
    const r = p.getBoundingClientRect(); if (r.right < innerWidth / 2 || r.left > innerWidth / 2) return;
    const mine = Array.from(p.querySelectorAll('.p-app[data-key]')).filter(b => +b.dataset.screen === cur).map(b => b.dataset.key);
    spin();
    if (!mine.some(k => k in lastSaved)) { say('Already tidy!', 1400); return; }
    say('Tidying up!', 1400);
    glideUntil = Date.now() + 1200;
    if (window.pineSpace.act) window.pineSpace.act({ type: 'home_tidy', page: cur });
  }

  // Joy's chat shows the character's face (its mouth moves while Joy talks).
  function joyFace(root) {
    const head = root.querySelector('.p-sheet header');
    if (!head || !window.pineAvatars) return;
    let f = head.querySelector('.pm-joyface');
    if (f && f.dataset.dress === dressKey) return;
    if (!f) { f = document.createElement('span'); f.className = 'pm-joyface'; f.setAttribute('aria-hidden', 'true'); const orb = head.querySelector('.p-orb'); if (orb) { orb.style.display = 'none'; orb.after(f); } else head.prepend(f); }
    f.dataset.dress = dressKey; f.innerHTML = pineAvatars.svg(avatarId, outfit);
  }

  // A paper plane flies in from the edge of the sky and lands on the app with news
  // (or, for an app that isn't on this screen, on the character).
  function plane(key) {
    const p = live(); if (!p) return;
    const tile = p.querySelector(`.p-app[data-key="${CSS.escape(key)}"]`);
    const onScreen = tile && +tile.dataset.screen === cur && tile.style.visibility !== 'hidden';
    const target = onScreen ? (tile.querySelector('i') || tile) : botEl && botEl.querySelector('svg');
    if (!target) return;
    const pr = p.getBoundingClientRect(), r = target.getBoundingClientRect();
    const tx = r.left + r.width / 2 - pr.left, ty = r.top + r.height * 0.3 - pr.top;
    const fromLeft = tx > pr.width / 2, sx = fromLeft ? -40 : pr.width + 40, sy = 120 + Math.random() * 60;
    const el = document.createElement('i'); el.className = 'pm-plane';
    el.innerHTML = '<svg viewBox="0 0 32 32" aria-hidden="true"><path d="M2 15 L30 3 L22 29 L15 19 Z" fill="#fff"/><path d="M15 19 L30 3 L11 17 Z" fill="#d9dcff"/><path d="M15 19 L14 26 L19 22" fill="#b9bdf0"/></svg>';
    p.appendChild(el);
    const dir = fromLeft ? 1 : -1, mx = (sx + tx) / 2, my = Math.min(sy, ty) - 70;
    const pts = [[sx, sy], [mx - dir * 30, my + 40], [mx + dir * 40, my - 20], [tx - dir * 30, ty - 40], [tx, ty]];
    const rot = (a, b) => Math.atan2(b[1] - a[1], b[0] - a[0]) * 180 / Math.PI + 45;
    const frames = pts.map((q, i) => ({ transform: `translate(${q[0]}px,${q[1]}px) translate(-50%,-50%) rotate(${rot(pts[Math.max(0, i - 1)], pts[Math.min(pts.length - 1, i + (i ? 0 : 1))])}deg) scale(${i === pts.length - 1 ? 0.5 : 1})`, opacity: i === pts.length - 1 ? 0.2 : 1 }));
    const run = el.animate ? el.animate(frames, { duration: 1500, easing: 'cubic-bezier(.4,.1,.4,1)', fill: 'forwards' }) : null;
    const land = () => {
      el.remove();
      const t = onScreen && document.querySelector(`.pm-spacepage .p-app[data-key="${CSS.escape(key)}"]`);
      if (t) { t.classList.add('pm-landed'); setTimeout(() => t.classList.remove('pm-landed'), 900); }
      else if (!walking) { playOn('pm-startle', 600); say(key === '_other' ? 'You got a notification!' : 'News for an app on another screen!', 1800); }
    };
    if (run) run.onfinish = land; else setTimeout(land, 1500);
  }

  // An app dropped on (or flicked at) the character: it catches it and helps with it.
  const HELP = { 'app:weather': "What's the weather today?", 'app:calendar': "What's on my calendar today?", 'app:clock': 'What alarms and timers do I have?',
    'app:notes': 'What are my latest notes?', 'app:calc': 'What can you calculate for me?', 'app:contacts': 'Who did I add to my contacts lately?', 'app:files': 'What files did I get lately?',
    'app:store': 'What apps can I install?', 'app:plan': "How's my phone plan?", 'app:messages': 'Do I have new messages?' };
  function catchApp(key, name) {
    if (!botEl) return;
    playOn('pm-catchit', 900); sprinkle(['✨', '⭐'], 3);
    const q = HELP[key] || (key.startsWith('pkg:') ? 'What did I miss?' : `What can you do with ${name || 'this app'}?`);
    say(`Ooh, ${name || 'that'}! Let me help.`, 1600);
    setTimeout(() => {
      if (window.pineSpace.thinking) window.pineSpace.thinking(true);
      if (window.pine && window.pine.ask) window.pine.ask(q, true);
    }, 700);
  }

  // The morning show: once a day, between 5 and 11:30 in the morning.
  const today = () => new Date().toDateString();
  function morningDue() {
    const h = hourNow();
    let done = ''; try { done = localStorage.getItem('pm-morning') || ''; } catch (_) {}
    // Not under test automation (tests start it themselves).
    return !navigator.webdriver && h >= 5 && h < 11.5 && done !== today() && !document.querySelector('.p-sheet') && Date.now() >= focusUntil;
  }
  async function morningShow(asked) {
    try { localStorage.setItem('pm-morning', today()); } catch (_) {}
    const p = live(); if (!p || walking) return;
    p.classList.add('pm-sunrise'); setTimeout(() => p.classList.remove('pm-sunrise'), 4200);
    playOn('pm-hello', 1900);
    say(hourNow() < 12 ? 'Good morning! ☀️ Here\'s your day.' : 'Here\'s your day!', 2200);
    await wait(2300);
    const g = lastGlance, list = [];
    const has = k => p.querySelector(`.p-app[data-key="${k}"]`);
    if (g.weather && has('app:weather')) list.push({ key: 'app:weather', say: 'Weather: ' + g.weather });
    if (has('app:calendar')) list.push({ key: 'app:calendar', say: g.calendar ? 'Next up: ' + g.calendar : 'Nothing on your calendar today!' });
    if (g.clock && has('app:clock')) list.push({ key: 'app:clock', say: g.clock });
    if (list.length) await walk(list);
    const apps = Object.keys(seenNews || {}).length, total = Object.values(seenNews || {}).reduce((a, b) => a + (+b || 0), 0);
    if (total) { say(total === 1 ? 'You have 1 notification waiting.' : `You have ${total} notifications from ${apps} app${apps === 1 ? '' : 's'}.`, 2400); await wait(2500); }
    if (atomBusy) { say("I'm already working on your PC.", 2200); await wait(2300); }
    playOn('pm-cheer', 2200); sprinkle(['☀️', '✨', '🌼'], 5, 'pm-confetti');
    say('Have a wonderful day!', 2400);
  }

  // Focus: a calm bubble over the space for so many minutes; news waits until it's over.
  let focusTick = 0;
  function startFocus(min) {
    focusFrom = Date.now(); focusUntil = focusFrom + min * 60000;
    try { localStorage.setItem('pm-focus-until', focusUntil); localStorage.setItem('pm-focus-from', focusFrom); } catch (_) {}
    const p = live(); if (p) p.classList.add('pm-focus');
    focusBadge(true); playOn('pm-hello', 900);
    say(`Focus time! ${min} minutes. 🎧`, 2200);
  }
  function endFocus(early) {
    const was = focusUntil; focusUntil = 0;
    try { localStorage.removeItem('pm-focus-until'); localStorage.removeItem('pm-focus-from'); } catch (_) {}
    const p = live(); if (p) p.classList.remove('pm-focus');
    focusBadge(false);
    if (!was) return;
    const held = [...heldNews]; heldNews.clear();
    playOn('pm-cheer', 2200); sprinkle(['🎉', '✨', '⭐'], 6, 'pm-confetti');
    say(held.length ? `Focus done! ${held.length} app${held.length === 1 ? '' : 's'} sent news.` : (early ? 'Focus is over. Nice work!' : 'Focus done! Great job! 🎉'), 2600);
    held.slice(0, 4).forEach((k, i) => setTimeout(() => plane(k), 1200 + i * 650));
  }
  // The timer under the character while focusing, with a way out.
  function focusBadge(on) {
    if (!botEl) return;
    let f = botEl.querySelector('.pm-ftime');
    if (!on) { if (f) f.remove(); botEl.classList.remove('pm-focusing'); clearInterval(focusTick); focusTick = 0; return; }
    botEl.classList.add('pm-focusing');
    if (!f) {
      f = document.createElement('span'); f.className = 'pm-ftime';
      f.innerHTML = '<svg viewBox="0 0 36 36" aria-hidden="true"><circle cx="18" cy="18" r="15" class="pm-ftrack"/><circle cx="18" cy="18" r="15" class="pm-fleft"/></svg><b></b><em role="button" tabindex="0">End</em>';
      f.querySelector('em').addEventListener('click', e => { e.stopPropagation(); e.preventDefault(); endFocus(true); });
      f.querySelector('em').addEventListener('pointerdown', e => e.stopPropagation());
      botEl.appendChild(f);
    }
    const tick = () => {
      if (Date.now() >= focusUntil) return endFocus(false);
      const left = focusUntil - Date.now(), all = Math.max(1, focusUntil - focusFrom);
      f.querySelector('b').textContent = left >= 60000 ? Math.ceil(left / 60000) + ' min' : Math.ceil(left / 1000) + ' s';
      f.querySelector('.pm-fleft').style.strokeDashoffset = (94.25 * (1 - left / all)).toFixed(1);
    };
    tick();
    if (!focusTick) focusTick = setInterval(tick, 1000);
  }

  // A garden photo, as a data URL (asked of the app once, then kept).
  function gardenPic(id) {
    if (photoUrl.has(id)) return Promise.resolve(photoUrl.get(id));
    if (!(window.pine && window.pine.blob)) return Promise.resolve(null);
    const p = window.pine.blob({ what: 'garden', id }).then(r => { const u = r && r.b64 ? 'data:image/jpeg;base64,' + r.b64 : null; if (u) photoUrl.set(id, u); else photoUrl.delete(id); return u; }).catch(() => { photoUrl.delete(id); return null; });
    photoUrl.set(id, null);
    return p;
  }
  const plantedOn = id => { const d = new Date(+id); return isNaN(d) ? '' : d.toLocaleDateString(undefined, { month: 'long', day: 'numeric', year: 'numeric' }); };
  // Plant photos: the phone's picker, or (anywhere else) a file box. Pictures are made small first.
  function plant() {
    if (window.PineAndroid && window.PineAndroid.pick) { say('Pick some photos to plant! 🌱', 2000); return window.PineAndroid.pick('garden'); }
    const inp = document.createElement('input'); inp.type = 'file'; inp.accept = 'image/*'; inp.multiple = true; inp.id = 'pm-plant'; inp.hidden = true;
    inp.addEventListener('change', async () => {
      const out = [];
      for (const f of Array.from(inp.files || []).slice(0, 12)) {
        try {
          const url = await new Promise((ok, no) => { const r = new FileReader(); r.onload = () => ok(r.result); r.onerror = no; r.readAsDataURL(f); });
          const img = await new Promise((ok, no) => { const i = new Image(); i.onload = () => ok(i); i.onerror = no; i.src = url; });
          const k = Math.min(1, 720 / Math.max(img.width, img.height)), c = document.createElement('canvas');
          c.width = Math.round(img.width * k); c.height = Math.round(img.height * k);
          c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
          out.push(c.toDataURL('image/jpeg', 0.84).split(',')[1]);
        } catch (_) {}
      }
      inp.remove();
      if (out.length && window.pineSpace.act) window.pineSpace.act({ type: 'garden_add', b64: out });
    });
    document.body.appendChild(inp);
    inp.click();
  }
  // Show off the garden: the space turns slowly all the way round.
  function gardenTour(page) {
    if (!page.isConnected || !garden.length) { if (!garden.length) say('Plant a photo to start your garden! 🌱', 2400); return; }
    say(garden.length === 1 ? 'Your Memory Garden! 🌷' : `Your Memory Garden: ${garden.length} memories 🌷`, 2600);
    const from = cam.yaw, t0 = performance.now(), dur = 7000;
    const step = now => { if (!page.isConnected) return; const t = Math.min(1, (now - t0) / dur), e = t < 0.5 ? 2 * t * t : 1 - Math.pow(-2 * t + 2, 2) / 2; cam.yaw = from + e * Math.PI * 2; if (page._place) page._place(); if (t < 1 && !document.querySelector('.pm-lifting')) requestAnimationFrame(step); };
    requestAnimationFrame(step);
  }
  // A photo, big: when it was planted, and what to do with it.
  function lightbox(id) {
    document.querySelectorAll('.pm-lightbox').forEach(e => e.remove());
    const m = document.createElement('div'); m.className = 'pm-lightbox';
    const scrim = document.createElement('button'); scrim.className = 'pm-stscrim'; scrim.setAttribute('aria-label', 'Close');
    const card = document.createElement('div'); card.className = 'pm-lbcard';
    const img = document.createElement('img'); img.alt = 'A photo from your Memory Garden';
    gardenPic(id).then(u => { if (u) img.src = u; });
    const cap = document.createElement('p'); cap.textContent = plantedOn(id) ? 'Planted ' + plantedOn(id) : 'In your Memory Garden';
    const row = document.createElement('div'); row.className = 'pm-lbrow';
    const btn = (cls, text, fn) => { const b = document.createElement('button'); b.className = cls; b.textContent = text; b.addEventListener('click', fn); row.appendChild(b); return b; };
    const close = () => m.remove();
    btn('pm-lbcard-btn primary pm-lbpost', 'Make a postcard', () => { close(); postcard(id); });
    btn('pm-lbcard-btn pm-lbremove', 'Remove', () => { close(); garden = garden.filter(g => g !== id); photoUrl.delete(id); if (window.pineSpace.act) window.pineSpace.act({ type: 'garden_remove', id }); say('Okay, I took it out.', 1600); });
    btn('pm-lbcard-btn pm-lbclose', 'Close', close);
    scrim.addEventListener('click', close);
    card.appendChild(img); card.appendChild(cap); card.appendChild(row);
    m.appendChild(scrim); m.appendChild(card); document.body.appendChild(m);
    say(['I love this one! 💕', 'What a memory!', 'Aww!', 'This one makes me smile.'][Math.floor(Math.random() * 4)], 1800);
  }

  // Postcards: the character (in its outfit) in your world, maybe a garden photo, and your words.
  const svgUrl = svg => 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(svg.replace('<svg ', '<svg xmlns="http://www.w3.org/2000/svg" width="480" height="680" '));
  const loadImg = src => new Promise(ok => { if (!src) return ok(null); const i = new Image(); i.onload = () => ok(i); i.onerror = () => ok(null); i.src = src; });
  async function drawPostcard(cv, photoId, text) {
    const W = WORLDS[visiting ? (WORLDS[visiting.t] ? visiting.t : 'galaxy') : worldOf(cur)], w = 1080, h = 1350;
    cv.width = w; cv.height = h;
    const g = cv.getContext('2d');
    const sky = g.createRadialGradient(w / 2, h * 0.42, 40, w / 2, h * 0.5, h * 0.8);
    sky.addColorStop(0, W.sky[0]); sky.addColorStop(0.5, W.sky[1]); sky.addColorStop(1, W.sky[2]);
    g.fillStyle = sky; g.fillRect(0, 0, w, h);
    W.neb.forEach((c, k) => { const x = [0.2, 0.85, 0.5][k] * w, y = [0.25, 0.4, 0.75][k] * h, r = g.createRadialGradient(x, y, 0, x, y, 420); r.addColorStop(0, `rgba(${c},.28)`); r.addColorStop(1, `rgba(${c},0)`); g.fillStyle = r; g.fillRect(0, 0, w, h); });
    STARS.forEach(s => { g.globalAlpha = s.a; g.fillStyle = W.star; g.beginPath(); g.arc(s.x * w, s.y * h * 0.9, s.s * 2.2, 0, 7); g.fill(); });
    g.globalAlpha = 1;
    for (let k = 0; k < 5; k++) { g.strokeStyle = `rgba(${k % 2 ? W.ring2 : W.ring},${0.35 - k * 0.05})`; g.lineWidth = 3; g.beginPath(); g.ellipse(w * 0.62, h * 0.86, 140 + k * 110, 40 + k * 32, 0, 0, 7); g.stroke(); }
    const photo = photoId ? await loadImg(await gardenPic(photoId)) : null;
    if (photo) {
      g.save(); g.translate(w * 0.36, h * 0.33); g.rotate(-0.08);
      const s = Math.min(560 / photo.width, 560 / photo.height), pw = photo.width * s, ph = photo.height * s;
      g.shadowColor = 'rgba(0,0,0,.5)'; g.shadowBlur = 40; g.shadowOffsetY = 18;
      g.fillStyle = '#fffdf6'; g.fillRect(-pw / 2 - 26, -ph / 2 - 26, pw + 52, ph + 120);
      g.shadowColor = 'transparent'; g.drawImage(photo, -pw / 2, -ph / 2, pw, ph);
      g.restore();
    }
    const av = window.pineAvatars ? await loadImg(svgUrl(pineAvatars.svg(avatarId, outfit))) : null;
    if (av) { g.shadowColor = 'rgba(0,0,0,.45)'; g.shadowBlur = 30; g.drawImage(av, photo ? w - 470 : w / 2 - 240, photo ? h - 780 : h * 0.2, 480, 680); g.shadowColor = 'transparent'; }
    // The postmark.
    g.save(); g.translate(w - 150, 150); g.rotate(0.2); g.strokeStyle = 'rgba(255,255,255,.75)'; g.lineWidth = 5;
    g.beginPath(); g.arc(0, 0, 90, 0, 7); g.stroke(); g.beginPath(); g.arc(0, 0, 72, 0, 7); g.stroke();
    g.fillStyle = 'rgba(255,255,255,.85)'; g.font = '700 26px sans-serif'; g.textAlign = 'center';
    g.fillText('JOY SPACE', 0, -8); g.font = '600 22px sans-serif'; g.fillText(new Date().toLocaleDateString(undefined, { month: 'short', day: 'numeric' }), 0, 26);
    g.restore();
    // The words.
    g.textAlign = 'left'; g.fillStyle = '#fff'; g.shadowColor = 'rgba(0,0,0,.6)'; g.shadowBlur = 16;
    g.font = '800 72px sans-serif';
    const words = (text || '').split(/\s+/), lines = []; let line = '';
    for (const wd of words) { const t = line ? line + ' ' + wd : wd; if (g.measureText(t).width > w - 140 && line) { lines.push(line); line = wd; } else line = t; }
    if (line) lines.push(line);
    lines.slice(0, 4).forEach((l, k) => g.fillText(l, 70, h - 90 - (Math.min(4, lines.length) - 1 - k) * 86));
    g.shadowBlur = 0; g.font = '600 28px sans-serif'; g.fillStyle = 'rgba(255,255,255,.7)'; g.fillText('from my Joy Space ✨', 70, h - 36);
  }
  async function postcard(photoId) {
    document.querySelectorAll('.pm-postcard').forEach(e => e.remove());
    if (photoId === undefined && garden.length) photoId = garden[garden.length - 1];
    const m = document.createElement('div'); m.className = 'pm-postcard';
    const scrim = document.createElement('button'); scrim.className = 'pm-stscrim'; scrim.setAttribute('aria-label', 'Close');
    const card = document.createElement('div'); card.className = 'pm-pcsheet';
    const title = document.createElement('b'); title.className = 'pm-sttitle'; title.textContent = 'A postcard from ' + (window.pineAvatars ? pineAvatars.name(avatarId) : 'me');
    const cv = document.createElement('canvas'); cv.className = 'pm-pccanvas';
    const input = document.createElement('input'); input.id = 'pm-pctext'; input.maxLength = 80; input.value = 'Greetings from my Joy Space! 💫'; input.setAttribute('aria-label', 'Postcard words');
    const row = document.createElement('div'); row.className = 'pm-lbrow';
    const btn = (cls, text, fn) => { const b = document.createElement('button'); b.className = cls; b.textContent = text; b.addEventListener('click', fn); row.appendChild(b); return b; };
    let pick = garden.indexOf(photoId);
    const redraw = async () => { await drawPostcard(cv, pick >= 0 ? garden[pick] : null, input.value); window.pineSpace.lastPostcard = cv.toDataURL('image/png'); };
    const close = () => m.remove();
    btn('pm-lbcard-btn primary pm-pcshare', 'Send it', async () => {
      await redraw();
      const url = window.pineSpace.lastPostcard;
      { const nat = window.PineAndroid || window.PineIOS; if (nat && nat.sharePicture) nat.sharePicture(url, 'Joy postcard.png', input.value); }
      window.pineSpace.sentPostcard = url;
      close(); playOn('pm-hello', 1200); say('Postcard on its way! 💌', 2000);
    });
    btn('pm-lbcard-btn pm-pcsave', 'Save', async () => {
      await redraw();
      { const nat = window.PineAndroid || window.PineIOS; if (nat && nat.savePicture) nat.savePicture(window.pineSpace.lastPostcard, 'Joy postcard ' + new Date().toISOString().slice(0, 10) + '.png', '', false); }
      say('Saved to your photos!', 1800);
    });
    if (garden.length) btn('pm-lbcard-btn pm-pcphoto', 'Photo', () => { pick = pick + 1 >= garden.length ? -1 : pick + 1; redraw(); });
    btn('pm-lbcard-btn pm-lbclose', 'Close', close);
    let t = 0; input.addEventListener('input', () => { clearTimeout(t); t = setTimeout(redraw, 250); });
    scrim.addEventListener('click', close);
    card.appendChild(title); card.appendChild(cv); card.appendChild(input); card.appendChild(row);
    m.appendChild(scrim); m.appendChild(card); document.body.appendChild(m);
    await redraw();
  }

  // Visiting: a friend's space travels as a joyspace- link (their name, character, world and app names; no photos).
  function decodeVisit(link) {
    if (!link || !link.startsWith('joyspace-')) return null;
    try {
      const b = atob(link.slice(9).replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((link.length - 9 + 3) % 4));
      const v = JSON.parse(decodeURIComponent(escape(b)));
      return v && v.v === 1 ? v : null;
    } catch (_) { return null; }
  }
  function visitTiles(v) {
    return (v.apps || []).slice(0, 24).map(([label, emo, site, pkg], k) => {
      const b = document.createElement('button'); b.className = 'p-app pm-visit-app'; b.dataset.key = 'visit:' + k;
      const i = document.createElement('i'); i.textContent = String(emo || label[0] || '★').slice(0, 4); i.className = 'pm-emo';
      // Their app's logo: the same app on this phone, else its website's icon.
      if (typeof site === 'string' && /^https?:\/\/[^\s"'<>]{1,200}$/.test(site)) i.dataset.site = site;
      if (typeof pkg === 'string' && /^[A-Za-z0-9_.]{1,100}$/.test(pkg)) i.dataset.icon = pkg;
      const sp = document.createElement('span'); sp.textContent = String(label).slice(0, 24);
      const sub = document.createElement('small'); sub.className = 'pm-sub'; sub.textContent = v.n ? v.n + "'s app" : 'Their app';
      b.appendChild(i); b.appendChild(sp); b.appendChild(sub);
      return b;
    });
  }
  const hostSay = (text, ms) => {
    const b = hostEl && hostEl.querySelector('.pm-say'); if (!b) return;
    b.textContent = text; hostEl.classList.add('pm-saying');
    clearTimeout(hostSay.t); hostSay.t = setTimeout(() => hostEl && hostEl.classList.remove('pm-saying'), ms || 1600);
  };
  // Invite a friend: Home's apps (names and pictures only), the character, the world, a hello.
  function invite(name, msg) {
    let me = name; try { me = me || localStorage.getItem('pm-myname') || ''; } catch (_) {}
    const p = live(), apps = [];
    if (p) p.querySelectorAll('.p-app.pm-st[data-key]').forEach(b => {
      if (+b.dataset.screen !== 0 || apps.length >= 16) return;
      const label = (b.querySelector('span') || {}).textContent || '', i = b.querySelector('i');
      const emo = b.dataset.app && EMOJI[b.dataset.app] ? EMOJI[b.dataset.app] : i && i.classList.contains('pm-emo') ? i.textContent : (label[0] || '★').toUpperCase();
      // The logo travels as where to find it: the app's website and its Android package.
      const site = i && i.dataset.site || '', pkg = i && i.dataset.icon || b.dataset.pkg || '';
      if (label) apps.push(site || pkg ? [label.slice(0, 24), emo, site.slice(0, 200), pkg.slice(0, 100)] : [label.slice(0, 24), emo]);
    });
    const v = { v: 1, n: (me || '').slice(0, 24), a: avatarId, o: outfit, t: worldOf(0), apps, m: (msg || 'Welcome to my Joy Space!').slice(0, 80) };
    const b64 = btoa(unescape(encodeURIComponent(JSON.stringify(v)))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
    const link = 'joyspace-' + b64;
    window.pineSpace.lastInvite = link;
    if (window.pineSpace.act) window.pineSpace.act({ type: 'space_share', link });
    say('Invite ready! Send it to a friend 💌', 2200);
    return link;
  }

  function robot() {
    const r = document.createElement('button');
    r.className = 'pm-sbot';
    r.setAttribute('aria-label', 'Talk to Joy');
    r.dataset.send = JSON.stringify({ type: 'open_joy' });
    r.dataset.avatar = avatarId;
    r.dataset.dress = dressKey;
    r.innerHTML = (window.pineAvatars ? pineAvatars.svg(avatarId, outfit) : '') +
      '<span class="pm-say" aria-live="polite"></span><span class="pm-zzz" aria-hidden="true">z<i>z</i><b>z</b></span><span class="pm-blabel">Tap to talk · 2 taps to type</span>';
    return r;
  }

  // The space page, with the tiles in it: one list per home screen.
  // `glance` is { app: "line under its name" }.
  function build(screens, glance, opts) {
    opts = opts || {};
    const saved = opts.spots || {};
    names = (opts.screens || []).map(i => (i && i.name) || '');
    themes = (opts.screens || []).map(i => (i && i.theme) || '');
    avatarId = window.pineAvatars && pineAvatars.has(opts.avatar) ? opts.avatar : 'atom';
    outfit = opts.outfit || {};
    dressKey = avatarId + JSON.stringify(outfit);
    sky.weather = (glance && glance.weather) || '';
    lastGlance = glance || {};
    const news = opts.news || {};
    const atomWas = atomBusy; atomBusy = +opts.atom || 0;
    lastSaved = saved;
    garden = opts.garden || [];
    // Visiting a friend: their world, their apps (just names), their character in the middle;
    // yours stands beside it.
    const vis = decodeVisit(opts.visit);
    if (!!vis !== !!visiting) { botAt.x = vis ? 1.45 : 0; botAt.z = vis ? 0.55 : 0; if (vis) cur = 0; }
    visiting = vis;
    if (vis) {
      screens = [visitTiles(vis)];
      names = [vis.n ? vis.n + "'s space" : "A friend's space"];
      themes = [WORLDS[vis.t] ? vis.t : 'galaxy'];
      for (const k in saved) delete saved[k];
    }
    const tiles = [].concat(...screens);
    if (goTarget !== null) { cur = goTarget; goTarget = null; }
    const page = document.createElement('div'); page.className = 'pm-page pm-spacepage';
    const cv = document.createElement('canvas'); cv.className = 'pm-sfloor';
    const neb = document.createElement('div'); neb.className = 'pm-snebula';
    const tint = document.createElement('div'); tint.className = 'pm-skytint';
    const wcv = document.createElement('canvas'); wcv.className = 'pm-sweather';
    const flash = document.createElement('div'); flash.className = 'pm-flash';
    page.appendChild(neb); page.appendChild(tint); page.appendChild(cv); page.appendChild(wcv); page.appendChild(flash);
    if (!botEl || botEl.dataset.avatar !== avatarId) { botAt.x = 0; botAt.z = 0; walking = false; botEl = robot(); }
    else if (botEl.dataset.dress !== dressKey) redress();
    const bot = botEl; page.appendChild(bot);
    let host = null;
    if (vis) {
      const key = (vis.a || 'atom') + JSON.stringify(vis.o || {});
      if (!hostEl || hostEl.dataset.dress !== key) {
        hostEl = document.createElement('button'); hostEl.className = 'pm-sbot pm-host'; hostEl.dataset.dress = key;
        hostEl.setAttribute('aria-label', names[0]);
        hostEl.innerHTML = (window.pineAvatars ? pineAvatars.svg(pineAvatars.has(vis.a) ? vis.a : 'atom', vis.o || {}) : '') + '<span class="pm-say" aria-live="polite"></span><span class="pm-blabel"></span>';
      }
      host = hostEl; host.querySelector('.pm-blabel').textContent = vis.n || 'Your friend';
      page.appendChild(host);
    } else hostEl = null;
    // The Memory Garden: photos floating around Home in little frames.
    const photos = vis ? [] : garden.slice(-24).map((id, k, all) => {
      const b = document.createElement('button'); b.className = 'pm-photo'; b.dataset.id = id;
      b.style.setProperty('--tilt', ((k * 37) % 15 - 7) + 'deg'); b.style.setProperty('--bob', (k * 0.37 % 2.2).toFixed(2) + 's');
      b.setAttribute('aria-label', 'A photo in your Memory Garden');
      const f = document.createElement('i'), img = document.createElement('img'); img.alt = '';
      f.appendChild(img); b.appendChild(f);
      gardenPic(id).then(u => { if (u) img.src = u; });
      page.appendChild(b);
      const a = (k / Math.max(1, all.length)) * Math.PI * 2 + 0.4;
      return { el: b, a, y: 1.7 + (k % 3) * 0.35 };
    });
    const kinds = new Set();
    tiles.forEach(b => {
      kinds.add(dress(b, glance)); page.appendChild(b);
      // Apps with news glow, with how many on a badge.
      const n = news[b.dataset.key] || 0;
      b.classList.toggle('pm-news', n > 0);
      if (n > 0) { const badge = document.createElement('b'); badge.className = 'pm-badge'; badge.textContent = n > 9 ? '9+' : n; b.appendChild(badge); }
    });
    // ATOM working on the PC: a planet in the sky, with a line of light from the character to it.
    let pc = null, pcLine = null;
    if (atomBusy > 0 && !vis) {
      pc = document.createElement('button'); pc.className = 'pm-pc'; pc.setAttribute('aria-label', 'Your PC');
      pc.innerHTML = '<i><svg viewBox="0 0 40 40" aria-hidden="true"><circle cx="20" cy="20" r="17" fill="url(#pm-pcg)"/><defs><radialGradient id="pm-pcg" cx="35%" cy="30%"><stop offset="0" stop-color="#9ff7e8"/><stop offset=".6" stop-color="#2e8fd8"/><stop offset="1" stop-color="#17306b"/></radialGradient></defs>' +
        '<rect x="11" y="13" width="18" height="12" rx="2" fill="#0d1838" stroke="#bff8ef" stroke-width="1.6"/><path d="M16 29h8M20 25v4" stroke="#bff8ef" stroke-width="1.6" stroke-linecap="round"/><path d="M14 19h3l1.5-3 2.5 6 1.5-3H26" stroke="#2ee3c7" stroke-width="1.4" fill="none"/></svg></i>' +
        `<span>Working on your PC${atomBusy > 1 ? ' · ' + atomBusy + ' jobs' : ''}</span>`;
      pc.addEventListener('click', e => { e.stopPropagation(); say(atomBusy > 1 ? `I'm busy on ${atomBusy} jobs on your PC.` : "I'm working on it on your PC!", 2200); });
      pcLine = document.createElementNS('http://www.w3.org/2000/svg', 'svg'); pcLine.setAttribute('class', 'pm-pcline');
      pcLine.innerHTML = '<path class="pm-pcl1"/><path class="pm-pcl2"/>';
      page.appendChild(pcLine); page.appendChild(pc);
      if (!atomWas) setTimeout(() => { if (!walking) say('Doing that on your PC!', 2000); }, 600);
    }
    // A focus bubble: the space goes calm, news waits.
    const focusing = Date.now() < focusUntil;
    page.classList.toggle('pm-focus', focusing);
    focusBadge(focusing);
    const hint = document.createElement('p'); hint.className = 'pm-shint'; hint.hidden = hinted;
    hint.textContent = 'Drag to look · pinch to zoom · hold an app to move it';
    page.appendChild(hint);
    const where = spots(screens, saved);
    tiles.forEach((b, n) => { b.dataset.screen = where[n].screen; });
    if (opts.cue && opts.cue.tidy && opts.cue.seq > played) glideUntil = Date.now() + 900;
    // Gliding: each tile starts where it was drawn last time, and slides to its new place.
    if (Date.now() < glideUntil) {
      page.classList.add('pm-glide');
      tiles.forEach(b => { const o = prevPos.get(b.dataset.key); if (o) b.style.transform = o; });
      setTimeout(() => page.classList.remove('pm-glide'), Math.max(0, glideUntil - Date.now()) + 50);
    }
    cur = Math.max(0, Math.min(cur, screens.length - 1));

    // Portals: a door to each of the other home screens, standing at the edge of this one.
    const doors = screens.map((list, n) => {
      const d = document.createElement('button');
      d.className = 'pm-door pm-door-' + (n % 3);
      d.dataset.screen = n;
      const DW = WORLDS[worldOf(n)];
      if (worldOf(n) !== 'galaxy' || n > 0) { d.style.setProperty('--door', DW.door[0]); d.style.setProperty('--door2', DW.door[1]); }
      d.dataset.world = worldOf(n);
      d.setAttribute('aria-label', 'Go to ' + screenName(n));
      const frame = document.createElement('span'); frame.className = 'pm-door-frame'; frame.appendChild(document.createElement('i'));
      const b = document.createElement('b'); b.textContent = screenName(n);
      const sm = document.createElement('small'); sm.textContent = (list.length === 1 ? '1 app' : list.length + ' apps') + ' ›';
      d.appendChild(frame); d.appendChild(b); d.appendChild(sm);
      page.appendChild(d);
      return d;
    });
    let reach = 2, doorAt = [];
    function layout() {
      // The camera fits the rings this many apps fill, not the farthest app: an app put far out is
      // kept on the screen by tidyUp, and dropping one there doesn't shrink everything.
      const mine = where.filter(p => p.screen === cur).length;
      let room = 0; const R = RINGS.find(q => (room += q.n) >= mine) || RINGS[RINGS.length - 1];
      reach = R.r;
      const others = doors.map((_, n) => n).filter(n => n !== cur);
      doorAt = [];
      others.forEach((n, k) => {
        const a = Math.PI + (k - (others.length - 1) / 2) * 0.75, r = reach + 1.1;
        doorAt[n] = { x: Math.sin(a) * r, y: 0, z: Math.cos(a) * r };
      });
      tiles.forEach((b, n) => b.classList.toggle('pm-elsewhere', where[n].screen !== cur));
      photos.forEach(p => p.el.classList.toggle('pm-elsewhere', cur !== 0));
      doors.forEach((d, n) => d.classList.toggle('pm-elsewhere', n === cur));
      document.querySelectorAll('.pm-stab[data-tab=space]').forEach(t => { t.textContent = screenName(cur); });
    }
    layout();

    // The open part of the page: under the top bar (and its cards, when there's room), over the ask bar.
    let area = null, areaAt = 0;
    function openArea(w, h) {
      if (area && area.w === w && area.h === h && performance.now() - areaAt < 500) return area;
      areaAt = performance.now();
      const scr = page.closest('.p-screen'), top = page.getBoundingClientRect().top;
      const rect = sel => { const e = scr && scr.querySelector(':scope > ' + sel); const q = e && e.getBoundingClientRect(); return q && q.height ? q : null; };
      const head = rect('.pm-shead'), ask = rect('.p-ask-row');
      let t = head ? head.bottom - top + 4 : 128;
      const b = (ask ? ask.top - top : h - 170) - 8 - (hint.hidden ? 0 : hint.offsetHeight + 6);
      for (const sel of ['.p-notes', '.pm-morenotes']) { const q = rect(sel); if (q && b - (q.bottom - top) > 330) t = Math.max(t, q.bottom - top + 6); }
      if (vis) { const ban = page.querySelector('.pm-visitbar'); if (ban) t = Math.max(t, ban.offsetTop + ban.offsetHeight + 6); }
      area = { l: 5, r: w - 5, t, b, w, h };
      return area;
    }
    // The size of each name, measured (phones with large text have larger names); again when the font arrives.
    let sizes = new Map();
    const sizeOf = e => {
      if (!e) return { w: 0, h: 0 };
      let q = sizes.get(e);
      if (!q) { q = { w: e.offsetWidth, h: e.offsetHeight }; if (q.w) sizes.set(e, q); }
      return q;
    };
    if (document.fonts && document.fonts.ready) document.fonts.ready.then(() => { sizes = new Map(); if (page.isConnected) later(); });
    // A name keeps its size however far away its app is: undo the scale, and move what is under it to fit.
    const steady = (el, s, name) => {
      const k = 1 / s, v = k.toFixed(3);
      if (el._ls !== v) { el._ls = v; el.style.setProperty('--ls', v); el.style.setProperty('--ld', (sizeOf(name).h * (k - 1)).toFixed(1) + 'px'); }
    };
    // How much smaller the icons are when a screen is full (0: full size; 5: in rows). It only goes up, so
    // turning the space doesn't make them grow and shrink; zooming or another screen starts over.
    let tight = 0, tightFor = '';
    let easing = 0, easedAt = 0;

    function place() {
      const w = page.clientWidth, h = page.clientHeight;
      if (!w || !h) return;
      const P = camera(w, h, reach + (doors.length > 1 ? 1.1 : 0));
      lastP = P;
      const wk = worldOf(cur), W = WORLDS[wk];
      if (page.dataset.world !== wk) {
        page.dataset.world = wk;
        const scr = page.closest('.p-screen');
        if (scr) { scr.dataset.world = wk; scr.style.setProperty('--pm-sky1', W.sky[0]); scr.style.setProperty('--pm-sky2', W.sky[1]); scr.style.setProperty('--pm-sky3', W.sky[2]); }
        neb.style.setProperty('--pm-n1', W.neb[0]); neb.style.setProperty('--pm-n2', W.neb[1]); neb.style.setProperty('--pm-n3', W.neb[2]);
      }
      const hr = hourNow(), ph = phase(hr);
      if (page.dataset.sky !== ph) page.dataset.sky = ph;
      floor(cv, P, W, hr);
      const A = openArea(w, h), items = [];
      const a = P({ x: botAt.x, y: 0.05, z: botAt.z });
      const botSize = q => Math.max(0.72, Math.min(1.8, q.s * 1.05 * Math.sqrt(cam.zoom)));
      const bs = botSize(a), blabel = bot.querySelector('.pm-ftime') || bot.querySelector('.pm-blabel');
      bot.style.transform = `translate3d(${a.x}px,${a.y}px,0) translate(-50%,-90%) scale(${bs})`;
      steady(bot, bs, blabel);
      // The character's room: its body, the words under it, and a line of speech over its head.
      // While it walks, its room in the middle is kept for when it comes back.
      const roomFor = (el, spot, label) => {
        const q = P(spot), k = botSize(q), H = el.offsetHeight, lb = sizeOf(label);
        const foot = q.y + H * 0.1, top = foot - H * k, under = foot - lb.h * k;
        const box = (hw, t, b) => items.push({ m: 0, x: q.x, y: q.y, l: hw, r: hw, t: q.y - t, b: b - q.y });
        box(42 * k, top, under); box(lb.w / 2, under - 2, under + lb.h); box(82, top - 24, top + 6);
      };
      if (host) roomFor(host, { x: 0, y: 0.05, z: 0 }, host.querySelector('.pm-blabel'));
      roomFor(bot, vis ? { x: 1.45, y: 0.05, z: 0.55 } : { x: 0, y: 0.05, z: 0 }, blabel);
      if (pc) items.push({ m: 0, x: w - 12, y: 138, l: pc.offsetWidth, r: 12, t: 0, b: pc.offsetHeight });
      if (page.classList.contains('pm-focus')) { page.style.setProperty('--bx', a.x.toFixed(0) + 'px'); page.style.setProperty('--by', (a.y - 50 * bs).toFixed(0) + 'px'); }
      bot.style.zIndex = walking ? Math.round(1000 - a.depth * 100) + 1 : 1500;
      if (pc && pcLine) {
        const px = w - 36, py = 162, hx = a.x, hy = a.y - 90 * bs;
        pc.style.transform = `translate(${w - 12}px,${py - 24}px) translate(-100%,0)`;
        const d = `M${hx.toFixed(1)} ${hy.toFixed(1)} Q${((hx + px) / 2 + 30).toFixed(1)} ${(Math.min(hy, py) - 60).toFixed(1)} ${px} ${py}`;
        pcLine.querySelectorAll('path').forEach(p => p.setAttribute('d', d));
      }
      if (host) {
        const q = P({ x: 0, y: 0.05, z: 0 }), hs = botSize(q);
        host.style.transform = `translate3d(${q.x}px,${q.y}px,0) translate(-50%,-90%) scale(${hs})`;
        steady(host, hs, host.querySelector('.pm-blabel'));
        host.style.zIndex = Math.round(1000 - q.depth * 100) + 2;
      }
      // Where the camera puts the doors and apps, and the room each takes with its name.
      const shown = [];
      const tFor = cur + ':' + Math.round(cam.zoom * 4) + ':' + tiles.length + ':' + w + 'x' + h;
      if (tightFor !== tFor) { tightFor = tFor; tight = 0; }
      doors.forEach((d, n) => {
        if (n === cur || !doorAt[n]) return;
        const q = P(doorAt[n]);
        if (q.depth < 0.8) { d.style.visibility = 'hidden'; return; }
        d.style.visibility = '';
        shown.push({ el: d, door: true, key: 'door:' + n, q, m: 3, x: q.x, y: q.y });
      });
      tiles.forEach((b, n) => {
        if (where[n].screen !== cur || (lift && lift.n === n)) return;
        const q = P(where[n]);
        if (q.depth < 0.8) { b.style.visibility = 'hidden'; return; }
        b.style.visibility = '';
        // Apps the owner placed give way less than the ones the space placed.
        shown.push({ el: b, key: b.dataset.key || 'tile:' + n, q, m: b.dataset.key && b.dataset.key === dropped ? 60 : saved[b.dataset.key] ? 3 : 1, x: q.x, y: q.y });
      });
      const measure = i => {
        const near = i.q.s * Math.sqrt(cam.zoom), small = [1, 1, 0.9, 0.82, 0.75, 0.9][tight];
        if (i.door) {
          i.s = Math.max(0.6, Math.min(1.5, near)) * small;
          const nm = sizeOf(i.el.querySelector('b')), sm = sizeOf(i.el.querySelector('small')), H = 66 + 2 + nm.h + 2 + sm.h;
          i.l = i.r = Math.max(26 * i.s, nm.w / 2, sm.w / 2);
          i.t = 0.88 * H * i.s; i.b = 68 * i.s + nm.h + 2 * i.s + sm.h - i.t;
          return;
        }
        i.s = Math.max(0.72, Math.min(1.6, near)) * small;
        i.far = near < 0.8 || tight > 0;   // far away, or a full screen: just the name, so it doesn't crowd
        const sub = i.el.querySelector('.pm-sub');
        if (i.el.classList.contains('pm-far') !== i.far) { i.el.classList.toggle('pm-far', i.far); if (sub) sizes.delete(sub); }
        const nm = sizeOf(i.el.querySelector('span')), sm = i.far ? { w: 0, h: 0 } : sizeOf(sub), H = i.el.offsetHeight;
        const ic = i.el.querySelector('i'), ih = ic ? ic.offsetHeight : 56;
        i.l = i.r = Math.max(30 * i.s, nm.w / 2, sm.w / 2);
        i.t = (H / 2 + 6) * i.s; i.b = (ih + 3) * i.s + nm.h + sm.h - H / 2 * i.s;
      };
      shown.forEach(measure);
      while (!tidyUp(items.concat(shown), A, tight === 5) && tight < 5) { tight++; shown.forEach(measure); }
      // Things ease over to where there's room; the first time, and in a tidy, they are just there.
      const gliding = page.classList.contains('pm-glide');
      let settling = false;
      // By the clock, not by the frame, so a slow phone settles as fast as a quick one.
      const t1 = performance.now(), part = 1 - Math.exp(-Math.max(8, Math.min(200, t1 - easedAt)) / 40); easedAt = t1;
      shown.forEach(i => {
        const was = nudge.get(i.key), at = { x: i.dx, y: i.dy };
        if (was && was.screen === cur && !gliding) {
          at.x = was.x + (i.dx - was.x) * part; at.y = was.y + (i.dy - was.y) * part;
          if (Math.hypot(i.dx - at.x, i.dy - at.y) < 0.5) { at.x = i.dx; at.y = i.dy; } else settling = true;
        }
        at.screen = cur; nudge.set(i.key, at);
        const x = i.x + at.x, y = i.y + at.y, el = i.el;
        i.el._at = { x, y };
        steady(el, i.s, el.querySelector(i.door ? 'b' : 'span'));
        el.style.transform = `translate3d(${x}px,${y}px,0) translate(-50%,${i.door ? -88 : -50}%) scale(${i.s})`;
        el.style.zIndex = Math.round(1000 - i.q.depth * 100);
        if (i.door) return;
        if (el.dataset.key) prevPos.set(el.dataset.key, el.style.transform);
        el.style.opacity = Math.max(0.88, Math.min(1, 1.9 * i.q.s - 0.4)).toFixed(2);
      });
      // Garden photos fill in behind: apps and their names stay on top.
      if (cur === 0) photos.forEach(p => {
        const r = Math.max(1.6, reach * 0.62), q = P({ x: Math.sin(p.a) * r, y: p.y, z: Math.cos(p.a) * r });
        if (q.depth < 0.8) { p.el.style.visibility = 'hidden'; return; }
        p.el.style.visibility = '';
        const sc = Math.max(0.35, Math.min(1.3, q.s * Math.sqrt(cam.zoom)));
        p.el.style.transform = `translate3d(${q.x}px,${q.y}px,0) translate(-50%,-50%) scale(${sc})`;
        p.el.style.zIndex = Math.max(1, Math.round(300 - q.depth * 20));
      });
      cancelAnimationFrame(easing);
      if (settling) easing = requestAnimationFrame(() => { if (page.isConnected) place(); });
    }
    let frame = 0, lastP = null, lift = null;
    const later = () => { if (!frame) frame = requestAnimationFrame(() => { frame = 0; place(); }); };

    // Drag to look, pinch to zoom; a drag never opens what it started on.
    const fingers = new Map();
    let moved = false, pinch = null, spin = 0, last = 0, coast = 0;
    let holdT = 0, rub = null, held = null;
    const unhold = () => { clearTimeout(holdT); holdT = 0; held = null; };
    page.addEventListener('pointerdown', e => {
      // The first finger down: no other is (a lift lost in a redraw must not leave a ghost finger).
      if (e.isPrimary) fingers.clear();
      fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (fingers.size === 1) { moved = false; spin = 0; cancelAnimationFrame(coast); clearTimeout(faceLater); }
      if (fingers.size === 2) { unhold(); const [p, q] = [...fingers.values()]; pinch = { d: Math.hypot(p.x - q.x, p.y - q.y), zoom: cam.zoom }; }
      // Press and hold the character: the studio (avatar, world, name).
      if (visiting && e.target.closest && e.target.closest('.pm-host, .pm-visit-app')) return;
      if (fingers.size === 1 && e.target.closest && e.target.closest('.pm-sbot')) {
        rub = { id: e.pointerId, x: e.clientX, y: e.clientY, dist: 0, turns: 0, dir: 0 };
        held = { bot: true, t: performance.now() };
        holdT = setTimeout(() => { holdT = 0; held = null; if (fingers.size === 1 && !moved && !visiting) { moved = true; studio(); } }, 550);
        return;
      }
      // Press and hold an app: it lifts up and follows the finger.
      const b = fingers.size === 1 && !going && e.target.closest && e.target.closest('.pm-st');
      const n = b ? tiles.indexOf(b) : -1;
      if (n >= 0 && !visiting && !document.querySelector('.pm-picking')) {
        const x0 = e.clientX, y0 = e.clientY, id = e.pointerId;
        held = { n, id, x0, y0, t: performance.now() };
        holdT = setTimeout(() => { holdT = 0; held = null; if (fingers.size === 1 && !moved) pickUp(n, id, x0, y0); }, 550);
      }
    });
    function pickUp(n, id, x, y) {
      const b = tiles[n], r = page.getBoundingClientRect();
      lift = { n, id, x, y, x0: x, y0: y, far: false, door: null, ox: r.left, oy: r.top, edge: 0 };
      moved = true; cancelAnimationFrame(coast);
      b.classList.add('pm-lifted'); page.classList.add('pm-lifting');
      try { page.setPointerCapture(id); } catch (_) {}
      try { navigator.vibrate && navigator.vibrate(18); } catch (_) {}
      hint.hidden = false; hint.textContent = 'Drop it anywhere, or on a door to move it to that screen';
      follow();
    }
    function follow() {
      if (!lift) return;
      const b = tiles[lift.n];
      b.style.transform = `translate3d(${lift.x - lift.ox}px,${lift.y - lift.oy}px,0) translate(-50%,-50%) scale(1.3)`;
      b.style.zIndex = 3000; b.style.opacity = 1; b.style.visibility = '';
      lift.door = null;
      doors.forEach((d, k) => {
        const hot = !d.classList.contains('pm-elsewhere') && d.style.visibility !== 'hidden' && (() => { const q = d.getBoundingClientRect(); return lift.x > q.left - 24 && lift.x < q.right + 24 && lift.y > q.top - 24 && lift.y < q.bottom + 24; })();
        d.classList.toggle('pm-door-hot', hot);
        if (hot) lift.door = k;
      });
      // Over the character (it catches the app), or over another app (they make a group).
      lift.bot = false; lift.on = null;
      if (lift.door === null && lift.far) {
        const br = bot.querySelector('svg').getBoundingClientRect();
        if (lift.x > br.left - 8 && lift.x < br.right + 8 && lift.y > br.top - 8 && lift.y < br.bottom + 8) lift.bot = true;
        else if (!(b.dataset.key || '').startsWith('group:')) {
          let bd = 34;
          tiles.forEach((o, m) => {
            if (m === lift.n || where[m].screen !== cur || o.style.visibility === 'hidden') return;
            const ic = o.querySelector('i') || o, r = ic.getBoundingClientRect(), d = Math.hypot(lift.x - (r.left + r.width / 2), lift.y - (r.top + r.height / 2));
            if (d < bd) { bd = d; lift.on = m; }
          });
        }
      }
      bot.classList.toggle('pm-catch', lift.bot);
      tiles.forEach((o, m) => o.classList.toggle('pm-drop-on', m === lift.on));
    }
    // Near the left or right edge, the space turns so the app can go round the back.
    function edgeTurn() {
      if (!lift || !lift.far) return;
      // Only after the finger rests at the edge a moment, so passing by doesn't turn the space.
      const w = window.innerWidth, side = lift.x < 22 ? 1 : lift.x > w - 22 ? -1 : 0;
      if (!side) lift.edgeAt = 0; else if (!lift.edgeAt) lift.edgeAt = performance.now();
      if (side && performance.now() - lift.edgeAt > 300) { cam.yaw -= side * 0.03; place(); follow(); }
      lift.edge = requestAnimationFrame(edgeTurn);
    }
    function putDown() {
      const L = lift; lift = null;
      cancelAnimationFrame(L.edge);
      const b = tiles[L.n];
      b.classList.remove('pm-lifted'); page.classList.remove('pm-lifting');
      doors.forEach(d => d.classList.remove('pm-door-hot'));
      hint.hidden = true; hint.textContent = 'Drag to look · pinch to zoom · hold an app to move it';
      const label = b.querySelector('span'), key = b.dataset.key, act = window.pineSpace.act;
      bot.classList.remove('pm-catch'); tiles.forEach(o => o.classList.remove('pm-drop-on'));
      if (!L.far) { place(); if (act) act({ type: 'tile_menu', key, name: label ? label.textContent : '' }); return; }
      // Flicked toward the character: it catches it too.
      if (!L.bot && L.door === null && L.on === null) {
        const sp = Math.hypot(L.vx || 0, L.vy || 0), br = bot.getBoundingClientRect();
        const tx = br.left + br.width / 2 - L.x, ty = br.top + br.height / 2 - L.y;
        if (sp > 0.9 && ((L.vx || 0) * tx + (L.vy || 0) * ty) / (sp * Math.hypot(tx, ty) || 1) > 0.82) L.bot = true;
      }
      if (L.bot) { place(); catchApp(key, label ? label.textContent : ''); return; }
      if (L.on !== null) {
        place(); playOn('pm-hello', 900);
        if (act) act({ type: 'home_join', key, onto: tiles[L.on].dataset.key });
        return;
      }
      if (L.door !== null && L.door !== cur) {
        b.classList.add('pm-elsewhere'); place();
        if (act) act({ type: 'home_move', key, to: L.door - where[L.n].screen });
        return;
      }
      const g = lastP && lastP.back(L.x - L.ox, L.y - L.oy, 0.4);
      if (g) {
        // It stays there; apps it lands on make room (tidyUp).
        const r = Math.max(1.15, Math.min(6.2, Math.hypot(g.x, g.z))), a = Math.atan2(g.x, g.z);
        const x = Math.sin(a) * r, z = Math.cos(a) * r;
        where[L.n] = Object.assign({}, where[L.n], { x, z, a: Math.atan2(x, z) });
        dropped = key; nudge.delete(key);
        layout();
      }
      place();
      // Every app on this screen keeps its place from now on, so nothing else jumps around.
      const keep = {};
      tiles.forEach((o, m) => { if (where[m].screen === cur && o.dataset.key) keep[o.dataset.key] = [+where[m].x.toFixed(2), +where[m].z.toFixed(2)]; });
      if (act) act({ type: 'home_spots', spots: keep });
    }
    page.addEventListener('pointermove', e => {
      const f = fingers.get(e.pointerId);
      if (!f) return;
      if (lift && e.pointerId === lift.id) {
        const now = performance.now(), dt = Math.max(1, now - (lift.t || now - 16));
        lift.vx = (e.clientX - lift.x) / dt; lift.vy = (e.clientY - lift.y) / dt; lift.t = now;
        lift.x = e.clientX; lift.y = e.clientY;
        if (!lift.far && Math.hypot(lift.x - lift.x0, lift.y - lift.y0) > 12) { lift.far = true; lift.edge = requestAnimationFrame(edgeTurn); }
        follow(); return;
      }
      if (lift) return;
      // Rubbing the character: it giggles (and the space doesn't turn).
      if (rub && e.pointerId === rub.id && fingers.size === 1) {
        const dx = e.clientX - rub.x, dy = e.clientY - rub.y, d = Math.hypot(dx, dy);
        if (d < 3) return;
        if (holdT && d >= 10) unhold();
        rub.dist += d; rub.x = e.clientX; rub.y = e.clientY;
        const dir = Math.abs(dx) > Math.abs(dy) ? Math.sign(dx) * 2 : Math.sign(dy);
        if (rub.dir && dir !== rub.dir) rub.turns++;
        rub.dir = dir;
        if (rub.dist > 30) moved = true;
        if (rub.dist > 140 && rub.turns >= 2) { rub.dist = 0; rub.turns = 0; giggle(); }
        return;
      }
      if (holdT && Math.hypot(e.clientX - f.x, e.clientY - f.y) >= 10) unhold();
      const dx = e.clientX - f.x, dy = e.clientY - f.y;
      if (pinch && fingers.size >= 2) {
        f.x = e.clientX; f.y = e.clientY;
        const [p, q] = [...fingers.values()];
        cam.zoom = Math.max(0.6, Math.min(2.2, pinch.zoom * Math.hypot(p.x - q.x, p.y - q.y) / Math.max(1, pinch.d)));
        moved = true; later(); return;
      }
      if (!moved && Math.hypot(dx, dy) < 10) return;
      if (!moved) { moved = true; if (!hinted) { hinted = true; hint.hidden = true; } }
      f.x = e.clientX; f.y = e.clientY;
      const now = performance.now();
      spin = Math.max(-0.06, Math.min(0.06, (dx * 0.0065) / Math.max(8, now - last) * 16)); last = now;
      cam.yaw -= dx * 0.0065;
      cam.tilt = Math.max(-1.6, Math.min(1.2, cam.tilt + dy * 0.006));
      later();
    });
    const up = e => {
      // A busy phone can run the lift before the hold's timer: held long enough still counts as a hold.
      if (holdT && held && !moved && performance.now() - held.t >= 500) {
        const h = held; unhold();
        if (h.bot) { if (!visiting) { moved = true; fingers.delete(e.pointerId); rub = null; studio(); return; } }
        else if (h.id === e.pointerId) pickUp(h.n, h.id, h.x0, h.y0);
      }
      fingers.delete(e.pointerId);
      if (rub && rub.id === e.pointerId) { rub = null; if (moved) { unhold(); return; } }
      unhold();
      if (lift && e.pointerId === lift.id) { if (e.clientX || e.clientY) { lift.x = e.clientX; lift.y = e.clientY; } follow(); putDown(); return; }
      // A tap on a door steps through on the lift of the finger (the click can get lost when the screen redraws).
      const door = e.type === 'pointerup' && !moved && !fingers.size && e.target.closest && e.target.closest('.pm-door');
      if (door) { page._go(+door.dataset.screen); }
      if (fingers.size < 2) pinch = null;
      if (fingers.size || !moved) return;
      // Let go while moving: the space keeps turning a little.
      const glide = () => { spin *= 0.92; cam.yaw -= spin; place(); if (Math.abs(spin) > 0.0005) coast = requestAnimationFrame(glide); };
      if (Math.abs(spin) > 0.002) coast = requestAnimationFrame(glide);
    };
    ['pointerup', 'pointercancel'].forEach(n => page.addEventListener(n, up));
    page.addEventListener('click', e => { if (moved) { moved = false; e.stopPropagation(); e.preventDefault(); } }, true);
    // A garden photo: see it big. A friend's app or character: they say something.
    page.addEventListener('click', e => {
      if (e.defaultPrevented || !e.target.closest) return;
      const ph = e.target.closest('.pm-photo'), h = e.target.closest('.pm-host'), va = e.target.closest('.pm-visit-app');
      if (!ph && !h && !va) return;
      e.stopPropagation(); e.preventDefault();
      if (ph) return lightbox(ph.dataset.id);
      const name = (visiting && visiting.n) || 'my friend';
      if (h) { hostSay(['Welcome to my space!', 'So glad you came!', 'Like my world?', 'Come back anytime!'][Math.floor(Math.random() * 4)], 1800); hostEl && (hostEl.classList.remove('pm-hello'), void hostEl.offsetWidth, hostEl.classList.add('pm-hello')); return; }
      const label = (va.querySelector('span') || {}).textContent || 'that';
      hostSay(`That's my ${label}!`, 1600);
    }, true);
    // Tap the character to talk to Joy; tap twice quickly and it dances.
    page.addEventListener('click', e => {
      if (e.defaultPrevented || !(e.target.closest && e.target.closest('.pm-sbot')) || e.target.closest('.pm-ftime em')) return;
      e.stopPropagation(); e.preventDefault();
      // One tap: talk to it by voice, right here. Two taps: Joy's box, to type or talk.
      if (tapT) { clearTimeout(tapT); tapT = 0; if (window.pineSpace.act) window.pineSpace.act({ type: 'open_joy' }); return; }
      tapT = setTimeout(() => { tapT = 0; if (window.pineVoice && pineVoice.talk) pineVoice.talk(); else if (window.pineSpace.act) window.pineSpace.act({ type: 'open_joy' }); }, 260);
    }, true);
    page.addEventListener('wheel', e => { cam.zoom = Math.max(0.6, Math.min(2.2, cam.zoom * (e.deltaY < 0 ? 1.08 : 0.93))); later(); e.preventDefault(); }, { passive: false });
    if (window.ResizeObserver) new ResizeObserver(later).observe(page);
    page._place = place;
    page._later = later;
    // Turn the space so this tile is in front (an app just added or moved shows where it went).
    // Step through a door: rush toward it, and come out in the other screen's space.
    let going = false, goAnim = 0, faceLater = 0;
    page._go = n => {
      if (n === cur || n < 0 || n >= doors.length || going) return;
      going = true; goTarget = n; cancelAnimationFrame(coast); cancelAnimationFrame(goAnim);
      const z0 = cam.zoom, t0 = performance.now();
      page.classList.add('pm-going');
      const out = now => {
        if (!page.isConnected) return;
        const t = Math.min(1, (now - t0) / 220);
        cam.zoom = z0 * (1 + t * 1.2); place();
        if (t < 1) { goAnim = requestAnimationFrame(out); return; }
        cur = n; goTarget = null; layout(); cam.yaw = 0; cam.tilt = 0;
        const t1 = performance.now();
        const back = now2 => {
          const u = Math.min(1, (now2 - t1) / 320), e = 1 - Math.pow(1 - u, 3);
          cam.zoom = 0.7 + (1.2 - 0.7) * e; place();
          if (u < 1) goAnim = requestAnimationFrame(back); else { going = false; page.classList.remove('pm-going'); }
        };
        page.classList.remove('pm-going');
        goAnim = requestAnimationFrame(back);
      };
      goAnim = requestAnimationFrame(out);
    };
    page.addEventListener('click', e => {
      const d = e.target.closest && e.target.closest('.pm-door');
      if (!d || moved) return;
      e.stopPropagation();
      page._go(+d.dataset.screen);
    });
    page._face = key => {
      if (!page.isConnected && page.parentNode === null && document.querySelector('.pm-spacepage') && document.querySelector('.pm-spacepage') !== page) return false;
      clearTimeout(faceLater);
      if (lift) return false;
      if (going) { faceLater = setTimeout(() => page._face(key), 120); return tiles.some(b => b.dataset.key === key); }
      const n = tiles.findIndex(b => b.dataset.key === key);
      if (n < 0) return false;
      cancelAnimationFrame(coast);
      if (where[n].screen !== cur) { cur = where[n].screen; layout(); }
      const from = cam.yaw, full = Math.PI * 2;
      let to = where[n].a; to = from + ((((to - from) % full) + full * 1.5) % full - full / 2);
      const t0 = performance.now();
      const step = now => { const t = Math.min(1, (now - t0) / 320), e = 1 - Math.pow(1 - t, 3); cam.yaw = from + (to - from) * e; cam.tilt = cam.tilt * (1 - e); place(); if (t < 1) coast = requestAnimationFrame(step); };
      coast = requestAnimationFrame(step);
      return true;
    };
    // The character comes alive: says things, walks to apps, waves, looks at your finger, dozes at night.
    // Where an app is on the floor, as it is drawn (it may have moved over to make room).
    page._spot = key => {
      const n = tiles.findIndex(b => b.dataset.key === key);
      if (n < 0) return null;
      const at = where[n].screen === cur && tiles[n]._at, g = at && lastP && lastP.back(at.x, at.y, where[n].y);
      return g || where[n];
    };
    page._lens = () => lastP;
    page._hello = text => {
      greeted = true;
      bot.classList.remove('pm-doze'); bot.classList.add('pm-hello');
      say(text || greeting(), 1800);
      setTimeout(() => bot.classList.remove('pm-hello'), 1900);
    };
    // A new place for `key`, right next to `other`, on other's screen; every app there keeps its place.
    page._near = (key, other) => {
      if (!page.isConnected) return;
      const n = tiles.findIndex(b => b.dataset.key === key), m = tiles.findIndex(b => b.dataset.key === other);
      if (n < 0 || m < 0 || where[n].screen !== where[m].screen) return;
      const o = where[m], ro = Math.hypot(o.x, o.z) || 1;
      const cands = [];
      for (const dr of [0, 0.9, -0.9]) for (const da of [0.95, -0.95, 1.6, -1.6]) {
        const r = Math.max(1.2, ro + dr), a = Math.atan2(o.x, o.z) + (dr ? 0 : da / r);
        cands.push({ x: Math.sin(a) * r, z: Math.cos(a) * r });
      }
      const free = cands.find(c => tiles.every((b, q) => q === n || where[q].screen !== o.screen || Math.hypot(where[q].x - c.x, where[q].z - c.z) > 0.8)) || cands[0];
      where[n] = Object.assign({}, where[n], { x: free.x, z: free.z, a: Math.atan2(free.x, free.z) });
      const keep = {};
      tiles.forEach((b, q) => { if (where[q].screen === o.screen && b.dataset.key) keep[b.dataset.key] = [+where[q].x.toFixed(2), +where[q].z.toFixed(2)]; });
      if (window.pineSpace.act) window.pineSpace.act({ type: 'home_spots', spots: keep });
      layout(); place();
    };
    // Eyes follow the finger; now and then they look around by themselves.
    let idle = { x: 0, y: 0, until: 0 };
    const look = () => {
      if (!page.isConnected) return;
      const pu = bot.querySelector('.pm-pupils');
      if (pu && !bot.classList.contains('pm-doze')) {
        let dx = 0, dy = 0;
        const now = Date.now();
        if (pointer && now - pointer.t < 2500) {
          const r = bot.getBoundingClientRect(), cx = r.left + r.width / 2, cy = r.top + r.height * 0.35;
          const vx = pointer.x - cx, vy = pointer.y - cy, d = Math.hypot(vx, vy) || 1;
          dx = vx / d * Math.min(1, d / 120) * 3.2; dy = vy / d * Math.min(1, d / 120) * 2.6;
        } else {
          if (now > idle.until) idle = { x: (Math.random() - 0.5) * 5, y: (Math.random() - 0.5) * 3, until: now + 1500 + Math.random() * 3500 };
          dx = idle.x; dy = idle.y;
        }
        pu.style.transform = `translate(${dx.toFixed(2)}px,${dy.toFixed(2)}px)`;
      }
      setTimeout(() => requestAnimationFrame(look), 60);
    };
    look();
    // Late at night, after a while untouched, the character dozes off; a touch wakes it.
    const doze = () => {
      if (!page.isConnected) return;
      const h = new Date().getHours(), night = h >= 22 || h < 6;
      const sleepy = night && Date.now() - lastTouch > 20000 && !walking;
      if (sleepy !== bot.classList.contains('pm-doze')) {
        bot.classList.toggle('pm-doze', sleepy);
        const l = bot.querySelector('.pm-blabel'); if (l) l.textContent = sleepy ? 'Sleeping · tap to talk' : 'Tap to talk · 2 taps to type';
      }
      setTimeout(doze, sleepy ? 3000 : 10000);
    };
    setTimeout(doze, 1000);
    page.addEventListener('pointerdown', () => { if (bot.classList.contains('pm-doze')) { bot.classList.remove('pm-doze'); const l = bot.querySelector('.pm-blabel'); if (l) l.textContent = 'Tap to talk · 2 taps to type'; say('Oh! I\'m awake.', 1400); } }, true);

    // What the app asked to show once: go to a screen, face an app, a new spot, a wave, a walk.
    const cue = opts.cue;
    if (cue && cue.seq > played && Date.now() - cue.seq < 120000) {
      played = cue.seq;
      if (cue.tidy) setTimeout(spin, 60);
      if (cue.dance) setTimeout(dance, 400);
      if (typeof cue.focus === 'number') setTimeout(() => cue.focus > 0 ? startFocus(cue.focus) : endFocus(true), 300);
      if (cue.morning) setTimeout(() => morningShow(true), 900);
      if (cue.pick) setTimeout(plant, 300);
      if (cue.postcard) setTimeout(() => postcard(), 500);
      if (cue.invite) setTimeout(invite, 400);
      if (cue.garden && !cue.pick) setTimeout(() => gardenTour(page), cue.go !== undefined && cue.go !== cur ? 900 : 300);
      if (cue.visit && vis) setTimeout(() => { hostSay(vis.m || 'Welcome to my Joy Space!', 2600); hostEl && hostEl.classList.add('pm-hello'); setTimeout(() => say('Wow, cool place!', 1800), 1400); }, 600);
      if (cue.join) setTimeout(() => { const t = document.querySelector(`.pm-spacepage .p-app[data-key="${CSS.escape(cue.join)}"]`); if (t) { t.classList.add('pm-poked'); setTimeout(() => t.classList.remove('pm-poked'), 900); } }, 500);
      if (cue.weather) { sky.force = cue.weather; sky.forceUntil = Date.now() + 90000; }
      const toast = document.querySelector('.p-toast'), said = toast ? toast.textContent.trim() : '';
      if (said && !cue.hello && !cue.walk && !cue.dance && !cue.morning && !cue.visit && cue.focus === undefined) setTimeout(() => { if (!walking && !(botEl.classList.contains('pm-saying') && botEl.classList.contains('pm-long'))) say(said, 2600); }, 700);
      // The app can redraw before these run, so they go to whichever space is showing by then.
      const now = () => live() || page;
      requestAnimationFrame(() => {
        if (typeof cue.go === 'number' && cue.go !== cur && cue.go < doors.length) now()._go(cue.go);
        if (cue.near) setTimeout(() => now()._near(cue.near[0], cue.near[1]), 600);
        if (cue.face) setTimeout(() => now()._face(cue.face), cue.go !== undefined ? 650 : 0);
        if (cue.hello) setTimeout(() => now()._hello(said), 300);
      });
      if (cue.walk) pendingWalk = cue.walk;
    }
    // A walk waits until the space can be seen (Joy's chat closed).
    if (pendingWalk) setTimeout(() => {
      if (!pendingWalk || !page.isConnected || document.querySelector('.p-sheet')) return;
      const w = pendingWalk; pendingWalk = null; walk(w);
    }, 500);
    else if (!greeted) setTimeout(() => { if (page.isConnected && !walking && !pendingWalk && !greeted && !document.querySelector('.p-sheet')) page._hello(); }, 900);

    // Moods: cheer when ATOM finishes something, shiver when the battery is low.
    const note = document.querySelector('.pm-atomnote:not(.failed) b');
    const noteText = note ? note.textContent : '';
    if (mood.cheerFor === null) mood.cheerFor = noteText;
    else if (noteText && noteText !== mood.cheerFor) { mood.cheerFor = noteText; setTimeout(cheer, 400); }
    else if (!noteText) mood.cheerFor = '';
    const batt = document.querySelector('.p-batt'), pct = batt ? parseInt(batt.textContent, 10) : NaN;
    const cold = pct <= 20 && !batt.classList.contains('p-chg');
    bot.classList.toggle('pm-cold', !!cold);
    if (cold && Date.now() - mood.coldAt > 600000) { mood.coldAt = Date.now(); setTimeout(() => { if (!walking) say('Brr... I need a charge!', 2200); }, 1200); }
    if (!cold) mood.coldAt = 0;
    weatherFx(page, wcv, flash);
    // Paper planes: news that just came in flies to its app (or to the character).
    if (seenNews && !vis) {
      const fresh = Object.keys(news).filter(k => (news[k] || 0) > (seenNews[k] || 0));
      if (fresh.length) {
        if (Date.now() < focusUntil) fresh.forEach(k => heldNews.add(k));
        else fresh.slice(0, 4).forEach((k, i) => setTimeout(() => plane(k), 500 + i * 650));
      }
    }
    seenNews = news;
    // The morning show, once a day, the first time the space is seen in the morning.
    if (!vis && !pendingWalk && !walking && morningDue()) setTimeout(() => { if (page.isConnected && morningDue()) morningShow(false); }, 2600);

    if (vis) {
      const ban = document.createElement('div'); ban.className = 'pm-visitbar';
      const t = document.createElement('span'); t.textContent = `Visiting ${vis.n ? vis.n + "'s" : "a friend's"} Joy Space`;
      const home = document.createElement('button'); home.className = 'pm-visithome'; home.textContent = 'Go home';
      home.addEventListener('click', e => { e.stopPropagation(); if (window.pineSpace.act) window.pineSpace.act({ type: 'visit_end' }); });
      ban.appendChild(t); ban.appendChild(home); page.appendChild(ban);
    }

    page._kinds = kinds;
    requestAnimationFrame(place);
    return page;
  }

  // The studio: who stands in the middle, this screen's world, and its name.
  function studio() {
    document.querySelectorAll('.pm-studio').forEach(e => e.remove());
    const act = a => window.pineSpace.act && window.pineSpace.act(a);
    const m = document.createElement('div'); m.className = 'pm-studio';
    const sheet = document.createElement('div'); sheet.className = 'pm-stsheet';
    const h = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
    sheet.appendChild(h('b', 'pm-sttitle', 'Your Joy Space'));
    sheet.appendChild(h('p', 'pm-stlabel', 'Who stands in the middle'));
    const av = h('div', 'pm-stavatars');
    (window.pineAvatars ? pineAvatars.list : []).forEach(([id, label]) => {
      const b = h('button', 'pm-stav' + (id === avatarId ? ' on' : ''));
      b.dataset.avatar = id; b.innerHTML = pineAvatars.svg(id, outfit); b.appendChild(h('span', '', label));
      b.addEventListener('click', () => { avatarId = id; av.querySelectorAll('.pm-stav').forEach(x => x.classList.toggle('on', x === b)); act({ type: 'set_avatar', name: id }); });
      av.appendChild(b);
    });
    sheet.appendChild(av);
    // Dress up: a hat, glasses and a cape (no hat picked in December: a Santa hat).
    sheet.appendChild(h('p', 'pm-stlabel', 'Dress up'));
    const worn = window.pineAvatars ? pineAvatars.dressed(outfit) : {};
    const SLOT = { hat: '🎩', glasses: '🕶️', cape: '🦸' };
    Object.entries(window.pineAvatars ? pineAvatars.outfits : {}).forEach(([slot, items]) => {
      const row = h('div', 'pm-stoutfit'); row.dataset.slot = slot;
      row.appendChild(h('i', '', SLOT[slot] || ''));
      items.forEach(([id, label]) => {
        const b = h('button', 'pm-stwear' + (worn[slot] === id ? ' on' : ''), id ? label : 'None');
        b.dataset.slot = slot; b.dataset.item = id;
        b.addEventListener('click', () => {
          outfit = Object.assign({}, outfit, { [slot]: id }); dressKey = avatarId + JSON.stringify(outfit);
          row.querySelectorAll('.pm-stwear').forEach(x => x.classList.toggle('on', x === b));
          av.querySelectorAll('.pm-stav').forEach(x => { const sv = x.querySelector('svg'), t = document.createElement('div'); t.innerHTML = pineAvatars.svg(x.dataset.avatar, outfit); if (sv) sv.replaceWith(t.firstElementChild); });
          redress(); if (id) { playOn('pm-hello', 1000); }
          act({ type: 'set_outfit', slot, item: id });
        });
        row.appendChild(b);
      });
      sheet.appendChild(row);
    });
    const n = cur;
    sheet.appendChild(h('p', 'pm-stlabel', screenName(n) + "'s world"));
    const wl = h('div', 'pm-stworlds');
    Object.entries(WORLDS).forEach(([k, W]) => {
      const b = h('button', 'pm-stworld' + (worldOf(n) === k ? ' on' : ''));
      b.dataset.world = k;
      const sw = h('i'); sw.style.background = `radial-gradient(circle at 50% 40%, ${W.sky[0]}, ${W.sky[1]} 60%, ${W.sky[2]})`; sw.style.boxShadow = `0 0 0 2px rgba(${W.ring},.6) inset`;
      b.appendChild(sw); b.appendChild(h('span', '', W.name));
      b.addEventListener('click', () => { themes[n] = k; wl.querySelectorAll('.pm-stworld').forEach(x => x.classList.toggle('on', x === b)); act({ type: 'screen_theme', page: n, theme: k }); });
      wl.appendChild(b);
    });
    sheet.appendChild(wl);
    sheet.appendChild(h('p', 'pm-stlabel', 'Name'));
    const row = h('div', 'pm-strow');
    const input = h('input'); input.id = 'pm-stname'; input.maxLength = 20; input.value = screenName(n); input.setAttribute('aria-label', 'Screen name'); input.autocomplete = 'off';
    const save = h('button', 'pm-stsave', 'Save');
    save.addEventListener('click', () => { const v = input.value.trim(); names[n] = v; act({ type: 'screen_name', page: n, name: v }); input.blur(); });
    row.appendChild(input); row.appendChild(save); sheet.appendChild(row);
    // Memories and friends.
    sheet.appendChild(h('p', 'pm-stlabel', 'Memories and friends'));
    const mf = h('div', 'pm-stmore');
    const mb = (cls, text, fn) => { const b = h('button', 'pm-stwear ' + cls, text); b.addEventListener('click', fn); mf.appendChild(b); };
    mb('pm-stplant', '🌱 Plant photos', () => { m.remove(); plant(); });
    mb('pm-stpost', '💌 Make a postcard', () => { m.remove(); postcard(); });
    mb('pm-stinvite', '🚀 Invite a friend', () => { const v = me.value.trim(); try { localStorage.setItem('pm-myname', v); } catch (_) {} m.remove(); invite(v); });
    sheet.appendChild(mf);
    const me = h('input'); me.id = 'pm-stme'; me.maxLength = 24; me.placeholder = 'Your name, for friends who visit'; me.autocomplete = 'off';
    try { me.value = localStorage.getItem('pm-myname') || ''; } catch (_) {}
    me.className = 'pm-stmeinput'; sheet.appendChild(me);
    const tl = h('label', 'pm-sttilt');
    const tb = h('input'); tb.type = 'checkbox'; tb.id = 'pm-sttilt'; tb.checked = tiltOn;
    tb.addEventListener('change', () => { tiltOn = tb.checked; try { localStorage.setItem('pm-tilt', tiltOn ? '1' : '0'); } catch (_) {} if (!tiltOn) { par.y = 0; par.t = 0; tiltBase = null; const p = live(); if (p && p._later) p._later(); } });
    tl.appendChild(tb); tl.appendChild(h('span', '', 'Tilt the phone to look around'));
    sheet.appendChild(tl);
    sheet.appendChild(h('p', 'pm-sttip', 'Or just ask Joy: "make me a travel screen", "make this screen neon", "be a fox", "put on a crown", "make it snow". Rub me to tickle me, tap me twice to dance, shake the phone to tidy up.'));
    const done = h('button', 'pm-stdone', 'Done');
    const close = () => m.remove();
    done.addEventListener('click', close);
    const scrim = h('button', 'pm-stscrim'); scrim.setAttribute('aria-label', 'Close'); scrim.addEventListener('click', close);
    sheet.appendChild(done);
    m.appendChild(scrim); m.appendChild(sheet);
    document.body.appendChild(m);
  }

  // The bar on top: the space's name, what the colors mean, and the tabs.
  function header(kinds, today) {
    const h = document.createElement('div'); h.className = 'pm-shead';
    const t = document.createElement('div'); t.className = 'pm-stitle';
    const b = document.createElement('b'); b.textContent = 'Joy Space'; t.appendChild(b);
    const leg = document.createElement('span'); leg.className = 'pm-legend';
    [['joy', 'Joy'], ['app', 'Apps'], ['phone', 'Phone'], ['web', 'Web'], ['group', 'Groups']].forEach(([k, label]) => {
      if (!kinds.has(k)) return;
      const i = document.createElement('i'); i.className = 'pm-k-' + k; leg.appendChild(i); leg.appendChild(document.createTextNode(label));
    });
    t.appendChild(leg);
    // The way out to the regular screen, in plain sight (it is also in the + menu).
    const sw = document.createElement('button'); sw.className = 'pm-edit-style pm-sswitch'; sw.dataset.classic = '1'; sw.textContent = '⇄ Regular screen'; t.appendChild(sw);
    h.appendChild(t);
    const c = document.createElement('div'); c.className = 'pm-schips';
    const chip = (cls, label, extra) => { const x = document.createElement('button'); x.className = cls; x.textContent = label; Object.assign(x.dataset, extra || {}); c.appendChild(x); return x; };
    chip('pm-stab on', screenName(cur), { tab: 'space' });
    if (today) chip('pm-stab', 'My day', { tab: 'today' });
    chip('pm-all pm-schip', 'All apps');
    chip('pm-dotadd pm-schip', '+').setAttribute('aria-label', 'Add a ring or a group');
    h.appendChild(c);
    return h;
  }

  // The ask bar becomes "Ask Joy or A.T.O.M." with a Talk button.
  function askBar(root) {
    const ask = root.querySelector('.p-ask');
    if (!ask || ask.querySelector('.pm-talk')) return;
    const s = ask.querySelector('span'); if (s) s.textContent = 'Ask Joy anything';
    const svg = ask.querySelector('svg');
    if (!svg) return;
    const talk = document.createElement('em'); talk.className = 'pm-talk';
    svg.replaceWith(talk); talk.appendChild(svg); talk.appendChild(document.createTextNode('Talk'));
  }

  window.pineSpace = { build, header, askBar, dock, studio, joyFace, worlds: WORLDS,
    say: (text, ms, long) => say(text, ms, long),
    // Joy is working out an answer to something said to the character.
    thinking: on => { if (!botEl) return; botEl.classList.toggle('pm-thinking', !!on); clearTimeout(botEl._think); if (on) botEl._think = setTimeout(() => botEl.classList.remove('pm-thinking'), 20000); },
    me: () => ({ avatar: avatarId, outfit }),
    // For tests and demos: { hour, weather } ("snow", "rain"...; null puts back the real ones).
    debug: o => { if ('hour' in o) sky.hour = o.hour; if ('weather' in o) { sky.force = o.weather; sky.forceUntil = o.weather ? Date.now() + 3600000 : 0; } const p = live(); if (p && p._place) p._place(); return { sky: phase(hourNow()), weather: weatherKind() }; },
    shake: () => shook(),
    plane: key => plane(key),
    plant: () => plant(),
    postcard: id => { postcard(id); },
    invite: (name, msg) => invite(name, msg),
    morning: () => { morningShow(true); },
    focus: min => min > 0 ? startFocus(min) : endFocus(true),
    screen: () => cur,
    go: n => { const p = document.querySelector('.pm-spacepage'); if (p && p._go) p._go(n); else cur = n; },
    face: key => { const p = document.querySelector('.pm-spacepage'); return !!(p && p._face && p._face(key)); } };
})();
