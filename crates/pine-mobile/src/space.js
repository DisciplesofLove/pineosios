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
  const live = () => document.querySelector('.pm-spacepage');
  const say = (text, ms) => {
    const b = botEl && botEl.querySelector('.pm-say'); if (!b) return;
    b.textContent = text; botEl.classList.add('pm-saying');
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
      poke(); say(item.say || 'Done!', 1500);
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
    const P = lens(cam.zoom, cam.tilt, cam.yaw);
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

  // Stars stay put; the floor's rings and spokes turn with the camera.
  const STARS = Array.from({ length: 90 }, (_, n) => {
    const r = v => { const t = Math.sin(n * 127.1 + v * 311.7) * 43758.5453; return t - Math.floor(t); };
    return { x: r(1), y: r(2) * 0.8, s: 0.4 + r(3) * 1.3, a: 0.25 + r(4) * 0.6 };
  });
  function floor(cv, P, W) {
    W = W || WORLDS.galaxy;
    const w = cv.clientWidth, h = cv.clientHeight, dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (cv.width !== Math.round(w * dpr) || cv.height !== Math.round(h * dpr)) { cv.width = Math.round(w * dpr); cv.height = Math.round(h * dpr); }
    const g = cv.getContext('2d');
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const drift = cam.yaw * 18;
    for (const s of STARS) {
      const x = ((s.x * w + drift) % w + w) % w;
      g.globalAlpha = s.a; g.fillStyle = W.star;
      g.beginPath(); g.arc(x, s.y * h, s.s, 0, 7); g.fill();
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

  function robot() {
    const r = document.createElement('button');
    r.className = 'pm-sbot';
    r.setAttribute('aria-label', 'Talk to Joy');
    r.dataset.send = JSON.stringify({ type: 'open_joy' });
    r.dataset.avatar = avatarId;
    r.innerHTML = (window.pineAvatars ? pineAvatars.svg(avatarId) : '') +
      '<span class="pm-say" aria-live="polite"></span><span class="pm-zzz" aria-hidden="true">z<i>z</i><b>z</b></span><span class="pm-blabel">Tap me to talk</span>';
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
    const tiles = [].concat(...screens);
    if (goTarget !== null) { cur = goTarget; goTarget = null; }
    const page = document.createElement('div'); page.className = 'pm-page pm-spacepage';
    const cv = document.createElement('canvas'); cv.className = 'pm-sfloor';
    const neb = document.createElement('div'); neb.className = 'pm-snebula';
    page.appendChild(neb); page.appendChild(cv);
    if (!botEl || botEl.dataset.avatar !== avatarId) { botAt.x = 0; botAt.z = 0; walking = false; botEl = robot(); }
    const bot = botEl; page.appendChild(bot);
    const kinds = new Set();
    tiles.forEach(b => { kinds.add(dress(b, glance)); page.appendChild(b); });
    const hint = document.createElement('p'); hint.className = 'pm-shint'; hint.hidden = hinted;
    hint.textContent = 'Drag to look · pinch to zoom · hold an app to move it';
    page.appendChild(hint);
    const where = spots(screens, saved);
    tiles.forEach((b, n) => { b.dataset.screen = where[n].screen; });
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
      const sm = document.createElement('small'); sm.textContent = (list.length === 1 ? '1 app' : list.length + ' apps') + ' · Step through ›';
      d.appendChild(frame); d.appendChild(b); d.appendChild(sm);
      page.appendChild(d);
      return d;
    });
    let reach = 2, doorAt = [];
    function layout() {
      const mine = where.filter(p => p.screen === cur);
      reach = Math.max(2.2, ...mine.map(p => Math.hypot(p.x, p.z)));
      const others = doors.map((_, n) => n).filter(n => n !== cur);
      doorAt = [];
      others.forEach((n, k) => {
        const a = Math.PI + (k - (others.length - 1) / 2) * 0.75, r = reach + 1.1;
        doorAt[n] = { x: Math.sin(a) * r, y: 0, z: Math.cos(a) * r };
      });
      tiles.forEach((b, n) => b.classList.toggle('pm-elsewhere', where[n].screen !== cur));
      doors.forEach((d, n) => d.classList.toggle('pm-elsewhere', n === cur));
      document.querySelectorAll('.pm-stab[data-tab=space]').forEach(t => { t.textContent = screenName(cur); });
    }
    layout();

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
      floor(cv, P, W);
      const a = P({ x: botAt.x, y: 0.05, z: botAt.z });
      const bs = Math.max(0.5, Math.min(1.8, a.s * 1.05 * Math.sqrt(cam.zoom)));
      bot.style.transform = `translate3d(${a.x}px,${a.y}px,0) translate(-50%,-90%) scale(${bs})`;
      bot.style.zIndex = walking ? Math.round(1000 - a.depth * 100) + 1 : 1500;
      doors.forEach((d, n) => {
        if (n === cur || !doorAt[n]) return;
        const q = P(doorAt[n]);
        if (q.depth < 0.8) { d.style.visibility = 'hidden'; return; }
        d.style.visibility = '';
        const s = Math.max(0.4, Math.min(1.5, q.s * Math.sqrt(cam.zoom)));
        d.style.transform = `translate3d(${q.x}px,${q.y}px,0) translate(-50%,-88%) scale(${s})`;
        d.style.zIndex = Math.round(1000 - q.depth * 100);
      });
      tiles.forEach((b, n) => {
        if (where[n].screen !== cur || (lift && lift.n === n)) return;
        const q = P(where[n]);
        if (q.depth < 0.8) { b.style.visibility = 'hidden'; return; }
        b.style.visibility = '';
        const s = Math.max(0.4, Math.min(1.6, q.s * Math.sqrt(cam.zoom)));
        b.style.transform = `translate3d(${q.x}px,${q.y}px,0) translate(-50%,-50%) scale(${s})`;
        b.style.zIndex = Math.round(1000 - q.depth * 100);
        b.classList.toggle('pm-far', s < 0.8);   // far away: just the name, so it doesn't crowd
        b.style.opacity = Math.max(0.55, Math.min(1, 1.9 * q.s - 0.75)).toFixed(2);
      });
    }
    let frame = 0, lastP = null, lift = null;
    const later = () => { if (!frame) frame = requestAnimationFrame(() => { frame = 0; place(); }); };

    // Drag to look, pinch to zoom; a drag never opens what it started on.
    const fingers = new Map();
    let moved = false, pinch = null, spin = 0, last = 0, coast = 0;
    let holdT = 0;
    const unhold = () => { clearTimeout(holdT); holdT = 0; };
    page.addEventListener('pointerdown', e => {
      // The first finger down: no other is (a lift lost in a redraw must not leave a ghost finger).
      if (e.isPrimary) fingers.clear();
      fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (fingers.size === 1) { moved = false; spin = 0; cancelAnimationFrame(coast); clearTimeout(faceLater); }
      if (fingers.size === 2) { unhold(); const [p, q] = [...fingers.values()]; pinch = { d: Math.hypot(p.x - q.x, p.y - q.y), zoom: cam.zoom }; }
      // Press and hold the character: the studio (avatar, world, name).
      if (fingers.size === 1 && e.target.closest && e.target.closest('.pm-sbot')) {
        holdT = setTimeout(() => { holdT = 0; if (fingers.size === 1 && !moved) { moved = true; studio(); } }, 550);
        return;
      }
      // Press and hold an app: it lifts up and follows the finger.
      const b = fingers.size === 1 && !going && e.target.closest && e.target.closest('.pm-st');
      const n = b ? tiles.indexOf(b) : -1;
      if (n >= 0 && !document.querySelector('.pm-picking')) {
        const x0 = e.clientX, y0 = e.clientY, id = e.pointerId;
        holdT = setTimeout(() => { holdT = 0; if (fingers.size === 1 && !moved) pickUp(n, id, x0, y0); }, 550);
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
      if (!L.far) { place(); if (act) act({ type: 'tile_menu', key, name: label ? label.textContent : '' }); return; }
      if (L.door !== null && L.door !== cur) {
        b.classList.add('pm-elsewhere'); place();
        if (act) act({ type: 'home_move', key, to: L.door - where[L.n].screen });
        return;
      }
      const g = lastP && lastP.back(L.x - L.ox, L.y - L.oy, 0.4);
      if (g) {
        let r = Math.hypot(g.x, g.z), a = Math.atan2(g.x, g.z);
        r = Math.max(1.15, Math.min(6.2, r));
        let x = Math.sin(a) * r, z = Math.cos(a) * r;
        // Not right on top of another app: nudge it out of the way.
        for (let t = 0; t < 3; t++) tiles.forEach((o, m) => {
          if (m === L.n || where[m].screen !== cur) return;
          const dx = x - where[m].x, dz = z - where[m].z, d = Math.hypot(dx, dz);
          if (d >= 0.85) return;
          const ux = d > 0.01 ? dx / d : Math.sin(a + 1.6), uz = d > 0.01 ? dz / d : Math.cos(a + 1.6);
          x = where[m].x + ux * 0.85; z = where[m].z + uz * 0.85;
        });
        where[L.n] = Object.assign({}, where[L.n], { x, z, a: Math.atan2(x, z) });
        reach = Math.max(2.2, ...where.filter(p => p.screen === cur).map(p => Math.hypot(p.x, p.z)));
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
        lift.x = e.clientX; lift.y = e.clientY;
        if (!lift.far && Math.hypot(lift.x - lift.x0, lift.y - lift.y0) > 12) { lift.far = true; lift.edge = requestAnimationFrame(edgeTurn); }
        follow(); return;
      }
      if (lift) return;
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
      fingers.delete(e.pointerId);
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
    page.addEventListener('wheel', e => { cam.zoom = Math.max(0.6, Math.min(2.2, cam.zoom * (e.deltaY < 0 ? 1.08 : 0.93))); later(); e.preventDefault(); }, { passive: false });
    if (window.ResizeObserver) new ResizeObserver(later).observe(page);
    page._place = place;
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
    page._spot = key => { const n = tiles.findIndex(b => b.dataset.key === key); return n < 0 ? null : where[n]; };
    page._lens = () => lastP;
    page._hello = text => {
      greeted = true;
      bot.classList.remove('pm-doze'); bot.classList.add('pm-hello');
      say(text || (new Date().getHours() < 12 ? 'Good morning!' : 'Hi there!'), 1800);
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
        const l = bot.querySelector('.pm-blabel'); if (l) l.textContent = sleepy ? 'Sleeping · tap to talk' : 'Tap me to talk';
      }
      setTimeout(doze, sleepy ? 3000 : 10000);
    };
    setTimeout(doze, 1000);
    page.addEventListener('pointerdown', () => { if (bot.classList.contains('pm-doze')) { bot.classList.remove('pm-doze'); const l = bot.querySelector('.pm-blabel'); if (l) l.textContent = 'Tap me to talk'; say('Oh! I\'m awake.', 1400); } }, true);

    // What the app asked to show once: go to a screen, face an app, a new spot, a wave, a walk.
    const cue = opts.cue;
    if (cue && cue.seq > played && Date.now() - cue.seq < 120000) {
      played = cue.seq;
      requestAnimationFrame(() => {
        if (typeof cue.go === 'number' && cue.go !== cur && cue.go < doors.length) page._go(cue.go);
        if (cue.near) setTimeout(() => page._near(cue.near[0], cue.near[1]), 600);
        if (cue.face) setTimeout(() => page._face(cue.face), cue.go !== undefined ? 650 : 0);
        if (cue.hello) setTimeout(() => page._hello(), 300);
      });
      if (cue.walk) pendingWalk = cue.walk;
    }
    // A walk waits until the space can be seen (Joy's chat closed).
    if (pendingWalk) setTimeout(() => {
      if (!pendingWalk || !page.isConnected || document.querySelector('.p-sheet')) return;
      const w = pendingWalk; pendingWalk = null; walk(w);
    }, 500);
    else if (!greeted) setTimeout(() => { if (page.isConnected && !walking && !pendingWalk && !greeted && !document.querySelector('.p-sheet')) page._hello(); }, 900);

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
      b.dataset.avatar = id; b.innerHTML = pineAvatars.svg(id); b.appendChild(h('span', '', label));
      b.addEventListener('click', () => { avatarId = id; av.querySelectorAll('.pm-stav').forEach(x => x.classList.toggle('on', x === b)); act({ type: 'set_avatar', name: id }); });
      av.appendChild(b);
    });
    sheet.appendChild(av);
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
    sheet.appendChild(h('p', 'pm-sttip', 'Or just ask Joy: "make me a travel screen", "make this screen neon", "be a fox".'));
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
    t.appendChild(leg); h.appendChild(t);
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
    const s = ask.querySelector('span'); if (s) s.textContent = 'Ask Joy or A.T.O.M.';
    const svg = ask.querySelector('svg');
    if (!svg) return;
    const talk = document.createElement('em'); talk.className = 'pm-talk';
    svg.replaceWith(talk); talk.appendChild(svg); talk.appendChild(document.createTextNode('Talk'));
  }

  window.pineSpace = { build, header, askBar, dock, studio, worlds: WORLDS,
    screen: () => cur,
    go: n => { const p = document.querySelector('.pm-spacepage'); if (p && p._go) p._go(n); else cur = n; },
    face: key => { const p = document.querySelector('.pm-spacepage'); return !!(p && p._face && p._face(key)); } };
})();
