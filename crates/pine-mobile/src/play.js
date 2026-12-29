// Play with Joy: three small games, party tricks and fireworks, all on the phone and offline.
// Opened from the Play button in Joy Space, or by asking ("play a game", "show me fireworks").
// Nothing runs while it is closed. Sounds are made here and are off until the owner turns them on.
(() => {
  const kept = {};
  const recall = (k, d) => { try { const v = localStorage.getItem(k); if (v !== null) return JSON.parse(v); } catch (_) {} return k in kept ? kept[k] : d; };
  const keep = (k, v) => { kept[k] = v; try { localStorage.setItem(k, JSON.stringify(v)); } catch (_) {} };
  const R = Math.random, any = a => a[Math.floor(R() * a.length)];
  const buzz = ms => { try { navigator.vibrate && navigator.vibrate(ms); } catch (_) {} };
  const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text !== undefined) e.textContent = text; return e; };
  const button = (cls, text, fn) => { const b = el('button', cls, text); b.addEventListener('click', e => { e.stopPropagation(); fn(b); }); return b; };
  const me = () => (window.pineSpace && pineSpace.me ? pineSpace.me() : { avatar: 'atom', outfit: {} });
  const face = () => { const d = el('div', 'pm-plface'), m = me(); if (window.pineAvatars) d.innerHTML = pineAvatars.svg(m.avatar, m.outfit); return d; };
  const calm = () => !!(window.pineSpace && pineSpace.calm && pineSpace.calm());

  // Sounds: short notes from the phone itself, no files.
  let ac = null;
  const soundOn = () => recall('pm-play-sound', false) === true;
  function note(hz, ms, kind) {
    if (!soundOn()) return;
    try {
      ac = ac || new (window.AudioContext || window.webkitAudioContext)(); if (ac.state === 'suspended') ac.resume();
      const o = ac.createOscillator(), g = ac.createGain(), t = ac.currentTime, s = (ms || 140) / 1000;
      o.type = kind || 'sine'; o.frequency.value = hz; g.gain.setValueAtTime(0.0001, t); g.gain.exponentialRampToValueAtTime(0.16, t + 0.01); g.gain.exponentialRampToValueAtTime(0.0001, t + s);
      o.connect(g); g.connect(ac.destination); o.start(t); o.stop(t + s + 0.02);
    } catch (_) {}
  }
  const tune = (list, gap) => list.forEach((hz, i) => setTimeout(() => note(hz, 160, 'triangle'), i * (gap || 110)));

  let box = null, stage = null, stop = null;   // the overlay, what is in it, and how to end the game on it
  const quit = () => { const s = stop; stop = null; if (s) s(); };
  function close() {
    quit(); if (!box) return false;
    box.remove(); box = stage = null;
    if (ac && ac.state === 'running') ac.suspend().catch(() => {});
    return true;
  }
  function show(cls) {
    quit();
    if (!box) {
      box = el('div', 'pm-play'); box.setAttribute('role', 'dialog'); box.setAttribute('aria-label', 'Play with Joy');
      // Nothing under the games may take these touches.
      ['pointerdown', 'pointermove', 'pointerup', 'touchstart', 'touchmove'].forEach(n => box.addEventListener(n, e => e.stopPropagation(), { passive: true }));
      document.body.appendChild(box);
    }
    box.textContent = ''; stage = el('div', 'pm-plstage ' + (cls || '')); box.appendChild(stage);
    return stage;
  }
  const bar = title => { const h = el('div', 'pm-plbar'), back = button('pm-plback', '‹', () => menu()); back.setAttribute('aria-label', 'Back to Play'); h.appendChild(back); h.appendChild(el('b', '', title)); const s = el('span', 'pm-plscore', ''); h.appendChild(s); stage.appendChild(h); return s; };
  const act = (f, cls, ms) => { f.classList.remove(cls); void f.offsetWidth; f.classList.add(cls); clearTimeout(f['_' + cls]); f['_' + cls] = setTimeout(() => f.classList.remove(cls), ms || 700); };
  // A new best is kept and cheered.
  const best = (k, n) => { const was = recall(k, 0); if (n > was) { keep(k, n); return n; } return 0; };

  function menu(hello) {
    show('pm-plmenu');
    const head = el('div', 'pm-plhead'), f = face(), say = el('p', 'pm-plsay', hello || any(['What do you want to play?', 'Yay, play time!', 'Ready when you are!']));
    say.setAttribute('aria-live', 'polite'); head.appendChild(f); head.appendChild(say); stage.appendChild(head);
    const tell = t => { say.textContent = t; act(f, 'pm-plhop'); buzz(10); note(520 + R() * 200, 120, 'triangle'); };
    const games = el('div', 'pm-plgames');
    [['stars', '⭐', 'Star Catch', 'Slide me under the falling stars', 'pm-best-stars', 'Best: '], ['rps', '✌️', 'Rock Paper Scissors', 'You against me', 'pm-best-rps', 'Best run: '], ['copy', '🎵', 'Copy Joy', 'Watch the lights, then repeat', 'pm-best-copy', 'Best: ']].forEach(([id, icon, name, about, k, label]) => {
      const b = button('pm-plgame', undefined, () => open(id)); b.dataset.game = id;
      b.appendChild(el('i', '', icon)); const t = el('span'); t.appendChild(el('b', '', name)); t.appendChild(el('small', '', about)); b.appendChild(t);
      const n = recall(k, 0); if (n) b.appendChild(el('em', '', label + n)); games.appendChild(b);
    });
    stage.appendChild(games);
    const tricks = el('div', 'pm-pltricks'), jokes = window.pineJokes || []; let j = Math.floor(R() * jokes.length);
    const trick = (id, text, fn) => { const b = button('pm-pltrick', text, fn); b.dataset.trick = id; tricks.appendChild(b); };
    trick('joke', '😄 Joke', () => jokes.length && tell(jokes[j++ % jokes.length]));
    trick('coin', '🪙 Flip a coin', () => tell(R() < 0.5 ? '🪙 Heads!' : '🪙 Tails!'));
    trick('dice', '🎲 Roll dice', () => { const a = 1 + Math.floor(R() * 6), b = 1 + Math.floor(R() * 6); tell(`🎲 ${a} and ${b}. That makes ${a + b}.`); });
    trick('works', '🎆 Fireworks', () => { close(); fireworks(); });
    if (hooks.dance && inSpace()) {
      trick('dance', '💃 Dance', () => { close(); hooks.dance(); });
      trick('snow', '❄️ Snow', () => { close(); hooks.snow(); });
      trick('card', '💌 Postcard', () => { close(); hooks.postcard(); });
      trick('dress', '🎩 Dress up', () => { close(); hooks.dress(); });
    }
    stage.appendChild(tricks);
    const s = el('label', 'pm-plsound'), c = el('input'); c.type = 'checkbox'; c.id = 'pm-plsound'; c.checked = soundOn();
    c.addEventListener('change', () => { keep('pm-play-sound', c.checked); if (c.checked) tune([523, 659, 784]); });
    s.appendChild(c); s.appendChild(el('span', '', 'Game sounds')); stage.appendChild(s);
    stage.appendChild(button('pm-plclose', 'Close', close));
  }
  const hooks = {}, inSpace = () => !!document.querySelector('.pm-spacepage');

  // The end of a game: the score, a cheer for a new best, and another go.
  function over(title, line, again) {
    const c = el('div', 'pm-plover'); const f = face(); c.appendChild(f); c.appendChild(el('b', '', title)); c.appendChild(el('p', '', line));
    c.appendChild(button('pm-plagain', 'Play again', again)); c.appendChild(button('pm-plmore', 'Other games', () => menu())); stage.appendChild(c); act(f, 'pm-plhop'); return c;
  }

  // Star Catch: thirty seconds; a star is 1, a gold one 3, a rock takes 2 away.
  function stars(secs) {
    show('pm-plfull'); const score = bar('Star Catch');
    const cv = el('canvas', 'pm-plsky'); stage.appendChild(cv); const f = face(); f.classList.add('pm-plcatcher'); stage.appendChild(f);
    const tip = el('p', 'pm-pltip', 'Slide your finger to move me. Watch out for rocks!'); stage.appendChild(tip);
    const g = cv.getContext('2d'), dpr = Math.min(window.devicePixelRatio || 1, 2); let w = 0, h = 0, x = 0, aim = 0, pts = 0, left = secs || 30, next = 0.3, last = 0, raf = 0, items = [], pops = [], done = false;
    const size = () => { w = cv.clientWidth; h = cv.clientHeight; cv.width = w * dpr; cv.height = h * dpr; };
    size(); x = aim = w / 2; const move = e => { if (done) return; const r = cv.getBoundingClientRect(); aim = Math.max(30, Math.min(w - 30, e.clientX - r.left)); if (e.type === 'pointerdown') tip.remove(); };
    stage.addEventListener('pointerdown', move); stage.addEventListener('pointermove', move);
    const paint = () => { score.textContent = `⭐ ${pts}  ⏱ ${Math.ceil(left)}`; };
    const frame = now => {
      raf = requestAnimationFrame(frame); const dt = Math.min(0.05, (now - (last || now)) / 1000); last = now;
      if (document.hidden) return; if (cv.clientWidth !== w || cv.clientHeight !== h) size();
      left -= dt; next -= dt; const pace = 1 + (1 - Math.max(0, left) / (secs || 30)) * 0.9;
      if (next <= 0) { const k = R(); items.push({ x: 28 + R() * (w - 56), y: -20, v: (h * 0.32 + R() * h * 0.14) * pace, t: k < 0.13 ? '🌟' : k < 0.33 ? '🪨' : '⭐' }); next = (0.62 + R() * 0.3) / pace; }
      x += (aim - x) * Math.min(1, dt * 16); const catchY = h - 96; f.style.transform = `translateX(${(x - 36).toFixed(1)}px) rotate(${((aim - x) * 0.12).toFixed(1)}deg)`;
      g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, w, h); g.textAlign = 'center'; g.font = '30px sans-serif';
      items = items.filter(s => {
        s.y += s.v * dt; g.globalAlpha = 1; g.fillText(s.t, s.x, s.y);
        if (s.y > catchY && s.y < catchY + 60 && Math.abs(s.x - x) < 44) {
          const n = s.t === '🪨' ? -2 : s.t === '🌟' ? 3 : 1; pts = Math.max(0, pts + n); pops.push({ x: s.x, y: catchY - 6, a: 1, t: (n > 0 ? '+' : '') + n, c: n > 0 ? '#ffe27a' : '#ff8fa8' });
          act(f, n > 0 ? 'pm-plhop' : 'pm-plouch', 400); buzz(n > 0 ? 8 : 40); n > 0 ? note(620 + Math.min(pts, 30) * 18, 110, 'triangle') : note(140, 200, 'sawtooth'); return false;
        }
        return s.y < h + 30;
      });
      g.font = '700 20px sans-serif'; pops = pops.filter(p => { p.a -= dt * 1.6; p.y -= 50 * dt; if (p.a <= 0) return false; g.globalAlpha = p.a; g.fillStyle = p.c; g.fillText(p.t, p.x, p.y); return true; });
      paint();
      if (left <= 0) { done = true; cancelAnimationFrame(raf); left = 0; paint(); const top = best('pm-best-stars', pts); if (top) { tune([523, 659, 784, 1046]); burst(); } over(top ? 'New best!' : 'Time!', `You caught ${pts} point${pts === 1 ? '' : 's'}.` + (top || !recall('pm-best-stars', 0) ? '' : ` Your best is ${recall('pm-best-stars', 0)}.`), () => stars(secs)); }
    };
    raf = requestAnimationFrame(frame); stop = () => cancelAnimationFrame(raf); paint();
  }

  // Rock Paper Scissors: a run of wins; a draw doesn't end it.
  function rps() {
    show('pm-plcard'); const score = bar('Rock Paper Scissors'), HAND = ['🪨', '📄', '✂️'], NAME = ['Rock', 'Paper', 'Scissors'];
    let run = 0, busy = false, t = 0; stop = () => clearTimeout(t);
    const f = face(), mine = el('div', 'pm-plhands', '❔'), line = el('p', 'pm-plsay', 'Pick one. I promise not to peek!'); line.setAttribute('aria-live', 'polite'); f.classList.add('pm-plbig');
    [f, mine, line].forEach(e => stage.appendChild(e)); const row = el('div', 'pm-plrow'); stage.appendChild(row);
    const paint = () => { score.textContent = 'Run: ' + run; }; paint();
    HAND.forEach((icon, n) => { const b = button('pm-plhand', icon, () => {
      if (busy) return; busy = true; mine.textContent = '✊'; act(mine, 'pm-plshake', 600); line.textContent = 'Rock, paper, scissors...'; buzz(10);
      t = setTimeout(() => {
        const k = Math.floor(R() * 3), r = (n - k + 3) % 3; mine.textContent = `${icon}  ${HAND[k]}`;
        if (r === 0) line.textContent = `${NAME[k]} too! Great minds. Go again.`;
        else if (r === 1) { run++; const top = best('pm-best-rps', run); line.textContent = any(['You win!', 'You got me!', 'Aww, nice one!']) + (top > 1 ? ' New best run!' : ''); act(f, 'pm-plouch'); tune([523, 784]); }
        else { line.textContent = any(['I win! Tee hee!', 'Gotcha! My point.', 'Beep boop, I win!']) + (run ? ` You had ${run} in a row.` : ''); run = 0; act(f, 'pm-plhop'); note(200, 200, 'sawtooth'); }
        paint(); busy = false; buzz(15);
      }, 620);
    }); b.setAttribute('aria-label', NAME[n]); row.appendChild(b); });
  }

  // Copy Joy: four lights; each round adds one.
  function copy() {
    show('pm-plcard'); const score = bar('Copy Joy'), TONE = [330, 415, 523, 659], timers = []; stop = () => timers.forEach(clearTimeout);
    const later = (fn, ms) => timers.push(setTimeout(fn, ms)), f = face(), line = el('p', 'pm-plsay', 'Watch me!'); line.setAttribute('aria-live', 'polite'); stage.appendChild(f); stage.appendChild(line);
    const pads = el('div', 'pm-plpads'); stage.appendChild(pads); let seq = [], at = 0, turn = false, ended = false;
    const light = (n, ms) => { const p = pads.children[n]; p.classList.add('on'); note(TONE[n], ms, 'triangle'); later(() => p.classList.remove('on'), ms); };
    const round = () => { turn = false; at = 0; seq.push(Math.floor(R() * 4)); pads.dataset.seq = seq.join(''); score.textContent = 'Round ' + seq.length; line.textContent = 'Watch me!';
      const gap = Math.max(300, 620 - seq.length * 25); seq.forEach((n, i) => later(() => light(n, gap * 0.62), 600 + i * gap)); later(() => { turn = true; line.textContent = 'Your turn!'; }, 600 + seq.length * gap); };
    ['Purple', 'Teal', 'Pink', 'Gold'].forEach((name, n) => { const b = button('pm-plpad', '', () => {
      if (!turn || ended) return; light(n, 180); buzz(10);
      if (seq[at] !== n) { ended = true; turn = false; const got = seq.length - 1, top = best('pm-best-copy', got); buzz(50); act(f, 'pm-plouch'); later(() => { if (top) burst(); over(top ? 'New best!' : 'Oops!', `You copied ${got} in a row.` + (top || !recall('pm-best-copy', 0) ? '' : ` Your best is ${recall('pm-best-copy', 0)}.`), copy); }, 500); return; }
      if (++at === seq.length) { turn = false; act(f, 'pm-plhop'); line.textContent = any(['Yes!', 'Nice!', 'You got it!', 'Wow!']); later(round, 900); }
    }); b.setAttribute('aria-label', name); pads.appendChild(b); });
    round();
  }

  // Fireworks over whatever is showing; a tap ends them. In calm mode: words only.
  let sky = null;
  function burst() { fireworks({ ms: 1800, quiet: true }); }
  function endSky() { if (!sky) return false; cancelAnimationFrame(sky.raf); clearTimeout(sky.t); sky.box.remove(); sky = null; return true; }
  function fireworks(o) {
    o = o || {}; endSky(); const ms = o.ms || 9000, b = el('div', 'pm-works' + (o.quiet ? ' pm-worksq' : '')); document.body.appendChild(b); const me = sky = { box: b, raf: 0, t: 0 };
    if (o.words) b.appendChild(el('b', 'pm-workswords', o.words));
    if (!o.quiet) b.addEventListener('click', endSky);
    me.t = setTimeout(() => { if (sky === me) endSky(); }, ms + 1500);
    if (calm()) return;
    const cv = el('canvas'); b.prepend(cv); const g = cv.getContext('2d'), dpr = Math.min(window.devicePixelRatio || 1, 2), w = innerWidth, h = innerHeight; cv.width = w * dpr; cv.height = h * dpr; g.scale(dpr, dpr);
    const COLORS = ['#ffd25e', '#ff5fa3', '#2ee3c7', '#8b7cff', '#7ecbff', '#ff8a5c']; let up = [], bits = [], next = 0, last = 0, t = 0;
    const frame = now => {
      if (sky !== me) return; me.raf = requestAnimationFrame(frame); const dt = Math.min(0.05, (now - (last || now)) / 1000); last = now; t += dt * 1000; next -= dt;
      if (next <= 0 && t < ms - 900) { const y = h * (0.12 + R() * 0.33); up.push({ x: w * (0.15 + R() * 0.7), y: h, to: y, v: (h - y) / 0.75, c: any(COLORS) }); next = o.quiet ? 0.25 : 0.3 + R() * 0.45; }
      g.clearRect(0, 0, w, h);
      up = up.filter(r => { r.y -= r.v * dt; g.globalAlpha = 0.9; g.fillStyle = '#fff3c8'; g.fillRect(r.x - 1, r.y, 2.4, 14); if (r.y > r.to) return true;
        const n = 64, sp = 120 + R() * 110, two = any(COLORS); for (let k = 0; k < n; k++) { const a = k / n * 6.283, v = sp * (0.55 + R() * 0.5); bits.push({ x: r.x, y: r.y, vx: Math.cos(a) * v, vy: Math.sin(a) * v, a: 1, c: k % 3 ? r.c : two }); }
        note(90 + R() * 50, 260, 'triangle'); if (!o.quiet) buzz(8); return false; });
      bits = bits.filter(p => { p.a -= dt * 0.75; if (p.a <= 0) return false; p.vx *= 1 - dt * 1.1; p.vy = p.vy * (1 - dt * 1.1) + 60 * dt; p.x += p.vx * dt; p.y += p.vy * dt; g.globalAlpha = p.a; g.fillStyle = p.c; g.beginPath(); g.arc(p.x, p.y, 1.2 + p.a * 2.2, 0, 6.283); g.fill(); return true; });
    };
    me.raf = requestAnimationFrame(frame);
  }

  // New Year: the last ten seconds are counted down while the home screen is showing, then fireworks.
  // Not on at midnight: the same greeting the first time home is seen on January 1. Once a year.
  let shift = 0, waiting = 0;
  const now = () => new Date(Date.now() + shift);
  const home = () => !document.hidden && !!document.querySelector('#pm-home') && !document.querySelector('.p-page, .p-sheet, .pm-drawer, .pm-play, .p-callbar, .pm-studio') && !(window.pineSpace && pineSpace.focusing && pineSpace.focusing());
  function greet(y) { keep('pm-newyear', y); document.querySelectorAll('.pm-count').forEach(e => e.remove()); tune([523, 659, 784, 1046, 784, 1046], 160); fireworks({ words: `Happy New Year ${y}!`, ms: 12000 }); }
  function newYear() {
    clearTimeout(waiting); const d = now(), y = d.getFullYear();
    if (d.getMonth() === 0 && d.getDate() === 1) { if (recall('pm-newyear', 0) !== y && home()) greet(y); return; }
    if (d.getMonth() !== 11 || d.getDate() !== 31) return;
    const left = new Date(y + 1, 0, 1) - d;
    if (left > 10000) { waiting = setTimeout(newYear, Math.min(left - 10000, 600000)); return; }
    const n = Math.ceil(left / 1000); let c = document.querySelector('.pm-count');
    if (home()) { if (!c) { c = el('div', 'pm-count'); c.setAttribute('role', 'timer'); document.body.appendChild(c); } if (c.textContent !== String(n)) { c.textContent = n; act(c, 'pm-tick', 900); note(440, 90); buzz(15); } } else if (c) c.remove();
    waiting = setTimeout(newYear, left - (n - 1) * 1000 + 5);
  }
  document.addEventListener('visibilitychange', () => { if (!document.hidden) newYear(); });

  function open(what, hello) { ({ stars: () => stars(), rps, copy })[what] ? ({ stars: () => stars(), rps, copy })[what]() : menu(hello); }
  window.pinePlay = { open, close: () => { const front = sky && !sky.box.classList.contains('pm-worksq'); endSky(); return front || close(); }, shut: () => { endSky(); close(); }, fireworks, hooks, newYear, openNow: () => !!box,
    // For tests: { at: a date to pretend it is, stars: seconds of Star Catch }.
    debug: o => { if (o.at) { shift = new Date(o.at) - Date.now(); newYear(); } if (o.stars) stars(o.stars); } };
})();
