// PineOS shell bridge: taps -> actions -> app -> new HTML.
// Transport: Android exposes window.PineAndroid.post(json); iOS exposes
// webkit.messageHandlers.pine.postMessage(json). Either way the app runs the
// action off the UI thread and answers by calling pine.render(html).
(function () {
  const root = document.getElementById('pine-root');
  let dialNext = null;    // a number another app wants dialled, for when the keypad is up
  let dial = '';          // dialer digits live here; the Rust screen doesn't keep them
  let busy = false;
  let pending = null;    // which action the next render answers
  let last = null;       // the last screen drawn, to skip redraws that change nothing
  const queue = [];
  const drafts = {};      // what the user typed into the Joy settings form, kept across redraws
  let handOpen = null; // null until the owner opens or closes "Connect by hand"

  function transport(json) {
    if (window.PineAndroid) return window.PineAndroid.post(json);
    if (window.webkit && webkit.messageHandlers && webkit.messageHandlers.pine) return webkit.messageHandlers.pine.postMessage(json);
    if (window.pineTestSend) return window.pineTestSend(json);
    console.warn('PineOS: no app bridge', json);
    return false;
  }

  let called = null;   // the app button the next screen answers, for the character in the app
  function send(action) {
    if (busy) { if (action.type !== 'refresh') queue.push(action); return; }
    busy = true; pending = action.type; called = action.type === 'app_call' ? action : null;
    if (transport(JSON.stringify(action)) === false) { busy = false; pending = null; }
  }

  // Stop: the job ends before its next step. It goes around the queue the job itself is waiting in.
  const stopNow = window.PineAndroid && window.PineAndroid.stop ? () => window.PineAndroid.stop() : window.pineTestStop ? () => window.pineTestStop() : null;
  let stopSoon = 0;
  function stopButton(dots) {
    if (!stopNow || !dots || !dots.isConnected || dots.querySelector('.p-stop')) return;
    const b = document.createElement('button');
    b.className = 'p-stop'; b.textContent = 'Stop';
    b.addEventListener('click', e => { e.stopPropagation(); b.disabled = true; b.textContent = 'Stopping…'; stopNow(); });
    dots.appendChild(b);
  }
  // A step of the job in progress ("Text Mom…"): listed under "Thinking…", the newest one live.
  function step(text) {
    const dots = root.querySelector('.p-chat .p-dots');
    if (!dots || !text) return;
    if (!dots.querySelector('.p-steps')) { dots.textContent = 'Working on it…'; const l = document.createElement('ol'); l.className = 'p-steps'; dots.appendChild(l); }
    const list = dots.querySelector('.p-steps');
    list.querySelectorAll('li').forEach(li => li.classList.add('done'));
    const li = document.createElement('li'); li.textContent = text; list.appendChild(li);
    stopButton(dots);
    const chat = root.querySelector('.p-chat'); if (chat) chat.scrollTop = chat.scrollHeight;
  }

  function thinking(you) {
    const chat = root.querySelector('.p-chat');
    if (!chat) return;
    // A JoyCreate pairing code holds a key: never put it on screen.
    if (you && you.indexOf('joy://pair') >= 0) you = '📷 Scanned the code from JoyCreate';
    if (you) { const d = document.createElement('div'); d.className = 'p-msg you'; d.textContent = you; chat.appendChild(d); }
    const t = document.createElement('div'); t.className = 'p-msg joy p-dots'; t.textContent = 'Thinking…'; chat.appendChild(t);
    // One big Stop while Joy works (it shows once she has been at it for a moment, or a step has started).
    clearTimeout(stopSoon); stopSoon = setTimeout(() => stopButton(t), 2500);
    chat.scrollTop = chat.scrollHeight;
    root.querySelectorAll('.p-confirm').forEach(c => c.remove());
  }

  function clock() {
    const d = new Date();
    const time = d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }).replace(/\s?[AP]M$/i, '');
    const date = d.toLocaleDateString([], { weekday: 'long', month: 'long', day: 'numeric' });
    root.querySelectorAll('.p-status > span:first-child').forEach(s => s.textContent = time);
    const h = root.querySelector('.p-clock h1'); if (h) h.textContent = time;
    const p = root.querySelector('.p-clock p'); if (p) p.textContent = date;
  }

  function showDial() {
    const n = root.querySelector('.p-number');
    if (!n) { dial = ''; return; }
    if (dialNext) { if (Date.now() - dialNext.at < 8000) dial = dialNext.number; dialNext = null; }
    if (dial) n.textContent = dial;
    // All digits deleted: the hint comes back here (a redraw is skipped while a finger is down).
    else if (!n.querySelector('.p-hint')) n.innerHTML = '<span class="p-hint">' + 'Enter a number' + '</span>';
    const pad = root.querySelector('.p-dialer'), call = root.querySelector('.p-dialer .p-call');
    if (call) call.disabled = !dial && !pad.dataset.last;
    matches(pad);
  }

  // Who the digits typed so far could be: part of a number, or a name spelled on the keys.
  const KEYS = ['', '', 'abc', 'def', 'ghi', 'jkl', 'mno', 'pqrs', 'tuv', 'wxyz'];
  const onKeys = s => [...s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '')].map(c => { const k = KEYS.findIndex(l => l.includes(c)); return k > 0 ? k : /\d/.test(c) ? c : ' '; }).join('');
  let people = { from: null, list: [] };
  function matches(pad) {
    const box = pad && pad.querySelector('.p-match');
    if (!box) return;
    const typed = dial.replace(/\D/g, '');
    if (people.from !== pad.dataset.people) { let list = []; try { list = JSON.parse(pad.dataset.people || '[]'); } catch (_) {} people = { from: pad.dataset.people, list: list.map(p => ({ ...p, digits: p.number.replace(/\D/g, ''), keys: ' ' + onKeys(p.name) })) }; }
    const hit = typed.length < 2 ? null : people.list.find(p => p.keys.includes(' ' + typed)) || people.list.find(p => p.digits.includes(typed));
    box.textContent = '';
    if (!hit) return;
    const b = document.createElement('button'), n = document.createElement('b'), s = document.createElement('span');
    b.className = 'p-hit'; b.dataset.number = hit.number; n.textContent = hit.name; s.textContent = hit.number;
    b.setAttribute('aria-label', 'Call ' + hit.name);
    b.append(n, s); box.append(b);
  }

  // Home screens: the app writes every tile into one grid; this lays them out over the
  // owner's screens and groups (home.rs), which swipe sideways.
  let faceNext = null;    // a tile just added or moved: Joy Space turns to show it
  let curPage = 0, openGroup = null, groups = {}, offset = 0, seenToday = false, goPage = () => {};
  function keyOf(b) {
    if (b.dataset.pkg) return 'pkg:' + b.dataset.pkg;
    if (b.dataset.app) return 'app:' + b.dataset.app;
    if (b.dataset.args) { try { return 'web:' + JSON.parse(b.dataset.args).id; } catch (_) {} }
    return null;
  }
  function showGroup(name) {
    const old = root.querySelector('.pm-gsheet'); if (old) old.remove();
    const members = groups[name];
    if (!members || !members.length) { openGroup = null; return; }
    openGroup = name;
    const sheet = document.createElement('div'); sheet.className = 'pm-gsheet';
    const scrim = document.createElement('button'); scrim.className = 'pm-gscrim'; scrim.setAttribute('aria-label', 'Close group');
    const box = document.createElement('div'); box.className = 'pm-gbox p-glass';
    const title = document.createElement('b'); title.textContent = name;
    const grid = document.createElement('div'); grid.className = 'pm-ggrid';
    members.forEach(t => grid.appendChild(t));
    box.appendChild(title); box.appendChild(grid); sheet.appendChild(scrim); sheet.appendChild(box);
    root.appendChild(sheet);
    drawer();
  }
  function arrange() {
    const holder = root.querySelector('#pm-home'), apps = root.querySelector('.p-apps');
    groups = {};
    if (!holder || !apps) { openGroup = null; root.classList.remove('pm-on-today'); return; }
    let layout; try { layout = JSON.parse(holder.dataset.layout); } catch (_) { return; }
    if (window.pineAlong) pineAlong.know(layout);
    const tiles = {}, order = [], used = {}, hidden = new Set(layout.hidden || []);
    // Tiles the owner took off the home screen go (All apps still has them).
    Array.from(apps.children).forEach(b => { const k = keyOf(b); if (k && hidden.has(k)) { b.remove(); return; } if (k) { tiles[k] = b; order.push(k); b.dataset.key = k; } });
    const pages = (layout.pages && layout.pages.length ? layout.pages : [[]]).map(slots => {
      const pg = document.createElement('div'); pg.className = 'pm-page';
      slots.forEach(s => {
        if (typeof s === 'string') { if (tiles[s] && !used[s]) { used[s] = 1; pg.appendChild(tiles[s]); } return; }
        const members = (s.items || []).filter(k => tiles[k] && !used[k]);
        if (!members.length) return;
        members.forEach(k => { used[k] = 1; });
        groups[s.name] = members.map(k => tiles[k]);
        const g = document.createElement('button'); g.className = 'p-app pm-group'; g.dataset.group = s.name; g.dataset.key = 'group:' + s.name; g.dataset.count = members.length;
        const icon = document.createElement('i');
        members.slice(0, 4).forEach(k => { const i = tiles[k].querySelector('i'); if (i) icon.appendChild(i.cloneNode(true)); });
        const label = document.createElement('span'); label.textContent = s.name;
        g.appendChild(icon); g.appendChild(label); pg.appendChild(g);
      });
      return pg;
    });
    // The rundown is the screen to the left of the first one; the phone starts on the apps.
    const today = root.querySelector('#pm-today');
    offset = 0;
    if (today) {
      const pg = document.createElement('div'); pg.className = 'pm-page pm-today';
      while (today.firstChild) pg.appendChild(today.firstChild);
      today.remove();
      pages.unshift(pg); offset = 1;
      if (!seenToday) { seenToday = true; curPage = 1; }
    }
    // Tiles the owner never moved (and new ones) are on the first screen, in the app's order.
    const first = pages[offset], moved = Array.from(first.children);
    order.forEach(k => { if (!used[k]) first.appendChild(tiles[k]); });
    moved.forEach(t => first.appendChild(t));
    while (pages.length > offset + 1 && !pages[pages.length - 1].children.length) pages.pop();
    // Joy Space (space.js): every screen's tiles float in one space around ATOM.
    let space = null;
    classicNow = !!layout.classic;
    playCue(holder);
    if (window.pineSpace && !classicNow) try {
      const glance = {};
      root.querySelectorAll('.p-glance .p-chip[data-open]').forEach(c => { glance[c.dataset.open] = c.textContent.trim(); });
      // Hold and drag in the space: the app's menu, a move to another screen, or new places.
      pineSpace.act = a => { if (a.type === 'home_move') faceNext = a.key; send(a); };
      let cue = null; try { cue = holder.dataset.cue ? JSON.parse(holder.dataset.cue) : null; } catch (_) {}
      let news = {}; try { news = JSON.parse(holder.dataset.news || '{}'); } catch (_) {}
      const built = pineSpace.build(pages.slice(offset).map(p => Array.from(p.children)), glance,
        { spots: layout.spots || {}, screens: layout.screens || [], avatar: layout.avatar || 'atom', outfit: layout.outfit || {}, cue, news, atom: +(holder.dataset.atom || 0), garden: layout.garden || [], visit: holder.dataset.visit || '' });
      pages.splice(offset, pages.length - offset, built);
      space = built;
      const screen = apps.closest('.p-screen'), status = screen && screen.querySelector('.p-status');
      if (screen) screen.classList.add('pm-spacey');
      if (status) status.insertAdjacentElement('afterend', pineSpace.header(space._kinds, offset === 1));
      pineSpace.askBar(root); pineSpace.dock(root);
      if (faceNext) { const k = faceNext; faceNext = null; requestAnimationFrame(() => pineSpace.face(k)); }
      // All apps is a button on the bar now, not the handle above the dock.
      root.querySelectorAll('.pm-all:not(.pm-schip)').forEach(b => b.remove());
    } catch (err) {
      // Joy Space couldn't be drawn: say why on the home screen, and keep the plain screens.
      space = null;
      const n = document.createElement('p'); n.className = 'pm-spaceerr';
      n.textContent = "Joy Space couldn't start: " + ((err && (err.name + ': ' + err.message + ' ' + String(err.stack || '').split('\n').slice(1, 3).join(' '))) || err);
      apps.insertAdjacentElement('beforebegin', n);
      if (pages[offset] && pages[offset].classList.contains('pm-spacepage')) {
        const pg = document.createElement('div'); pg.className = 'pm-page';
        pages[offset].querySelectorAll('.p-app').forEach(t => { t.removeAttribute('style'); pg.appendChild(t); });
        pages[offset] = pg;
      }
    }
    const pager = document.createElement('div'); pager.className = 'pm-pager';
    const track = document.createElement('div'); track.className = 'pm-track';
    pages.forEach(p => track.appendChild(p));
    pager.appendChild(track);
    apps.textContent = ''; apps.appendChild(pager); apps.classList.add('pm-paged');
    curPage = Math.max(0, Math.min(curPage, pages.length - 1));
    const dots = document.createElement('div'); dots.className = 'pm-dots';
    if (pages.length > 1) pages.forEach((_, n) => { const d = document.createElement('button'); d.className = 'pm-dot'; d.dataset.page = n; d.setAttribute('aria-label', 'Screen ' + (n + 1)); d.appendChild(document.createElement('i')); dots.appendChild(d); });
    // The way in to more screens and groups, where the owner looks for it.
    const add = document.createElement('button'); add.className = 'pm-dotadd'; add.setAttribute('aria-label', 'Add a screen or a group'); add.textContent = '+';
    dots.appendChild(add);
    // Back to Joy Space, in plain sight (it is also in the + menu).
    if (window.pineSpace && classicNow) { const sw = document.createElement('button'); sw.className = 'pm-edit-style pm-backspace'; sw.dataset.classic = '0'; sw.textContent = '✨ Joy Space'; dots.appendChild(sw); }
    apps.insertAdjacentElement('afterend', dots);
    // Screens move by transform, driven from the touch handlers below (the web view's own
    // sideways scrolling never started on the phone).
    const show = (animate, dragPx) => {
      track.classList.toggle('go', !!animate);
      track.style.transform = 'translate3d(calc(' + (-curPage * 100) + '% + ' + (dragPx || 0) + 'px),0,0)';
      Array.from(dots.querySelectorAll('.pm-dot')).forEach((d, n) => d.classList.toggle('on', n === curPage));
      root.classList.toggle('pm-on-today', offset === 1 && curPage === 0);
      root.querySelectorAll('.pm-stab').forEach(t => t.classList.toggle('on', (t.dataset.tab === 'today') === (offset === 1 && curPage === 0)));
      if (space && curPage === offset && space._place) space._place();
    };
    pager._count = pages.length;
    pager._show = show;
    goPage = n => { curPage = Math.max(0, Math.min(n, pages.length - 1)); show(true); };
    show(false);
    openGroup = holder.dataset.open || null;
    if (openGroup) showGroup(openGroup);
    editUi();
  }

  // A game or fireworks Joy was asked for: shown once, over Joy Space or the regular screens.
  let playSeq = 0;
  function playCue(holder) {
    if (!window.pinePlay) return;
    let c = null; try { c = JSON.parse(holder.dataset.cue || 'null'); } catch (_) {}
    if (!c || c.seq <= playSeq || Date.now() - c.seq > 120000) return;
    playSeq = c.seq;
    if (c.play) setTimeout(() => pinePlay.open(c.play, c.hello), 150);
    if (c.fireworks) setTimeout(() => pinePlay.fireworks({ words: c.words || '' }), 150);
  }

  // What sits over the home screen by itself (the + menu, Dress up, a photo, a postcard, a game).
  // Android's Back and Home close it. True if something was open.
  function closeOver() {
    let any = !!(window.pinePlay && pinePlay.close());
    document.querySelectorAll('.pm-studio, .pm-lightbox, .pm-postcard').forEach(e => { e.remove(); any = true; });
    if (editing || picking) { editing = false; picking = null; editUi(); any = true; }
    return any;
  }

  // "+" beside the screen dots: add a screen or make a group by tapping an app.
  let editing = false, picking = null;
  // The owner chose the regular screens over Joy Space (home.json `classic`).
  let classicNow = false;
  function editUi() {
    root.querySelectorAll('.pm-edit, .pm-pick').forEach(el => el.remove());
    root.classList.toggle('pm-picking', !!picking);
    if (!root.querySelector('#pm-home')) { editing = false; picking = null; root.classList.remove('pm-picking'); return; }
    if (editing) {
      const m = document.createElement('div'); m.className = 'pm-menu pm-edit';
      m.innerHTML = '<button class="pm-mscrim pm-editx" aria-label="Close"></button><div class="pm-msheet p-glass"><b>Your home screen</b>' +
        '<button class="pm-all pm-edit-add primary">Add an app</button><button class="pm-edit-screen">Add a screen</button><button class="pm-edit-group">Make a group</button>' +
        (window.pineSpace && !classicNow ? '<button class="pm-edit-studio">Avatar, world and name</button>' : '') +
        (window.pineSpace ? (classicNow ? '<button class="pm-edit-style" data-classic="0">✨ Use Joy Space</button>' : '<button class="pm-edit-style" data-classic="1">Use the regular screen</button>') : '') +
        (window.pinePlay ? '<button class="pm-plopen">🎮 Play with Joy</button>' : '') +
        '<p class="pm-etip">Any time: press and hold an app, then drag it where you want it (onto a door for another screen). Let go without moving for more: groups, or take it off.</p>' +
        '<button class="pm-editx">Close</button></div>';
      root.appendChild(m);
    }
    if (picking) {
      const p = document.createElement('div'); p.className = 'pm-pick p-glass';
      const t = document.createElement('span'); t.textContent = picking === 'screen' ? 'Tap the app to put on a new screen.' : 'Tap an app to start a group with.';
      const x = document.createElement('button'); x.className = 'pm-pickx'; x.textContent = 'Cancel';
      p.appendChild(t); p.appendChild(x); root.appendChild(p);
    }
  }

  // "All apps" drawer: the phone's own app icons, fetched once each, and the search box.
  const icons = {}, siteIcons = {};
  // An app's logo over its tile's letter or symbol.
  function paintIcon(el, src) {
    if (!src) return;
    const st = el.style;
    st.setProperty('background-image', 'url("' + src.replace(/"/g, '%22') + '")', 'important');
    st.setProperty('background-size', 'cover', 'important'); st.setProperty('background-position', 'center', 'important');
    st.setProperty('background-repeat', 'no-repeat', 'important'); st.setProperty('background-color', 'transparent', 'important');
    el.classList.add('has');
  }
  // Sites whose logo the phone is still asked for (host -> address), all in one ask.
  let siteAsk = {}, siteAskT = 0, siteRound = 0;
  const siteFound = (host, src) => {
    siteIcons[host] = src;
    root.querySelectorAll('i[data-site]').forEach(x => {
      let h = ''; try { h = new URL(x.dataset.site).host; } catch (_) {}
      if (h === host && !x.classList.contains('has') && !(x.dataset.icon && icons[x.dataset.icon])) paintIcon(x, src);
    });
  };
  // Without the phone's help (a build with no internet): the site's usual icon files.
  const siteGuess = host => {
    const tries = [`https://${host}/apple-touch-icon.png`, `https://${host}/favicon.ico`];
    const next = () => {
      const src = tries.shift();
      if (!src) return setTimeout(() => { if (!siteIcons[host]) delete siteIcons[host]; }, 600000);
      const img = new Image();
      img.onload = () => { if (img.naturalWidth >= 16) siteFound(host, src); else next(); };
      img.onerror = next;
      img.src = src;
    };
    next();
  };
  function askSites() {
    const ask = siteAsk; siteAsk = {};
    const hosts = Object.keys(ask); if (!hosts.length) return;
    if (!(window.pine && window.pine.blob)) return hosts.forEach(siteGuess);
    window.pine.blob({ what: 'siteicons', urls: hosts.map(h => ask[h]) }).then(r => {
      const got = (r && r.icons) || {}, wait = [];
      hosts.forEach(h => {
        const v = got[ask[h]];
        if (typeof v === 'string' && v.startsWith('data:image/')) siteFound(h, v);
        else if (v === 'wait' && siteRound < 6) wait.push(h);
        else siteGuess(h);
      });
      if (wait.length) { wait.forEach(h => { siteAsk[h] = ask[h]; }); siteRound++; clearTimeout(siteAskT); siteAskT = setTimeout(askSites, 1500 * siteRound); }
      else siteRound = 0;
    }).catch(() => hosts.forEach(siteGuess));
  }
  let sharedEnd = false; // a request started from the rundown: the caret goes after it
  let shared = null;     // text another app shared with Joy, waiting for the message box
  function drawer() {
    const d = root.querySelector('.pm-drawer');
    if (!d) delete drafts['pm-appsearch'];
    else {
      const q = (drafts['pm-appsearch'] || '').trim().toLowerCase();
      let shown = 0;
      d.querySelectorAll('.pm-aapp').forEach(b => { b.hidden = !!q && !b.dataset.name.includes(q); if (!b.hidden) shown++; });
      d.querySelectorAll('.pm-sapp').forEach(b => { b.hidden = !!q && !b.dataset.name.includes(q); if (!b.hidden) shown++; });
      const none = d.querySelector('.pm-nomatch'); if (none) none.hidden = shown > 0 || !q;
      const tip = d.querySelector('.pm-dtip'); if (tip) tip.hidden = !!q;
      const get = d.querySelector('.pm-getapp'); if (get) get.textContent = q && !shown ? 'Get "' + (drafts['pm-appsearch'] || '').trim() + '" from Google Play' : 'Get more apps from Google Play';
    }
    // A website app's own logo. The phone looks on the site's page for the icons it names
    // (touch icons, its app manifest), keeps the best one and hands it over as data; while it
    // looks, ask again in a little while. Without that (a build with no internet), the page
    // tries the site's /apple-touch-icon.png and /favicon.ico itself.
    const paintHost = (host, src) => root.querySelectorAll('i[data-site]').forEach(x => {
      let h = ''; try { h = new URL(x.dataset.site).host; } catch (_) {}
      if (h === host && !x.classList.contains('has') && !(x.dataset.icon && icons[x.dataset.icon])) paint(x, src);
    });
    function siteIcon(el) {
      let host = ''; try { host = new URL(el.dataset.site).host; } catch (_) { return; }
      if (!host) return;
      const p = el.dataset.icon;
      if (host in siteIcons) { if (!el.classList.contains('has') && !(p && icons[p]) && siteIcons[host]) paint(el, siteIcons[host]); return; }
      siteIcons[host] = '';
      siteAsk[host] = el.dataset.site;
      clearTimeout(siteAskT); siteAskT = setTimeout(askSites, 300);
    }
    const paint = paintIcon;
    const todo = [];
    // Web apps keep their brand: the icon the phone's own app has (below), else their website's icon.
    root.querySelectorAll('i[data-site]').forEach(el => siteIcon(el));
    // Icons in the drawer and on the home screen's pinned apps.
    root.querySelectorAll('i[data-icon]').forEach(el => { const p = el.dataset.icon; if (!p) return; if (p in icons) paint(el, icons[p]); else todo.push(el); });
    if (!todo.length || !window.PineAndroid || !window.PineAndroid.icon) return;
    // A few at a time, so the drawer opens at once and the icons fill in.
    (function next() {
      for (let n = 0; n < 6 && todo.length; n++) {
        const el = todo.shift(), p = el.dataset.icon;
        if (!(p in icons)) { try { icons[p] = window.PineAndroid.icon(p) || ''; } catch (_) { icons[p] = ''; } }
        if (el.isConnected) paint(el, icons[p]);
      }
      if (todo.length) setTimeout(next, 0);
    })();
  }

  // Called by the app with the new screen.
  let fingerDown = false, fingerUp = 0;
  addEventListener('touchstart', () => { fingerDown = true; }, { passive: true, capture: true });
  for (const t of ['touchend', 'touchcancel']) addEventListener(t, e => { if (!e.touches.length) { fingerDown = false; fingerUp = Date.now(); } }, { passive: true, capture: true });
  // The mouse too (and a pen): a held or dragged app in Joy Space must not be redrawn away.
  let mouseDown = 0;
  addEventListener('pointerdown', e => { if (e.pointerType !== 'touch') mouseDown = Date.now(); }, { passive: true, capture: true });
  for (const t of ['pointerup', 'pointercancel']) addEventListener(t, e => { if (e.pointerType !== 'touch' && mouseDown) { mouseDown = 0; fingerUp = Date.now(); } }, { passive: true, capture: true });
  // Held longer than half a minute: a lost button-up, not a hand on the screen.
  const holding = () => fingerDown || (mouseDown && Date.now() - mouseDown < 30000);

  // All apps still rolling after a flick: a redraw would stop it dead.
  let rolled = 0;
  addEventListener('scroll', e => { if (e.target.classList && e.target.classList.contains('pm-dgrid')) rolled = Date.now(); }, { passive: true, capture: true });

  let listTop = 0;   // where the list in Messages was when a conversation opened
  const blobWait = [];   // pine.blob asks waiting for their answer, in order
  window.pine = {
    render(html) {
      if (html.charCodeAt(0) === 1) {
        // Data the page asked for (marked with \u0001), not a new screen.
        pending = null; busy = false;
        let v; try { v = JSON.parse(html.slice(1)); } catch (_) { v = { error: 'The app sent something unreadable' }; }
        const w = blobWait.shift(); if (w) w(v);
        if (queue.length) send(queue.shift());
        return;
      }
      // A screen the app sent by itself (back from the file picker, onResume)
      // while a pine.blob ask is out: draw it, and keep waiting for the data.
      const waitingBlob = pending === 'blob';
      const answered = waitingBlob ? null : pending;
      const quiet = pending === 'refresh'; pending = null;
      // A background refresh that changes nothing must not touch the page:
      // redrawing would drop the scroll position and bring the keyboard back.
      if (quiet && html === last) { clock(); busy = false; if (queue.length) send(queue.shift()); return; }
      // Nor while a finger is down or has just lifted: swapping the page then loses the tap.
      if (quiet && (holding() || Date.now() - fingerUp < 400 || Date.now() - rolled < 250)) { clock(); busy = false; if (queue.length) send(queue.shift()); return; }
      last = html;
      const oldChat = root.querySelector('.p-chat');
      const chatTop = oldChat ? oldChat.scrollTop : 0;
      const reading = quiet && oldChat && oldChat.scrollHeight - oldChat.scrollTop - oldChat.clientHeight > 40;
      const input = root.querySelector('#joy-input');
      const draft = input ? input.value : '';
      const focused = input && document.activeElement === input;
      const a = document.activeElement;
      const kept = a && root.contains(a) && a.id ? { id: a.id, start: a.selectionStart, end: a.selectionEnd } : null;
      const scroller = root.querySelector('.p-page-body');
      const scrollTop = scroller ? scroller.scrollTop : 0;
      const apps = root.querySelector('.pm-dgrid'), appsTop = apps ? apps.scrollTop : 0;
      // A conversation in Messages: opens at its newest message and stays there as more come,
      // unless the owner scrolled up to read. Going back, the list is where it was.
      const talk = root.querySelector('.m-thread'), talkId = talk ? talk.dataset.thread : null;
      const atEnd = scroller && scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 60;
      const appDrafts = window.pineApps ? window.pineApps.save(root) : null;
      const oldPage = root.querySelector('.p-page'), oldScreen = quiet ? null : root.querySelector(':scope > .p-screen'), wasHome = !!root.querySelector('#pm-home');
      if (oldScreen) oldScreen.remove();
      root.innerHTML = html;
      fly(oldPage, oldScreen, wasHome, quiet);
      if (window.pineApps) window.pineApps.restore(root, appDrafts);
      const body = root.querySelector('.p-page-body'); if (body) body.scrollTop = scrollTop;
      const talkNow = root.querySelector('.m-thread');
      if (body && talkNow) {
        if (talkNow.dataset.thread !== talkId) { if (!talkId) listTop = scrollTop; body.scrollTop = body.scrollHeight; }
        else if (atEnd) body.scrollTop = body.scrollHeight;
      } else if (body && talkId) body.scrollTop = root.querySelector('.m-row') ? listTop : 0;
      const again = root.querySelector('#joy-input');
      // The keyboard comes up when the owner taps the box, not by itself (the mic is right there).
      if (again) { again.value = draft; if (focused) again.focus(); }
      // Opened by a tap where the box now is: the tap must not land in it and raise the keyboard.
      if (again && !input && shared === null) { again.readOnly = true; again.blur(); setTimeout(() => { again.readOnly = false; }, 450); }
      if (again && shared !== null) { again.value = shared; shared = null; again.focus(); const at = sharedEnd ? again.value.length : 0; sharedEnd = false; try { again.setSelectionRange(at, at); } catch (_) {} }
      const chat = root.querySelector('.p-chat'); if (chat) chat.scrollTop = reading ? chatTop : chat.scrollHeight;
      for (const id in drafts) { const el = root.querySelector('#' + id); if (el) el.value = drafts[id]; else delete drafts[id]; }
      // "Connect by hand" in Settings stays open across redraws once opened.
      if (handOpen !== null) { const h = root.querySelector('.pm-hand'); if (h) h.open = handOpen; }
      if (kept && kept.id && kept.id !== 'joy-input') { const el = root.querySelector('#' + kept.id); if (el) { el.focus(); try { el.setSelectionRange(kept.start, kept.end); } catch (_) {} } }
      clock(); showDial(); arrange(); drawer();
      // Someone is calling: the game gets out of the way.
      if (window.pinePlay) { if (root.querySelector('.p-callbar.ringing')) pinePlay.shut(); pinePlay.newYear(); }
      // All apps was open already: it stays where the owner scrolled to, and doesn't slide in again.
      const appsNow = apps && root.querySelector('.pm-dgrid');
      if (appsNow) { appsNow.closest('.pm-drawer').style.animation = 'none'; appsNow.scrollTop = appsTop; }
      if (window.pineSpace) try { pineSpace.joyFace(root); } catch (_) {}
      if (window.pineAlong) try { pineAlong.place(root, answered === 'app_call' ? called : null, quiet); } catch (_) {}
      voice.after(answered);
      if (waitingBlob) { pending = 'blob'; return; }
      busy = false;
      if (queue.length) send(queue.shift());
    },
    send,
    // Android's Back and Home buttons: a picture on the whole screen closes first.
    back() { if (!(window.pineApps && window.pineApps.closeViewer()) && !closeOver()) send({ type: 'back' }); },
    home() { if (window.pineApps) window.pineApps.closeViewer(); closeOver(); if (root.querySelector('.p-page, .p-sheet, .pm-drawer, .pm-gsheet, .pm-mscrim')) { voice.closed(); send({ type: 'home' }); } },
    // Asks the app for data (pdf.js, a PDF's bytes); resolves with its JSON answer.
    blob: a => new Promise(res => { blobWait.push(res); send(Object.assign({}, a, { type: 'blob' })); }),
    ask: (text, quiet) => ask(text, quiet),
    step,
    // A phone number tapped in another app: on the keypad, for the owner to call.
    dial(number) { dialNext = number ? { number, at: Date.now() } : null; this.home(); send({ type: 'open', app: 'phone' }); send({ type: 'app_call', method: 'phone.tab', args: { tab: 'keypad' } }); },
    // Another app shared text or a link with Joy: open Joy with it in the message box.
    shared(text) { shared = String(text); send({ type: 'open_joy' }); },
  };

  function ask(spoken, quiet) {
    const i = root.querySelector('#joy-input');
    const text = typeof spoken === 'string' ? spoken.trim() : i ? i.value.trim() : '';
    if (typeof spoken !== 'string') voice.typed();
    if (quiet) voice.quietAsk();
    if (!text) return;
    if (i) i.value = '';
    thinking(text);
    send({ type: 'ask', text, here: window.pineSpace ? pineSpace.screen() : 0, quiet: !!quiet, aloud: voice.aloud() });
  }

  // Talking to Joy, like Siri: tap the mic to speak, Joy answers out loud.
  // The app does the listening and the speaking (Android: Voice.kt) and
  // reports back through pineVoice.event(...). Calls and texts are never
  // confirmed by voice: Joy says to tap Yes, and the Yes button stays the only way.
  const voice = (() => {
    const native = window.PineAndroid && window.PineAndroid.voice ? c => window.PineAndroid.voice(JSON.stringify(c))
      : window.webkit && webkit.messageHandlers && webkit.messageHandlers.voice ? c => webkit.messageHandlers.voice.postMessage(JSON.stringify(c))
      : window.pineTestVoice ? c => window.pineTestVoice(JSON.stringify(c))
      : null;
    // `space`: talking to the character in Joy Space (tap it once): no chat box, it listens and answers out loud.
    const st = { speak: true, wake: false, over: true, available: !!native, listening: false, talking: false, turn: false, voices: null, voice: '', asked: false, space: false, said: '', heardAt: 0 };
    // The phone's own voice can say an answer a sentence at a time, as it arrives (Android: Voice.kt `part`).
    const early = !!(window.PineAndroid && window.PineAndroid.voice) || !!window.pineTestEarly;
    const inSpace = () => st.space && !root.querySelector('.p-sheet');
    const bubble = (text, ms) => { if (window.pineSpace && pineSpace.say) pineSpace.say(text, ms, true); };
    const MIC = 'M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3';
    const SPEAKER = 'M4 9v6h4l5 4V5L8 9H4zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11';
    const svg = d => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="${d}"/></svg>`;
    const say = c => native && native(c);

    function decorate() {
      document.documentElement.classList.toggle('pm-space-listening', st.listening && inSpace());
      if (!st.available) return;
      const compose = root.querySelector('.p-compose');
      if (compose && !compose.querySelector('.p-mic')) {
        const m = document.createElement('button');
        m.className = 'p-mic'; m.innerHTML = svg(MIC);
        compose.insertBefore(m, compose.querySelector('button'));
      }
      const head = root.querySelector('.p-sheet header');
      if (head && !head.querySelector('.p-voice-opts')) {
        const o = document.createElement('div');
        o.className = 'p-voice-opts';
        o.innerHTML = `<button class="p-heyjoy">Hey Joy</button><button class="p-speaker">${svg(SPEAKER)}</button>`;
        head.insertBefore(o, head.querySelector('.p-close'));
      }
      const mic = root.querySelector('.p-mic');
      if (mic) { mic.classList.toggle('on', st.listening); mic.setAttribute('aria-label', st.listening ? 'Stop listening' : 'Talk to Joy'); }
      const sp = root.querySelector('.p-speaker');
      if (sp) { sp.classList.toggle('on', st.speak); sp.setAttribute('aria-label', st.speak ? 'Spoken replies on' : 'Spoken replies off'); sp.setAttribute('aria-pressed', st.speak); }
      const hj = root.querySelector('.p-heyjoy');
      if (hj) { hj.classList.toggle('on', st.wake); hj.setAttribute('aria-pressed', st.wake); }
      // Settings > Joy · World AI: which voice Joy talks with.
      const form = root.querySelector('.pm-form');
      if (form && native) {
        if (!st.voices && !st.asked) { st.asked = true; say({ do: 'voices' }); }
        let pick = form.querySelector('#joy-voice');
        if (!pick) {
          const l = document.createElement('label');
          l.className = 'pm-voice';
          l.textContent = "Joy's voice";
          pick = document.createElement('select'); pick.id = 'joy-voice';
          l.appendChild(pick);
          const btns = form.querySelector('.pm-btns');
          form.insertBefore(l, btns || null);
        }
        const list = st.voices || [{ id: '', label: 'Joanna (from your PC, like CRM calls)' }];
        if (pick.options.length !== list.length) {
          pick.innerHTML = '';
          for (const v of list) { const o = document.createElement('option'); o.value = v.id; o.textContent = v.label; pick.appendChild(o); }
        }
        pick.value = st.voice;
        // Start talking while Joy is speaking and she stops to listen (Android).
        if (early && !form.querySelector('#joy-over')) {
          const l = document.createElement('label');
          l.className = 'pm-voice pm-over';
          l.innerHTML = '<input type="checkbox" id="joy-over"> Stop and listen when I talk over Joy';
          form.insertBefore(l, form.querySelector('.pm-btns') || null);
        }
        const over = form.querySelector('#joy-over'); if (over) over.checked = st.over;
      }
      const input = root.querySelector('#joy-input');
      if (input) input.placeholder = st.listening ? 'Listening…' : 'Message Joy';
      root.classList.toggle('p-listening', st.listening);
    }

    // What Joy said since the last thing you said, ready to read aloud.
    function reply() {
      const msgs = [...root.querySelectorAll('.p-chat .p-msg')];
      let i = msgs.length; while (i > 0 && !msgs[i - 1].classList.contains('you')) i--;
      const text = msgs.slice(i).filter(m => m.classList.contains('joy') && !m.classList.contains('p-dots'))
        .map(m => { const c = m.cloneNode(true); c.querySelectorAll('button, .p-confirm').forEach(x => x.remove()); return c.textContent.trim(); })
        .join(' ').replace(/https?:\/\/\S+/g, 'the link on screen');
      return root.querySelector('.p-confirm') ? text + ' Tap Yes on the screen if you want me to go ahead.' : text;
    }

    function talking(on) { document.documentElement.classList.toggle('pm-joy-talking', !!on); }
    function listen() { if (!st.available) return; unfill(); st.listening = true; say({ do: 'listen' }); decorate(); }
    function stop() { st.listening = false; say({ do: 'stop' }); decorate(); }
    // Asked out loud and the answer takes a moment: Joy says something short first (quick.js), and
    // the answer waits for her to finish the phrase. Never for a typed question.
    const fill = { timer: 0, saying: false, then: null };
    function unfill() { clearTimeout(fill.timer); fill.saying = false; fill.then = null; }
    function fillIn(said) {
      unfill();
      const q = window.pineQuick;
      if (!q || !st.speak || !/^en/i.test(navigator.language || 'en')) return;
      const go = again => {
        const text = st.turn && st.speak && !st.listening && !fill.saying && q.pick(said, again);
        if (!text) return;
        fill.saying = true;
        if (inSpace()) bubble(text, 6000);
        say({ do: 'speak', text, fill: true });
        fill.timer = setTimeout(() => { fill.saying = false; go(true); }, q.still);
      };
      fill.timer = setTimeout(() => go(false), q.wait);
    }
    function speakUp(text) {
      const out = () => { unfill(); st.talking = true; say({ do: 'speak', text }); };
      if (!fill.saying) return out();
      clearTimeout(fill.timer);
      // If the phone never says the phrase is over, the answer comes anyway.
      fill.then = out; fill.timer = setTimeout(out, 5000);
    }
    function idle() { unfill(); st.listening = false; st.turn = false; decorate(); if (st.wake) say({ do: 'wake' }); }

    return {
      decorate,
      // The screen after an action: speak Joy's answer to a spoken question.
      after(answered) {
        decorate();
        if ((!st.turn && !st.quiet) || (answered !== 'ask' && answered !== 'confirm')) return;
        if (!root.querySelector('.p-sheet')) {
          // Asked out loud and answered on the home screen ("make it snow"): the character says it.
          const toast = answered === 'ask' && root.querySelector('.p-toast'), said = toast && toast.textContent.trim();
          const quiet = st.quiet; st.quiet = false;
          if ((st.turn || quiet) && said) {
            st.said = said;
            bubble(said, Math.max(3500, Math.min(14000, said.length * 70)));
            if (st.turn && st.speak) { talking(true); speakUp(said); return; }
          }
          if (st.space && st.turn) return idle();
          st.turn = false;
          return;
        }
        st.quiet = false;
        if (!st.turn) return;
        const text = reply();
        if (st.speak && text) speakUp(text);
        else idle();
      },
      tap() { if (st.listening) stop(); else { st.turn = false; st.space = false; say({ do: 'hush' }); listen(); } },
      // One tap on the character in Joy Space: talk to it, right there. No microphone: Joy's box opens.
      talk() {
        if (!st.available) return send({ type: 'open_joy' });
        if (st.listening && st.space) { stop(); bubble('Okay, never mind.', 1400); st.space = false; return; }
        st.space = true; st.turn = false; say({ do: 'hush' }); talking(false);
        listen(); bubble("I'm listening...", 6000);
      },
      // Opened as the phone's assistant, or the mic on the home screen: open Joy and listen.
      start() {
        st.space = false;
        if (!st.available) return send({ type: 'open_joy' });
        if (!root.querySelector('.p-sheet')) send({ type: 'open_joy' });
        say({ do: 'hush' }); listen();
      },
      resume() { if (st.wake && !st.listening) say({ do: 'wake' }); },
      toggleSpeak() { st.speak = !st.speak; if (!st.speak) unfill(); say({ do: 'set', speak: st.speak }); decorate(); },
      pickVoice(id) { st.voice = id; say({ do: 'set', voice: id }); },
      setOver(on) { st.over = !!on; say({ do: 'set', over: st.over }); },
      // Asked out loud, with a spoken answer coming: the answer may be said as it arrives.
      aloud: () => early && st.turn && st.speak,
      toggleWake() { st.wake = !st.wake; say({ do: 'set', wake: st.wake }); if (st.wake) say({ do: 'wake' }); decorate(); },
      closed() { unfill(); talking(false); st.space = false; if (st.listening || st.talking) { st.listening = false; st.talking = false; st.turn = false; say({ do: 'stop' }); say({ do: 'hush' }); } },
      quietAsk() { st.quiet = true; },
      typed() { unfill(); if (st.listening) stop(); st.turn = false; },
      event(json) {
        const ev = typeof json === 'string' ? JSON.parse(json) : json;
        // The character's mouth moves while Joy talks.
        if (ev.type === 'speaking') talking(true);
        else if (ev.type === 'spoken' || ev.type === 'idle' || ev.type === 'error') talking(false);
        if ('speak' in ev) { st.speak = ev.speak; st.wake = ev.wake; st.available = ev.available; if ('over' in ev) st.over = ev.over; }
        switch (ev.type) {
          case 'ready': if (st.wake && !st.listening && !st.talking) say({ do: 'wake' }); break;
          case 'listening': st.listening = true; break;
          case 'partial': { const i = root.querySelector('#joy-input'); if (i) i.value = ev.text; if (inSpace() && ev.text) bubble(ev.text + '...', 6000); break; }
          case 'heard': {
            st.listening = false; st.turn = true; st.heardAt = Date.now(); decorate(); fillIn(ev.text);
            if (inSpace()) { bubble(ev.text, 4000); if (window.pineSpace && pineSpace.thinking) pineSpace.thinking(true); pine.ask(ev.text, true); return; }
            if (!root.querySelector('.p-sheet')) send({ type: 'open_joy' });
            pine.ask(ev.text);
            return;
          }
          case 'wake': st.space = false; if (!root.querySelector('.p-sheet')) send({ type: 'open_joy' }); st.listening = true; break;
          case 'idle': return idle();
          case 'error': {
            unfill(); st.listening = false; st.turn = false;
            if (inSpace()) { st.space = false; bubble(/no match|didn't catch|not hear/i.test(ev.message || '') ? "I didn't catch that. Tap me to try again." : (ev.message || 'Hmm, the mic stopped.'), 3500); break; }
            const chat = root.querySelector('.p-chat');
            if (chat && ev.message) { const d = document.createElement('div'); d.className = 'p-msg joy'; d.textContent = ev.message; chat.appendChild(d); chat.scrollTop = chat.scrollHeight; }
            break;
          }
          case 'voices': st.voices = ev.voices; st.voice = ev.current || ''; st.asked = false; break;
          case 'speaking': st.talking = true; break;
          // The answer has begun, a sentence at a time: no more "one second" phrases.
          case 'stream': unfill(); st.talking = true; talking(true); break;
          // Joy's voice is coming out now: how long that took from the end of your words (Settings > How fast Joy is).
          case 'aloud': if (!ev.fill && st.heardAt) { const wait = Date.now() - st.heardAt; st.heardAt = 0; send({ type: 'timed', wait }); } break;
          // You talked over Joy: she stopped, and is listening.
          case 'barge': unfill(); st.talking = false; st.turn = false; talking(false); break;
          case 'spoken': {
            // Only the short phrase is over: now the answer, or keep waiting for it.
            if (fill.saying) { fill.saying = false; const then = fill.then; if (then) then(); break; }
            st.talking = false;
            if (st.listening) break; // you tapped the mic while Joy was talking
            // Like Siri: when Joy asks you something back, listen for the answer.
            // Never for a Yes / Not now card; that needs a tap.
            if (inSpace()) { if (st.turn && /\?\s*$/.test(st.said)) { st.turn = false; listen(); bubble("I'm listening...", 6000); } else { st.space = false; idle(); } return; }
            const followUp = st.turn && root.querySelector('.p-sheet') && !root.querySelector('.p-confirm') && /\?\s*$/.test(reply());
            if (followUp) listen(); else idle();
            return;
          }
        }
        decorate();
      },
    };
  })();
  window.pineVoice = voice;

  // Where the last tapped app's icon is: a page that opens flies out of it, and Back flies into it.
  let flyFrom = null, pageFrom = null, picSheet;
  root.addEventListener('click', e => {
    const b = e.target.closest && e.target.closest('.p-app, .pm-sapp, .pm-aapp');
    if (!b) return;
    const r = (b.querySelector('i') || b).getBoundingClientRect(), o = root.getBoundingClientRect();
    flyFrom = { x: r.left + r.width / 2 - o.left, y: r.top + r.height / 2 - o.top, t: Date.now() };
  }, true);
  const calm = () => window.pineSpace && window.pineSpace.calm ? window.pineSpace.calm() : !!(window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches);
  // A picture of the screen that just went, for a moment: the home screen behind an app that is
  // opening, or the app shrinking back into its icon. It sits apart from the page (a closed shadow
  // root, with the page's own styles), so nothing in it can be tapped, found or mistaken for the real screen.
  function picture(el, over, ms) {
    const screen = root.querySelector(':scope > .p-screen');
    if (!screen || !el || !Element.prototype.attachShadow || typeof CSSStyleSheet !== 'function' || !CSSStyleSheet.prototype.replaceSync) return null;
    try {
      if (!picSheet) { picSheet = new CSSStyleSheet(); picSheet.replaceSync([...document.querySelectorAll('style')].map(t => t.textContent).join('\n')); }
      const host = document.createElement('div'); host.className = 'pm-pic' + (over ? ' pm-pic-over' : ''); host.setAttribute('aria-hidden', 'true'); host.inert = true;
      const shadow = host.attachShadow({ mode: 'closed' });
      shadow.adoptedStyleSheets = [picSheet];
      el.style.position = 'absolute'; el.style.inset = '0';
      shadow.appendChild(el); screen.appendChild(host);
      setTimeout(() => host.remove(), ms);
      return host;
    } catch (_) { return null; }
  }
  function fly(oldPage, oldScreen, wasHome, quiet) {
    const now = root.querySelector('.p-page');
    if (quiet || !!now === !!oldPage || calm()) return;
    if (now) {
      pageFrom = flyFrom && Date.now() - flyFrom.t < 4000 ? flyFrom : null;
      // Only over the home screen it was tapped on, which stays in view behind it.
      if (!pageFrom || !oldScreen || !wasHome || !picture(oldScreen, false, 340)) return;
      now.style.setProperty('--fx', pageFrom.x + 'px'); now.style.setProperty('--fy', pageFrom.y + 'px');
      now.classList.add('pm-flyin');
      now.addEventListener('animationend', e => { if (e.target === now) now.classList.remove('pm-flyin'); });
      return;
    }
    // Back: the app shrinks into its icon, over the home screen.
    if (root.querySelector('#pm-home') && pageFrom && oldScreen) {
      const frame = oldScreen.cloneNode(false);
      frame.style.background = 'none'; frame.appendChild(oldPage);
      oldPage.style.setProperty('--fx', pageFrom.x + 'px'); oldPage.style.setProperty('--fy', pageFrom.y + 'px');
      oldPage.classList.add('pm-flyout');
      if (picture(frame, true, 280) && window.pineSpace && pineSpace.arrive) pineSpace.arrive();
    }
    pageFrom = null;
  }
  root.addEventListener('click', e => {
    const b = e.target.closest('button, .p-scrim');
    if (!b) {
      // A tap anywhere on a notification opens what it is about. Its buttons and reply box keep
      // their own jobs, and so does a swipe that happened to start on it.
      const note = !e.target.closest('label, input, textarea, select') && e.target.closest('.p-note[data-id], [data-note]');
      if (!note || held || editing || picking) return;
      return send(note.dataset.note ? { type: 'note_open', key: note.dataset.note } : { type: 'note_open', id: +note.dataset.id });
    }
    if (b.disabled) return;
    // The character at the top of an app: talk to it, like on the home screen.
    if (b.matches('.pm-along')) return voice.start();
    if (b.matches('.pm-plopen')) { editing = false; editUi(); return pinePlay.open('menu'); }
    if (b.matches('.pm-dotadd')) { editing = true; picking = null; return editUi(); }
    if (b.matches('.pm-editx')) { editing = false; return editUi(); }
    if (b.matches('.pm-edit-screen, .pm-edit-group')) {
      editing = false; picking = b.matches('.pm-edit-screen') ? 'screen' : 'group';
      // Choose from the apps, not from the rundown.
      if (offset && curPage === 0) goPage(1);
      return editUi();
    }
    if (b.matches('.pm-pickx')) { picking = null; return editUi(); }
    if (picking && b.dataset.key) {
      const mode = picking, label = b.querySelector('span'); picking = null; held = false; editUi();
      if (mode === 'screen') { curPage = 99; faceNext = b.dataset.key; return send({ type: 'home_new', key: b.dataset.key }); }
      return send({ type: 'tile_menu', key: b.dataset.key, name: label ? label.textContent : '' });
    }
    if (b.matches('.pm-notif-btn')) return send({ type: 'notif_access' });
    if (b.matches('.pm-edit-add')) { editing = false; editUi(); return send({ type: 'all_apps' }); }
    if (b.matches('.pm-edit-style')) { editing = false; editUi(); return send({ type: 'home_style', classic: b.dataset.classic === '1' }); }
    if (b.matches('.pm-edit-studio')) { editing = false; editUi(); return pineSpace.studio(); }
    if (b.matches('.pm-all')) return send({ type: 'all_apps' });
    if (b.matches('.pm-dclose')) return send({ type: 'back' });
    if (held) { held = false; if (b.matches('.pm-aapp, .pm-sapp, .p-app')) return; }
    if (b.matches('.pm-gscrim')) return send({ type: 'back' });
    if (b.matches('.pm-group')) return send({ type: 'group_open', name: b.dataset.group });
    if (b.matches('.pm-dot')) return goPage(+b.dataset.page);
    // Home: back to the first screen's space (from My day, or from another screen through its door).
    if (b.matches('.pm-stab')) { if (b.dataset.tab !== 'today' && window.pineSpace && !(offset === 1 && curPage === 0)) pineSpace.go(0); return goPage(b.dataset.tab === 'today' ? 0 : offset); }
    if (b.matches('.pm-morenotes')) return goPage(0);
    // Rundown: a Joy button puts the request in Joy's box for the owner to finish and send.
    if (b.matches('.pm-joy')) { shared = b.dataset.draft; sharedEnd = true; return send({ type: 'open_joy' }); }
    if (b.matches('.pm-topen')) return send({ type: 'note_open', key: b.dataset.note });
    if (b.matches('.pm-tdone')) return send({ type: 'note_done', key: b.dataset.key });
    if (b.dataset.send) {
      const a = JSON.parse(b.dataset.send);
      if (/^home_(move|group|ungroup|new|add)$/.test(a.type)) faceNext = a.type === 'home_group' ? null : a.key;
      if (a.type === 'home_add') a.page = window.pineSpace ? pineSpace.screen() : Math.max(0, curPage - offset);
      if (b.dataset.from) { const el = root.querySelector('#' + b.dataset.from); a.text = el ? el.value : ''; delete drafts[b.dataset.from]; }
      // Several boxes go with one button: data-fields="name:box-id,note:box-id".
      if (b.dataset.fields) for (const f of b.dataset.fields.split(',')) { const [k, id] = f.split(':'), el = root.querySelector('#' + id); if (el) a[k] = el.value.trim(); delete drafts[id]; }
      if (b.dataset.input) a[b.dataset.input] = ((root.querySelector('#pm-gname') || {}).value || '').trim();
      delete drafts['pm-gname'];
      if (a.type === 'home_group' && a.group) faceNext = 'group:' + a.group.trim();
      return send(a);
    }
    if (b.matches('.pm-mscrim, .pm-mcancel')) return send({ type: 'back' });
    if (b.matches('.pm-mopen')) return send({ type: 'launch', package: b.dataset.pkg });
    if (b.matches('.pm-mpin')) faceNext = 'pkg:' + b.dataset.pkg;
    if (b.matches('.pm-mpin')) return send({ type: 'pin', package: b.dataset.pkg, page: window.pineSpace ? pineSpace.screen() : Math.max(0, curPage - offset) });
    if (b.matches('.pm-pin')) return send({ type: 'launch', package: b.dataset.pkg });
    if (b.matches('.pm-sapp') && b.dataset.app) { delete drafts['pm-appsearch']; return send({ type: 'open', app: b.dataset.app }); }
    if (b.matches('.pm-aapp')) { delete drafts['pm-appsearch']; return send({ type: 'launch', package: b.dataset.pkg }); }
    if (b.matches('.pm-getapp')) return send({ type: 'get_app', name: (drafts['pm-appsearch'] || '').trim() });
    if (b.matches('.p-close')) return closeJoy();
    if (b.matches('.p-mic')) return voice.tap();
    if (b.matches('.p-speaker')) return voice.toggleSpeak();
    if (b.matches('.p-heyjoy')) return voice.toggleWake();
    // The mic on the home screen's "Ask Joy anything" bar talks straight away.
    if (b.matches('.p-ask') && e.target.closest('svg, .pm-talk') && window.pineVoice) return voice.start();
    // Built-in app buttons (data-call / data-open, see pine-shell assets/apps.js).
    if (window.pineApps && window.pineApps.click(b)) return;
    const label = b.getAttribute('aria-label');
    if (b.matches('.p-app[data-app]')) return send({ type: 'open', app: b.dataset.app });
    if (b.matches('.p-offer[data-plan]')) return send({ type: 'activate', plan: b.dataset.plan });
    if (b.matches('.p-plan-page .p-wide:not(.primary)')) return send({ type: 'setup_carrier' });
    if (b.matches('.p-ask') || b.matches('.p-wide')) return send({ type: 'open_joy' });
    if (b.matches('.p-back, .p-scrim')) return send({ type: 'back' });
    if (b.matches('.p-note .p-x')) return send({ type: 'dismiss', id: +b.closest('.p-note').dataset.id });
    // The keypad already took this press when the finger went down (below).
    if (b.matches('.p-dialer .p-key')) { if (Date.now() - (b._down || 0) < 1500) { b._down = 0; return; } return dialKey(b); }
    if (b.matches('.p-call.end')) return send({ type: 'hangup' });
    if (b.matches('.p-hit')) { dial = ''; return send({ type: 'dial', number: b.dataset.number }); }
    // Nothing typed: the number dialled last comes back, ready to call.
    if (b.matches('.p-call') && !dial) { dial = b.closest('.p-dialer').dataset.last || ''; return showDial(); }
    if (b.matches('.p-call')) { const number = dial; dial = ''; return send({ type: 'dial', number }); }
    if (b.closest('.p-confirm')) {
      const yes = b.classList.contains('primary');
      thinking(yes ? 'Yes' : 'Not now');
      return send({ type: 'confirm', yes });
    }
    if (b.closest('.p-compose')) return ask();
    if (b.matches('.pm-scan')) return send({ type: 'joy_scan' });
    if (b.matches('.pm-forget')) return send({ type: 'joy_forget', kind: b.dataset.kind });
    if (b.matches('.pm-pc')) { drafts['joy-url'] = b.dataset.url; root.querySelector('#joy-url').value = b.dataset.url; return; }
    if (b.matches('.pm-find, .pm-connect, .pm-off')) {
      const form = b.closest('.pm-form'), val = id => { const el = root.querySelector('#' + id); return el ? el.value : ''; };
      const action = b.matches('.pm-find') ? { type: 'joy_find' }
        : b.matches('.pm-off') ? { type: 'joy_off' }
        : { type: 'joy_connect', url: val('joy-url'), key: val('joy-key'), model: val('joy-model') || null };
      if (action.type !== 'joy_connect') delete drafts['joy-url'];
      delete drafts['joy-key'];
      form.classList.add('pm-busy');
      const st = root.querySelector('#pm-status');
      if (st) st.textContent = action.type === 'joy_find' ? 'Looking on this Wi-Fi…' : action.type === 'joy_off' ? 'Turning off…' : 'Connecting…';
      delete drafts['joy-model'];
      return send(action);
    }
    if (b.matches('.p-net')) return send({ type: 'join_wifi', ssid: b.querySelector('b').textContent });
  });

  // The phone keypad counts a press the moment the finger lands, like a real dialer.
  // Waiting for the click made it feel slow, and a click never comes when the
  // finger slides a little, is held, or the next finger lands before this one lifts:
  // those were the dropped digits.
  function dialKey(b) {
    const label = b.getAttribute('aria-label');
    if (label === 'Delete') { dial = dial.slice(0, -1); return showDial(); }
    if (dial.length >= 40) return;
    dial += label === 'Plus' ? '+' : b.textContent.trim();
    showDial();
  }
  root.addEventListener('pointerdown', e => {
    if (e.button > 0) return;
    const b = e.target.closest && e.target.closest('.p-dialer .p-key');
    if (!b || b.disabled) return;
    b._down = Date.now();
    b.classList.add('pm-down'); setTimeout(() => b.classList.remove('pm-down'), 140);
    if (window.PineAndroid && PineAndroid.haptic) try { PineAndroid.haptic('tap'); } catch (_) {}
    dialKey(b);
  });

  root.addEventListener('input', e => {
    if (e.target.id === 'joy-url' || e.target.id === 'joy-key') drafts[e.target.id] = e.target.value;
    if (e.target.id === 'pm-appsearch') { drafts['pm-appsearch'] = e.target.value; drawer(); const g = root.querySelector('.pm-dgrid'); if (g) g.scrollTop = 0; }
    if (e.target.id === 'pm-gname') drafts['pm-gname'] = e.target.value;
    if (e.target.classList.contains('pm-dtext')) drafts[e.target.id] = e.target.value;
  });

  // Only the owner's own tap counts (a redraw can fire toggle too).
  root.addEventListener('click', e => { const s = e.target.closest && e.target.closest('.pm-hand > summary'); if (s) handOpen = !s.parentElement.open; }, true);

  root.addEventListener('change', e => {
    if (e.target.id === 'joy-model') drafts['joy-model'] = e.target.value;
    if (e.target.id === 'joy-voice') voice.pickVoice(e.target.value);
    if (e.target.id === 'joy-over') voice.setOver(e.target.checked);
  });

  root.addEventListener('keydown', e => {
    if (e.key === 'Enter' && e.target.id === 'joy-input') { e.preventDefault(); ask(); }
  });

  // The tap that ends a press-and-hold must not also open the app (other click handlers included).
  root.addEventListener('click', e => {
    if (held && e.target.closest && e.target.closest('.pm-aapp, .pm-sapp, .p-app')) { held = false; e.stopImmediatePropagation(); e.preventDefault(); }
  }, true);

  // Press and hold one of the phone's apps: a small menu (open, add to or remove from the home screen).
  let hold = null, held = false;
  const drop = () => { if (hold) { clearTimeout(hold.timer); hold = null; } };
  root.addEventListener('pointerdown', e => {
    drop(); held = false;
    const b = e.target.closest('.pm-aapp, .pm-sapp, .p-apps .p-app, .pm-gsheet .p-app');
    if (!b || b.closest('.pm-spacepage')) return;   // Joy Space lifts its own apps (space.js)
    hold = { x: e.clientX, y: e.clientY, timer: setTimeout(() => { hold = null; held = true; 
      if (b.matches('.pm-aapp')) return send({ type: 'app_menu', package: b.dataset.pkg });
      if (b.matches('.pm-sapp')) { const l = b.querySelector('span'); return send({ type: 'key_menu', key: b.dataset.key, name: l ? l.textContent : '' }); }
      const label = b.querySelector('span');
      if (b.dataset.key) send({ type: 'tile_menu', key: b.dataset.key, name: label ? label.textContent : '' });
    }, 600) };
  });
  root.addEventListener('pointermove', e => { if (hold && Math.hypot(e.clientX - hold.x, e.clientY - hold.y) > 12) drop(); });
  ['pointerup', 'pointercancel', 'pointerleave'].forEach(n => root.addEventListener(n, drop));
  root.addEventListener('contextmenu', e => { if (e.target.closest('.pm-aapp, .pm-sapp, .p-app')) e.preventDefault(); });

  // Closing Joy: the X, a tap outside, Back, or drag the sheet down by its
  // top (the handle and header) or from the chat when it is scrolled to the top.
  let quietUntil = 0;
  addEventListener('click', e => {
    if (Date.now() < quietUntil && e.target.closest && e.target.closest('.p-app, .pm-aapp, .pm-pin, .pm-group, .p-dock button')) { e.stopPropagation(); e.preventDefault(); }
  }, true);
  function closeJoy() {
    const sheet = root.querySelector('.p-sheet');
    voice.closed();
    // Whatever closed it, that touch must not also open the app tile underneath.
    quietUntil = Date.now() + 500;
    if (!sheet) return send({ type: 'back' });
    sheet.classList.remove('p-dragging'); sheet.style.transform = '';
    sheet.classList.add('p-closing');
    setTimeout(() => send({ type: 'back' }), 170);
  }
  let pull = null;
  root.addEventListener('touchstart', e => {
    const sheet = e.target.closest && e.target.closest('.p-sheet');
    if (!sheet || e.touches.length !== 1 || e.target.closest('input, select, textarea, .p-compose, .p-confirm')) { pull = null; return; }
    const chat = e.target.closest('.p-chat');
    if (chat && chat.scrollTop > 2) { pull = null; return; }
    pull = { sheet, y: e.touches[0].clientY, x: e.touches[0].clientX, t: Date.now(), on: false, top: !chat };
  }, { passive: true });
  root.addEventListener('touchmove', e => {
    if (!pull) return;
    const dy = e.touches[0].clientY - pull.y, dx = e.touches[0].clientX - pull.x;
    if (!pull.on) {
      if (dy < -6 || Math.abs(dx) > Math.abs(dy)) { pull = null; return; }
      if (dy < 10) return;
      pull.on = true; pull.sheet.classList.add('p-dragging');
      const i = root.querySelector('#joy-input'); if (i) i.blur();
    }
    pull.sheet.style.transform = `translateY(${Math.max(0, dy)}px)`;
  }, { passive: true });
  const pullEnd = e => {
    if (!pull) return;
    const p = pull; pull = null;
    if (!p.on) return;
    const dy = e.changedTouches[0].clientY - p.y, quick = Date.now() - p.t < 300;
    held = true; setTimeout(() => { held = false; }, 350);   // the lift must not tap anything
    if (dy > p.sheet.clientHeight * 0.25 || (quick && dy > 50)) return closeJoy();
    p.sheet.classList.remove('p-dragging');
    p.sheet.style.transition = 'transform .15s ease-out'; p.sheet.style.transform = '';
    setTimeout(() => { p.sheet.style.transition = ''; }, 160);
  };
  root.addEventListener('touchend', pullEnd, { passive: true });
  root.addEventListener('touchcancel', pullEnd, { passive: true });

  // Swipe sideways on the home grid to change screens.
  let drag = null;
  root.addEventListener('touchstart', e => {
    const pager = e.target.closest && e.target.closest('.pm-pager');
    // In Joy Space a drag looks around; only a swipe in from the left edge goes to the rundown.
    const inSpace = e.target.closest && e.target.closest('.pm-spacepage') && e.touches[0].clientX > 24;
    drag = pager && !inSpace && e.touches.length === 1 ? { pager, x: e.touches[0].clientX, y: e.touches[0].clientY, t: Date.now(), on: false } : null;
  }, { passive: true });
  root.addEventListener('touchmove', e => {
    if (!drag) return;
    const dx = e.touches[0].clientX - drag.x, dy = e.touches[0].clientY - drag.y;
    if (!drag.on) {
      if (Math.abs(dy) > 14 && Math.abs(dy) > Math.abs(dx)) { drag = null; return; }
      if (Math.abs(dx) < 12 || Math.abs(dx) < Math.abs(dy) * 1.2) return;
      drag.on = true; drop(); swipe = null;
    }
    // At either end the screen follows the finger only a little.
    const edge = (curPage === 0 && dx > 0) || (curPage === drag.pager._count - 1 && dx < 0);
    drag.pager._show(false, edge ? dx / 4 : dx);
  }, { passive: true });
  const dragEnd = e => {
    if (!drag) return;
    const d = drag; drag = null;
    if (!d.on) return;
    const dx = e.changedTouches[0].clientX - d.x, quick = Date.now() - d.t < 300;
    const far = Math.abs(dx) > d.pager.clientWidth * (quick ? 0.08 : 0.28);
    held = true; setTimeout(() => { held = false; }, 350);   // the lift must not tap a tile
    goPage(curPage + (far ? (dx < 0 ? 1 : -1) : 0));
  };
  root.addEventListener('touchend', dragEnd, { passive: true });
  root.addEventListener('touchcancel', dragEnd, { passive: true });

  // Swipe a notification away: left, right or up, like Android's own. It follows the finger, and
  // goes when it was pulled far enough or flicked; otherwise it slides back.
  let toss = null;
  const tossTo = (t, x, y, o) => { t.note.style.transform = `translate(${x}px,${y}px)`; t.note.style.opacity = o; };
  root.addEventListener('touchstart', e => {
    if (toss) { if (toss.on) { toss.note.style.transition = 'transform .15s ease-out, opacity .15s'; tossTo(toss, 0, 0, ''); } toss = null; return; }
    const note = e.touches.length === 1 && e.target.closest && e.target.closest('.p-notes .p-note[data-id]');
    if (note) toss = { note, x: e.touches[0].clientX, y: e.touches[0].clientY, path: [], on: false };
  }, { passive: true });
  root.addEventListener('touchmove', e => {
    if (!toss) return;
    const dx = e.touches[0].clientX - toss.x, dy = e.touches[0].clientY - toss.y;
    if (!toss.on) {
      if (Math.hypot(dx, dy) < 12) return;
      toss.on = true; toss.up = Math.abs(dy) > Math.abs(dx); toss.note.style.transition = 'none';
    }
    toss.path.push([e.timeStamp, dx, dy]);
    // One way only, and down goes nowhere.
    if (toss.up) tossTo(toss, 0, Math.min(0, dy), Math.max(.3, 1 + Math.min(0, dy) / 160));
    else tossTo(toss, dx, 0, Math.max(.3, 1 - Math.abs(dx) / toss.note.clientWidth));
  }, { passive: true });
  const tossEnd = e => {
    if (!toss) return;
    const t = toss; toss = null;
    if (!t.on) return;
    held = true; setTimeout(() => { held = false; }, 350);   // the lift must not open it
    const dx = e.changedTouches[0].clientX - t.x, dy = e.changedTouches[0].clientY - t.y, w = t.note.clientWidth;
    // A flick: still moving fast (px per ms) over its last tenth of a second, the way it was pulled.
    const from = t.path.find(p => e.timeStamp - p[0] < 100) || [0, dx, dy], ms = Math.max(16, e.timeStamp - from[0]);
    const flick = t.up ? (dy - from[2]) / ms < -.4 : (dx - from[1]) / ms * Math.sign(dx) > .4;
    const gone = e.type === 'touchend' && (t.up ? dy < -45 || (flick && dy < -20) : Math.abs(dx) > w * .35 || (flick && Math.abs(dx) > 30));
    t.note.style.transition = 'transform .16s ease-out, opacity .16s';
    if (!gone) return tossTo(t, 0, 0, '');
    if (t.up) tossTo(t, 0, -120, 0); else tossTo(t, Math.sign(dx) * (w + 40), 0, 0);
    if (window.PineAndroid && PineAndroid.haptic) try { PineAndroid.haptic('tap'); } catch (_) {}
    setTimeout(() => send({ type: 'dismiss', id: +t.note.dataset.id }), 160);
  };
  root.addEventListener('touchend', tossEnd, { passive: true });
  root.addEventListener('touchcancel', tossEnd, { passive: true });

  // Swipe up from the lower part of the home screen for all apps.
  let swipe = null;
  root.addEventListener('touchstart', e => {
    const t = e.touches[0];
    // Not from inside the app grid while it can still scroll: there a swipe up scrolls.
    const grid = e.target.closest && e.target.closest('.pm-page');
    // Never from the rundown: a swipe up there is reading, also at the end of the list.
    const scrolls = grid && (grid.classList.contains('pm-today') || grid.scrollHeight - grid.scrollTop - grid.clientHeight > 4);
    const inJoy = e.target.closest && (e.target.closest('.p-sheet') || e.target.closest('.pm-spacepage'));
    swipe = root.querySelector('.pm-all') && !inJoy && !scrolls && t.clientY > window.innerHeight * 0.55 ? { x: t.clientX, y: t.clientY } : null;
  }, { passive: true });
  root.addEventListener('touchend', e => {
    if (!swipe) return;
    const t = e.changedTouches[0], dy = swipe.y - t.clientY, dx = Math.abs(swipe.x - t.clientX);
    swipe = null;
    if (dy > 70 && dx < dy * 0.7) send({ type: 'all_apps' });
  }, { passive: true });

  clock();
  arrange(); drawer();
  voice.decorate();
  if (window.PineAndroid && window.PineAndroid.voice) window.PineAndroid.voice('{"do":"state"}');
  // An app the owner made runs in a closed frame. All it may do is ask for what it kept and keep it again.
  window.addEventListener('message', e => {
    const f = root.querySelector('.pm-made .pm-mframe'), d = e.data;
    if (!f || e.source !== f.contentWindow || !d || d.joyApp !== f.closest('.pm-made').dataset.made) return;
    if (d.ready) window.pine.blob({ what: 'madedata', id: d.joyApp }).then(r => { if (f.contentWindow) f.contentWindow.postMessage({ joyData: (r && r.text) || '' }, '*'); });
    else if (typeof d.save === 'string') window.pine.blob({ what: 'madesave', id: d.joyApp, data: d.save });
  });
  setInterval(() => { clock(); if (!busy) send({ type: 'refresh' }); }, 3000);
})();
