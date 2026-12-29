// Joy comes along: inside every app your character peeks over the top of the page (or sits in the
// middle of an empty one), reacts to what you do, and the page wears the colors of your world.
// Nothing here loops for ever: a few blinks after each touch, then the character dozes off, so an
// open app costs no drawing while nobody touches it. Off in the studio ("Joy comes along into apps").
(function () {
  // For each world: the page from top to bottom, two soft lights, and the accent the buttons and
  // tabs take. Deep enough that the grey small print stays easy to read (tests/along.mjs measures it).
  const LOOKS = {
    galaxy: { sky: ['#1e1656', '#0e0a30', '#070619'], glow: ['139 124 255', '255 95 163'], a: '139 124 255', a2: '185 176 255', a0: '124 92 255', v: '#8b7cff', v2: '#b9b0ff', grad: 'linear-gradient(135deg,#7a69f5,#4a78f0)' },
    ocean: { sky: ['#0a304c', '#07233c', '#04111e'], glow: ['46 200 240', '120 255 220'], a: '62 180 245', a2: '150 225 255', a0: '30 140 220', v: '#3eb4f5', v2: '#a5e6ff', grad: 'linear-gradient(135deg,#1580b8,#2563d8)' },
    forest: { sky: ['#123622', '#0b2517', '#05110b'], glow: ['140 230 120', '255 220 110'], a: '84 196 122', a2: '172 240 180', a0: '40 150 90', v: '#54c47a', v2: '#b6f2bd', grad: 'linear-gradient(135deg,#23834a,#12757f)' },
    sunset: { sky: ['#451a3d', '#2c1238', '#150920'], glow: ['255 170 110', '255 95 163'], a: '255 130 110', a2: '255 190 145', a0: '230 80 110', v: '#ff826e', v2: '#ffc9a0', grad: 'linear-gradient(135deg,#cf4a34,#b82c80)' },
    neon: { sky: ['#33004d', '#15001f', '#07000d'], glow: ['255 60 200', '0 240 255'], a: '255 70 210', a2: '130 235 255', a0: '170 50 255', v: '#ff46d2', v2: '#8df3ff', grad: 'linear-gradient(135deg,#bb1ea9,#6a1fff)' },
    candy: { sky: ['#3c2059', '#351d59', '#1b0f35'], glow: ['255 200 240', '190 240 255'], a: '255 140 210', a2: '255 205 240', a0: '205 90 215', v: '#ff8cd2', v2: '#ffd0ef', grad: 'linear-gradient(135deg,#c23a94,#8450dc)' },
  };
  // What the character carries in each app, and what it says the first time you open it each day.
  const APPS = {
    Clock: ['⏰', 'Tick tock!'], Calendar: ['📌', "What's the plan?"], Weather: ['🌤️', "Let's look outside!"], Notes: ['✏️', 'I brought a pencil!'],
    Calculator: ['🧮', 'Math time!'], Contacts: ['👋', 'Hi, everybody!'], Files: ['📁', 'I love tidying!'], 'Joy Store': ['🛍️', 'Ooh, shopping!'],
    Settings: ['🔧', "Let's tinker!"], Phone: ['📞', 'Who shall we call?'], Messages: ['💌', 'Any mail?'], Browser: ['🔎', "Let's explore!"],
    Search: ['🔎', "I'll help you look!"], Camera: ['📸', 'Say cheese!'], 'My plan': ['📶', ''], Writer: ['✍️', 'Once upon a time...'], Sheets: ['📊', 'I like the little boxes!'],
    Slides: ['🎬', 'Showtime!'], Photo: ['🖼️', 'Pretty!'], Vector: ['🎨', "Let's draw!"], PDF: ['📄', ''], 'Page Layout': ['📰', 'Extra, extra!'],
  };
  const SKIES = { sun: ['😎', 'So sunny!'], moon: ['🌙', 'What a clear night!'], rain: ['☂️', "Don't forget an umbrella!"], storm: ['⛈️', 'Eek, thunder!'], snow: ['⛄', 'Snow! Snow!'], fog: ['🌫️', 'Where is everything?'], cloud: ['☁️', 'So fluffy!'] };
  // Things done in an app that are worth a reaction: how it moves, what it says.
  const DID = {
    'notes.save': ['hop', 'Saved!'], 'contacts.save': ['hop', 'A new friend!'], 'clock.alarm': ['hop', "I'll wake you!"], 'clock.timer': ['hop', 'Go!'],
    'calendar.add': ['hop', "It's a date!"], 'messages.send': ['wave', 'Whoosh!'], 'sms.send': ['wave', 'Whoosh!'], 'files.mkdir': ['hop', 'Nice and tidy!'],
    'store.install': ['hop', 'Yay, a new app!'], 'store.add': ['hop', 'Yay, a new app!'], 'weather.place': ['hop', 'Found it!'], 'contacts.favorite': ['hop', ''], 'notes.pin': ['hop', ''],
    'notes.delete': ['wave', 'Bye bye!'], 'contacts.delete': ['wave', 'Bye bye!'], 'files.delete': ['wave', 'Bye bye!'], 'calendar.delete': ['wave', 'Bye bye!'],
  };
  const SUMS = { 42: 'The big answer!', 7: 'Lucky seven!', 100: 'A hundred!', 777: 'Jackpot!', 1000000: 'A million!', 0: 'Nothing at all!' };
  const DOZE = 25000;

  const kept = {};
  const recall = (k, d) => { try { const v = localStorage.getItem(k); if (v !== null) return JSON.parse(v); } catch (_) {} return k in kept ? kept[k] : d; };
  const keep = (k, v) => { kept[k] = v; try { localStorage.setItem(k, JSON.stringify(v)); } catch (_) {} };
  const on = () => recall('pm-along', true) !== false;
  const calm = () => !!(window.pineSpace && pineSpace.calm && pineSpace.calm());

  let layout = {}, el = null, dress = '', app = '', bubbles = 0, dozeT = 0, sayT = 0, wokeAt = 0;

  // The home screen's own settings: who the character is, what it wears, each screen's world.
  function know(l) { layout = l || {}; paint(); }
  const world = () => {
    const s = (layout.screens || [])[window.pineSpace && pineSpace.screen ? pineSpace.screen() : 0], t = s && s.theme;
    return LOOKS[t] ? t : 'galaxy';
  };
  function paint() {
    const w = LOOKS[world()], s = document.documentElement.style, set = (k, v) => s.setProperty('--w-' + k, v);
    w.sky.forEach((c, n) => set('sky' + n, c)); w.glow.forEach((c, n) => set('glow' + n, c));
    ['a', 'a2', 'a0', 'v', 'v2', 'grad'].forEach(k => set(k, w[k]));
  }

  function make() {
    const b = document.createElement('button');
    b.className = 'pm-along'; b.setAttribute('aria-label', 'Talk to Joy');
    b.innerHTML = '<span class="pm-alsay" aria-hidden="true"></span><span class="pm-albody" aria-hidden="true"></span><b class="pm-alprop" aria-hidden="true"></b><em class="pm-alz" aria-hidden="true">z</em>';
    return b;
  }
  function wear() {
    const id = window.pineAvatars.has(layout.avatar) ? layout.avatar : 'atom', key = id + JSON.stringify(window.pineAvatars.dressed(layout.outfit));
    if (key === dress) return;
    dress = key; el.dataset.avatar = id; el.querySelector('.pm-albody').innerHTML = window.pineAvatars.svg(id, layout.outfit);
  }
  function say(text, ms) {
    if (!el || !text || calm()) return;
    const b = el.querySelector('.pm-alsay'); b.textContent = text; el.classList.add('pm-alsaying');
    clearTimeout(sayT); sayT = setTimeout(() => el.classList.remove('pm-alsaying'), ms || 1900);
  }
  function move(kind) {
    if (!el || calm()) return;
    const c = 'pm-al' + kind; el.classList.remove('pm-alhop', 'pm-alwave', 'pm-alno'); void el.offsetWidth; el.classList.add(c);
    clearTimeout(el._m); el._m = setTimeout(() => el.classList.remove(c), 1000);
  }
  // Awake for a while after every touch; then asleep, and still.
  function wake() {
    wokeAt = Date.now();
    if (!el) return;
    if (el.classList.contains('pm-aldoze')) { el.classList.remove('pm-aldoze'); move('hop'); }
    clearTimeout(dozeT); dozeT = setTimeout(() => { if (el && el.isConnected) el.classList.add('pm-aldoze'); }, DOZE);
  }

  // After each drawing of the screen. `did`: the app action it answers, if any; `quiet`: a background refresh.
  function place(root, did, quiet) {
    const page = root.querySelector('.p-page');
    if (!page || !window.pineAvatars) { app = ''; clearTimeout(dozeT); if (el) el.remove(); return; }
    const head = page.querySelector('.p-page-top'), name = (page.querySelector('.p-page-top h2') || {}).textContent || '';
    if (!on() || !head || root.querySelector('.p-sheet, .p-oncall')) { if (el) el.remove(); app = name; return; }
    if (!el) el = make();
    wear();
    // An empty page: it sits there itself, holding the app's own picture.
    const empty = page.querySelector('.p-page-body .a-empty:not(.small) > i');
    const was = app, fresh = name !== was; app = name;
    el.classList.toggle('pm-albig', !!empty);
    if (empty) { empty.classList.add('pm-alsign'); empty.before(el); } else head.appendChild(el);
    const sky = name === 'Weather' && page.querySelector('.a-wx-hero'), sort = sky && Object.keys(SKIES).find(k => sky.classList.contains(k));
    const [prop, hello] = sort ? SKIES[sort] : APPS[name] || ['✨', ''];
    const p = el.querySelector('.pm-alprop'); if (p.textContent !== prop) p.textContent = prop;
    const count = page.querySelectorAll('.m-thread > *').length, more = quiet && !fresh && count > bubbles && bubbles > 0; bubbles = count;
    if (fresh) {
      el.classList.remove('pm-aldoze', 'pm-alsaying'); wake();
      if (!calm()) { el.classList.add('pm-alup'); clearTimeout(el._u); el._u = setTimeout(() => el.classList.remove('pm-alup'), 700); }
      const today = new Date().toDateString(), seen = recall('pm-alhello', {});
      const told = seen.day === today ? seen.apps || [] : [];
      if (hello && !told.includes(name)) { keep('pm-alhello', { day: today, apps: told.concat(name) }); setTimeout(() => { if (app === name) { move('wave'); say(hello, 2200); } }, 450); }
      return;
    }
    if (more) { wake(); move('hop'); return; }
    if (!did) return;
    const toast = root.querySelector('.p-toast'), bad = page.querySelector('.a-calc-out.err, .a-quiet.err') || (toast && /couldn.t|can.t|didn.t|not |need|first|wrong|fail/i.test(toast.textContent));
    if (did.method === 'calc.press') {
      if (!did.args || did.args.key !== '=') return;
      const w = c => ((page.querySelector('.a-calc-' + c) || page.querySelector('.a-calc-screen ' + c) || {}).textContent || '').replace(/[,\s]/g, ''), n = w('small') && !w('expr') ? w('out') : '';
      if (bad) { move('no'); say('Hmm, try again?'); } else if (n) { move('hop'); say(SUMS[n] || 'Ta-da!', 1500); }
      return;
    }
    const r = DID[did.method]; if (!r) return;
    if (bad) { move('no'); say('Oops!'); } else { move(r[0]); say(r[1]); }
  }

  // It looks where you touch.
  addEventListener('pointerdown', e => {
    if (!el || !el.isConnected) return;
    wake();
    const g = el.querySelector('.pm-pupils'); if (!g) return;
    const r = el.getBoundingClientRect(), x = e.clientX - r.left - r.width / 2, y = e.clientY - r.top - r.height / 3, d = Math.hypot(x, y) || 1;
    g.style.transform = `translate(${(x / d * 3.2).toFixed(1)}px,${(y / d * 3).toFixed(1)}px)`;
    clearTimeout(el._l); el._l = setTimeout(() => { g.style.transform = ''; }, 1600);
  }, true);
  addEventListener('input', wake, true);

  paint();
  window.pineAlong = { know, place, on, looks: LOOKS, set: v => keep('pm-along', !!v), doze: () => { if (el) el.classList.add('pm-aldoze'); }, world };
})();
