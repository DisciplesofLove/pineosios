// PineOS built-in apps: reads the data attributes that src/apps.rs puts on
// the screen and turns them into actions. Shared by the Android/iOS web view
// (bridge.js calls window.pineApps.click/save/restore) and the Linux window
// (the desktop glue in src/app.rs). Sends go through window.pine.send.
(function () {
  if (window.pineApps) return;
  const send = a => window.pine && window.pine.send && window.pine.send(a);
  const seenAlerts = new Set();
  let firstAlerts = true;
  let liveTimer = null;

  function fields(form, args, clear) {
    form.querySelectorAll('[name]').forEach(el => {
      args[el.name] = el.type === 'checkbox' ? el.checked : el.value;
      if (clear && el.type !== 'checkbox' && el.tagName !== 'SELECT') el.value = '';
    });
  }

  function click(b) {
    if (!b) return false;
    if (b.dataset.open) { send({ type: 'open', app: b.dataset.open }); return true; }
    if (b.dataset.pick) { const f = picker(); if (f) f(b.dataset.pick); return true; }
    if (b.dataset.ask) {
      // A suggestion in Joy's sheet: show it as sent, then ask.
      const chat = document.querySelector('.p-chat');
      if (chat) {
        chat.querySelectorAll('.p-suggest').forEach(s => s.remove());
        const you = document.createElement('div'); you.className = 'p-msg you'; you.textContent = b.dataset.ask; chat.appendChild(you);
        const t = document.createElement('div'); t.className = 'p-msg joy p-dots'; t.textContent = 'Thinking…'; chat.appendChild(t);
      }
      send({ type: 'ask', text: b.dataset.ask });
      return true;
    }
    if (b.dataset.pic) { openViewer(b.dataset.pic); return true; }
    const method = b.dataset.call;
    if (!method) return false;
    if (b.dataset.confirm && !b.classList.contains('armed')) {
      b.classList.add('armed');
      b.dataset.label = b.innerHTML;
      b.textContent = b.dataset.confirm;
      armedAt = Date.now();
      setTimeout(disarm, 6000);
      return true;
    }
    let args = {};
    try { args = JSON.parse(b.dataset.args || '{}'); } catch (_) {}
    const form = b.closest('[data-form]');
    if (form && b.hasAttribute('data-submit')) fields(form, args, b.hasAttribute('data-clear'));
    if (b.hasAttribute('data-submit') && document.activeElement && document.activeElement.blur) document.activeElement.blur();
    send({ type: 'app_call', method, args });
    return true;
  }

  // "Tap again to delete" stays for six seconds, across redraws, then goes back.
  let armedAt = 0;
  function disarm() {
    if (Date.now() - armedAt < 5900) return;
    document.querySelectorAll('button.armed').forEach(b => { b.classList.remove('armed'); if (b.dataset.label !== undefined) b.innerHTML = b.dataset.label; });
  }

  // Keep what's being typed across redraws (a refresh comes every few seconds).
  function save(root) {
    const vals = {};
    root.querySelectorAll('[data-keep][id]').forEach(el => { vals[el.id] = { v: el.value, ver: el.dataset.ver || '' }; });
    vals[' armed'] = [...root.querySelectorAll('button.armed')].map(b => b.dataset.call + b.dataset.args);
    return vals;
  }

  function restore(root, vals) {
    const armed = Date.now() - armedAt < 5900 ? (vals && vals[' armed']) || [] : [];
    if (armed.length) root.querySelectorAll('button[data-confirm]').forEach(b => {
      if (armed.includes(b.dataset.call + b.dataset.args)) { b.classList.add('armed'); b.dataset.label = b.innerHTML; b.textContent = b.dataset.confirm; }
    });
    if (vals) for (const id in vals) {
      if (id === ' armed') continue;
      const el = document.getElementById(id);
      if (el && root.contains(el) && (el.dataset.ver || '') === vals[id].ver) el.value = vals[id].v;
    }
    tick();
    alerts(root);
    pdfMount(root);
    slideImages(root);
    textImages(root);
    layoutImages(root);
    layoutFlow(root);
    photoMount(root);
    vectorMount(root);
    // An empty box just opened (a new slide): the keyboard comes up at once, once per editor.
    const auto = root.querySelector('.w-edit[data-autofocus]:not([data-autofocus=""])');
    if (auto && auto.dataset.autofocus !== lastAuto) {
      lastAuto = auto.dataset.autofocus;
      const t = auto.querySelector('textarea');
      if (t) { t.focus(); auto.scrollIntoView({ block: 'start' }); }
    }
    // "Open … from your phone" shows only where the app has the system file picker.
    if (picker()) root.querySelectorAll('[data-pick]').forEach(b => { b.hidden = false; });
  }

  // PDF: pdf.js comes from the app the first time a PDF opens (pine.blob),
  // then the pages are drawn into canvases as they scroll into view. The
  // drawn pages are kept across redraws: each new screen gets the same box back.
  let pdfLib = null, pdfBox = null;
  function pdfjs() {
    if (!pdfLib) {
      pdfLib = Promise.all([window.pine.blob({ what: 'pdfjs' }), window.pine.blob({ what: 'pdfworker' })]).then(async ([lib, worker]) => {
        if (lib.error || worker.error) throw new Error(lib.error || worker.error);
        const url = t => URL.createObjectURL(new Blob([t], { type: 'text/javascript' }));
        const m = await import(url(lib.text));
        m.GlobalWorkerOptions.workerSrc = url(worker.text);
        return m;
      });
      pdfLib.catch(() => { pdfLib = null; });
    }
    return pdfLib;
  }
  // Slides: pictures come from the app one at a time (pine.blob), kept as
  // object URLs for the open deck so redraws don't ask again.
  let slideDeck = null, slidePics = {}, lastAuto = null;
  function slideImages(root) {
    const head = root.querySelector('.sl-head');
    if (!head || !window.pine || !window.pine.blob) return;
    if (head.dataset.deck !== slideDeck) { Object.values(slidePics).forEach(p => p.then(u => u && URL.revokeObjectURL(u))); slidePics = {}; slideDeck = head.dataset.deck; }
    root.querySelectorAll('img[data-img]:not([src])').forEach(img => {
      const part = img.dataset.img;
      if (!slidePics[part]) slidePics[part] = window.pine.blob({ what: 'slideimg', part }).then(r => {
        if (r.error || !r.b64) return '';
        const bin = atob(r.b64), bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        return URL.createObjectURL(new Blob([bytes], { type: r.mime }));
      }).catch(() => '');
      slidePics[part].then(u => { if (u) img.src = u; else img.alt = 'Picture'; });
    });
  }
  // Pictures in texts: asked for as they come into view, and kept (with their shape) so a
  // redraw shows them at once and nothing jumps. The oldest go when there are many.
  const textPics = new Map();
  let picEyes = null, picQueue = [], picBusy = false;
  function objectUrl(r) {
    const bin = atob(r.b64), bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return URL.createObjectURL(new Blob([bytes], { type: r.mime }));
  }
  function showPic(b, p) {
    const img = b.querySelector('img');
    if (p.url) { img.src = p.url; b.classList.add('has'); } else b.querySelector('span').textContent = p.error;
  }
  // The conversation's end stays in view when a picture above it opens up.
  function keepEnd(change) {
    const s = document.querySelector('.p-page-body'), end = s && s.querySelector('.m-thread') && s.scrollHeight - s.scrollTop - s.clientHeight < 60;
    change();
    if (end) s.scrollTop = s.scrollHeight;
  }
  // One at a time, so a tap never waits behind a screenful of pictures.
  async function nextPic() {
    if (picBusy) return;
    let id;
    do { id = picQueue.shift(); } while (id && (textPics.has(id) || !document.querySelector(`.m-pic[data-pic="${CSS.escape(id)}"]`)));
    if (!id) return;
    picBusy = true;
    let p;
    try {
      const r = await window.pine.blob({ what: 'textpic', id, max: 900 });
      if (r.error || !r.b64) p = { error: "Joy can't get this picture. Tap to see it in your texting app." };
      else {
        p = { url: objectUrl(r) };
        const probe = new Image(); probe.src = p.url;
        await probe.decode().then(() => { p.w = probe.naturalWidth; p.h = probe.naturalHeight; }, () => { URL.revokeObjectURL(p.url); p = { error: "This picture can't be shown here. Tap to see it in your texting app." }; });
      }
    } catch (_) { p = { error: "This picture couldn't be read. Tap to see it in your texting app." }; }
    textPics.set(id, p);
    for (const [old, q] of textPics) { if (textPics.size <= 60) break; if (document.querySelector(`.m-pic[data-pic="${CSS.escape(old)}"]`)) continue; if (q.url) URL.revokeObjectURL(q.url); textPics.delete(old); }
    keepEnd(() => document.querySelectorAll(`.m-pic[data-pic="${CSS.escape(id)}"]`).forEach(b => { size(b, p); showPic(b, p); }));
    picBusy = false;
    nextPic();
  }
  function size(b, p) { if (p.w) { const img = b.querySelector('img'); img.width = p.w; img.height = p.h; } }
  // The picture picked for a text, beside Send; asked for once per pick.
  let outPic = null;
  function outgoing(root) {
    const img = root.querySelector('img.m-out');
    if (!img) { if (outPic && outPic.url) URL.revokeObjectURL(outPic.url); outPic = null; return; }
    if (!window.pine || !window.pine.blob) return;
    if (!outPic) { const me = outPic = {}; window.pine.blob({ what: 'textout' }).then(r => { if (outPic !== me || !r.b64) return; me.url = objectUrl(r); document.querySelectorAll('img.m-out').forEach(i => { i.src = me.url; }); }).catch(() => {}); }
    else if (outPic.url) img.src = outPic.url;
  }
  function textImages(root) {
    outgoing(root);
    if (picEyes) { picEyes.disconnect(); picEyes = null; }
    picQueue = [];
    const pics = root.querySelectorAll('.m-pic');
    if (!pics.length || !window.pine || !window.pine.blob) return;
    picEyes = new IntersectionObserver(seen => {
      for (const e of seen) if (e.isIntersecting) { picEyes.unobserve(e.target); picQueue.push(e.target.dataset.pic); }
      nextPic();
    }, { rootMargin: '500px' });
    pics.forEach(b => { const p = textPics.get(b.dataset.pic); if (p) { size(b, p); showPic(b, p); } else picEyes.observe(b); });
  }
  // The picture on the whole screen: tap it to look closer, tap again to go back.
  let viewer = null;
  function closeViewer() { if (!viewer) return false; if (viewer.big) URL.revokeObjectURL(viewer.big); viewer.el.remove(); viewer = null; return true; }
  function openViewer(id) {
    closeViewer();
    const p = textPics.get(id);
    if (!p) return;
    // Joy can't get this one: the texting app may.
    if (!p.url) return send({ type: 'app_call', method: 'messages.texting_app', args: {} });
    const el = document.createElement('div'); el.className = 'm-viewer';
    el.innerHTML = '<div class="mv-stage"><img alt="Picture"></div><div class="mv-bar"><button data-do="save">Save</button><button data-do="share">Share</button><button data-do="close">Close</button></div>';
    const img = el.querySelector('img'), stage = el.firstChild, me = viewer = { el, big: null };
    img.src = p.url;
    el.addEventListener('click', e => {
      e.stopPropagation();
      const b = e.target.closest('button');
      if (b && b.dataset.do === 'close') return closeViewer();
      if (b) return send({ type: 'app_call', method: 'messages.media', args: { id, do: b.dataset.do } });
      if (e.target === img) stage.classList.toggle('zoom'); else closeViewer();
    });
    document.body.appendChild(el);
    window.pine.blob({ what: 'textpic', id, max: 2400 }).then(r => { if (viewer === me && r.b64) { me.big = objectUrl(r); img.src = me.big; } }).catch(() => {});
  }
  // Press and hold a message to copy its words.
  let copyHold = null;
  const copyDrop = () => { clearTimeout(copyHold); copyHold = null; };
  document.addEventListener('pointerdown', e => {
    copyDrop();
    const w = e.target.closest && e.target.closest('.m-bubble'), words = w && w.querySelector('.m-words');
    if (!words || !(window.PineAndroid && window.PineAndroid.copy)) return;
    const x = e.clientX, y = e.clientY;
    copyHold = setTimeout(() => { copyHold = null; copied = Date.now(); window.PineAndroid.copy(words.textContent.trim()); }, 550);
    const move = m => { if (Math.hypot(m.clientX - x, m.clientY - y) > 12) copyDrop(); };
    document.addEventListener('pointermove', move);
    const up = () => { copyDrop(); ['pointerup', 'pointercancel'].forEach(n => document.removeEventListener(n, up)); document.removeEventListener('pointermove', move); };
    ['pointerup', 'pointercancel'].forEach(n => document.addEventListener(n, up));
  });
  // The lift after holding a link must not open it too.
  let copied = 0;
  document.addEventListener('click', e => { if (Date.now() - copied < 700 && e.target.closest && e.target.closest('.m-bubble')) { copied = 0; e.stopPropagation(); e.preventDefault(); } }, true);
  // Page Layout: placed pictures come from the file, once per file.
  let layoutPics = {}, layoutFile = null;
  function layoutImages(root) {
    const head = root.querySelector('.ly-head');
    if (!head || !window.pine || !window.pine.blob) return;
    if (head.dataset.file !== layoutFile) { Object.values(layoutPics).forEach(p => p.then(u => u && URL.revokeObjectURL(u))); layoutPics = {}; layoutFile = head.dataset.file; }
    root.querySelectorAll('img[data-asset]:not([src])').forEach(img => {
      const asset = img.dataset.asset;
      if (!layoutPics[asset]) layoutPics[asset] = window.pine.blob({ what: 'layoutimg', asset: +asset }).then(r => {
        if (r.error || !r.b64) return '';
        const bin = atob(r.b64), bytes = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
        return URL.createObjectURL(new Blob([bytes], { type: r.mime }));
      }).catch(() => '');
      layoutPics[asset].then(u => { if (u) img.src = u; else img.alt = 'Picture'; });
    });
  }
  // Page Layout text frames show whole lines only: a line cut by a frame's
  // bottom goes on in the next frame of the story, starting at its top.
  function layoutFlow(root) {
    root.querySelectorAll('.ly-text').forEach(t => {
      const flow = t.querySelector('.ly-flow');
      if (!flow || flow.dataset.fit) return;
      flow.dataset.fit = '1';
      const lines = [];
      const w = document.createTreeWalker(flow, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      for (let n = w.nextNode(); n; n = w.nextNode()) { range.selectNodeContents(n); for (const r of range.getClientRects()) if (r.height > 0) lines.push(r); }
      if (!lines.length) return;
      const f = t.getBoundingClientRect();
      const cs = getComputedStyle(t), top = f.top + parseFloat(cs.paddingTop), bottom = f.bottom - parseFloat(cs.paddingBottom);
      const cut = lines.find(l => l.top < top - 0.5 && l.bottom > top + 0.5);
      let shift = 0;
      if (cut) { shift = top - cut.top; flow.style.marginTop = (parseFloat(getComputedStyle(flow).marginTop) + shift) + 'px'; }
      const last = lines.map(l => ({ top: l.top + shift, bottom: l.bottom + shift })).find(l => l.bottom > bottom + 0.5 && l.top < bottom);
      if (last) flow.style.clipPath = `inset(0 0 ${flow.getBoundingClientRect().bottom - last.top}px 0)`;
    });
  }
  // Photo: the picture is edited in a canvas here and only saved through the
  // app (photo.save). Edits: rotate, flip, crop to a shape (drag to move it),
  // light, contrast, color, and a black-and-white look. The editor box is kept
  // across redraws, like the PDF pages.
  let photoBox = null;
  const PH_CROPS = [['none', 'Whole'], ['1', 'Square'], ['1.3333', '4:3'], ['0.75', '3:4'], ['1.7778', '16:9'], ['0.5625', '9:16']];
  function photoMount(root) {
    const ph = root.querySelector('.ph-view');
    if (!ph) return;
    const key = ph.dataset.path + '|' + ph.dataset.ver;
    if (photoBox && photoBox.key === key) { if (photoBox.el !== ph) ph.replaceWith(photoBox.el); return; }
    const box = photoBox = { key, el: ph, path: ph.dataset.path, img: null, st: photoFresh() };
    if (!window.pine || !window.pine.blob) { ph.innerHTML = '<p class="a-quiet pdf-msg">Pictures are edited in the phone app.</p>'; return; }
    window.pine.blob({ what: 'photo', path: box.path }).then(r => {
      if (r.error) throw new Error(r.error);
      box.mime = r.mime;
      const img = new Image();
      img.onload = () => { if (box === photoBox) { box.img = img; photoBuild(box); } };
      img.onerror = () => { if (box === photoBox) ph.innerHTML = '<p class="a-quiet pdf-msg">This picture couldn\'t be read.</p>'; };
      img.src = 'data:' + r.mime + ';base64,' + r.b64;
    }).catch(e => { if (box === photoBox) { ph.innerHTML = ''; const p = document.createElement('p'); p.className = 'a-quiet pdf-msg'; p.textContent = "Couldn't open this picture: " + ((e && e.message) || e); ph.appendChild(p); } });
  }
  function photoFresh() { return { rot: 0, flip: false, crop: 'none', cx: 0.5, cy: 0.5, light: 100, contrast: 100, color: 100, bw: false }; }
  function photoBuild(box) {
    const el = box.el;
    el.innerHTML = '';
    const h = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
    box.canvas = h('canvas', 'ph-canvas');
    const tools = h('div', 'ph-tools');
    const btn = (label, aria, fn, cls) => { const b = h('button', cls || 'a-chip', label); if (aria) b.setAttribute('aria-label', aria); b.addEventListener('click', e => { e.stopPropagation(); fn(); }); return b; };
    tools.append(
      btn('⟲', 'Rotate left', () => { box.st.rot = (box.st.rot + 270) % 360; photoDraw(box); }),
      btn('⟳', 'Rotate right', () => { box.st.rot = (box.st.rot + 90) % 360; photoDraw(box); }),
      btn('⇋', 'Flip', () => { box.st.flip = !box.st.flip; photoDraw(box); }),
      btn('Reset', 'Undo all changes', () => { box.st = photoFresh(); photoSync(box); photoDraw(box); }),
    );
    const crops = h('div', 'ph-crops');
    box.cropBtns = PH_CROPS.map(([v, label]) => { const b = btn(label, 'Crop ' + label, () => { box.st.crop = v; box.st.cx = 0.5; box.st.cy = 0.5; photoSync(box); photoDraw(box); }); b.dataset.crop = v; crops.appendChild(b); return b; });
    const sliders = h('div', 'ph-sliders');
    box.inputs = {};
    for (const [k, label, min, max] of [['light', 'Light', 40, 160], ['contrast', 'Contrast', 40, 160], ['color', 'Color', 0, 200]]) {
      const row = h('label', 'ph-slider'); row.append(h('span', '', label));
      const r = h('input'); r.type = 'range'; r.min = min; r.max = max; r.value = box.st[k]; r.setAttribute('aria-label', label);
      r.addEventListener('input', () => { box.st[k] = +r.value; photoDraw(box); });
      row.appendChild(r); sliders.appendChild(row); box.inputs[k] = r;
    }
    const bw = btn('Black & white', 'Black and white', () => { box.st.bw = !box.st.bw; photoSync(box); photoDraw(box); });
    box.bwBtn = bw;
    sliders.appendChild(bw);
    const save = h('div', 'a-btns ph-save');
    save.append(
      btn('Save a copy', 'Save a copy', () => photoSave(box, false), 'primary'),
      box.replaceBtn = btn('Replace this picture', 'Replace this picture', () => {
        // Two taps: the first asks, as writing over a picture can't be undone.
        const b = box.replaceBtn;
        clearTimeout(b.disarm);
        if (!b.classList.contains('ph-armed')) {
          // Says which file: after Save a copy, the copy is the one open.
          b.classList.add('ph-armed'); b.textContent = 'Tap again to replace ' + box.path.split('/').pop();
          b.disarm = setTimeout(() => { b.classList.remove('ph-armed'); b.textContent = 'Replace this picture'; }, 6000);
          return;
        }
        b.classList.remove('ph-armed'); b.textContent = 'Replace this picture';
        photoSave(box, true);
      }, 'a-chip'),
    );
    el.append(box.canvas, tools, crops, sliders, save);
    // Drag the crop frame.
    let drag = null;
    box.canvas.addEventListener('pointerdown', e => { if (box.st.crop === 'none') return; drag = { x: e.clientX, y: e.clientY, cx: box.st.cx, cy: box.st.cy }; box.canvas.setPointerCapture(e.pointerId); });
    box.canvas.addEventListener('pointermove', e => {
      if (!drag) return;
      // The picture fills the box one way only (the box keeps its size as it turns).
      const r = box.canvas.getBoundingClientRect(), c = box.canvas;
      const k = Math.min(r.width / c.width, r.height / c.height) || 1;
      // cx/cy say where the frame sits in the room it has to move, so a finger's
      // move is counted against that room (on screen), not the whole picture.
      const [, , fw, fh] = photoFrame(box.st, c.width, c.height);
      const roomX = (c.width - fw) * k, roomY = (c.height - fh) * k;
      if (roomX > 0) box.st.cx = Math.min(1, Math.max(0, drag.cx + (e.clientX - drag.x) / roomX));
      if (roomY > 0) box.st.cy = Math.min(1, Math.max(0, drag.cy + (e.clientY - drag.y) / roomY));
      photoDraw(box);
    });
    const end = () => { drag = null; };
    box.canvas.addEventListener('pointerup', end); box.canvas.addEventListener('pointercancel', end);
    photoSync(box);
    photoDraw(box);
  }
  function photoSync(box) {
    box.cropBtns.forEach(b => b.classList.toggle('on', b.dataset.crop === box.st.crop));
    for (const k in box.inputs) box.inputs[k].value = box.st[k];
    box.bwBtn.classList.toggle('on', box.st.bw);
  }
  // The picture turned and flipped, at most `most` pixels on its long side.
  function photoTurned(box, most) {
    const img = box.img, st = box.st;
    const k = Math.min(1, most / Math.max(img.naturalWidth, img.naturalHeight));
    const w = Math.round(img.naturalWidth * k), h = Math.round(img.naturalHeight * k);
    const side = st.rot % 180 !== 0;
    const c = document.createElement('canvas');
    c.width = side ? h : w; c.height = side ? w : h;
    const g = c.getContext('2d');
    g.translate(c.width / 2, c.height / 2);
    g.rotate(st.rot * Math.PI / 180);
    if (st.flip) g.scale(-1, 1);
    g.drawImage(img, -w / 2, -h / 2, w, h);
    return c;
  }
  // The crop frame on a w x h picture: [x, y, cw, ch].
  function photoFrame(st, w, h) {
    if (st.crop === 'none') return [0, 0, w, h];
    const a = +st.crop;
    let cw = w, ch = w / a;
    if (ch > h) { ch = h; cw = h * a; }
    const x = (w - cw) * st.cx, y = (h - ch) * st.cy;
    return [x, y, cw, ch];
  }
  function photoFilter(st) {
    return `brightness(${st.light}%) contrast(${st.contrast}%) saturate(${st.bw ? 0 : st.color}%)`;
  }
  function photoDraw(box) {
    if (!box.img) return;
    const src = photoTurned(box, 1400);
    const c = box.canvas, g = c.getContext('2d');
    c.width = src.width; c.height = src.height;
    g.filter = photoFilter(box.st);
    g.drawImage(src, 0, 0);
    g.filter = 'none';
    if (box.st.crop !== 'none') {
      const [x, y, w, h] = photoFrame(box.st, c.width, c.height);
      g.fillStyle = 'rgba(0,0,0,.55)';
      g.fillRect(0, 0, c.width, y); g.fillRect(0, y + h, c.width, c.height - y - h);
      g.fillRect(0, y, x, h); g.fillRect(x + w, y, c.width - x - w, h);
      g.strokeStyle = '#fff'; g.lineWidth = Math.max(2, c.width / 300);
      g.strokeRect(x, y, w, h);
    }
  }
  function photoSave(box, replace) {
    if (!box.img) return;
    const src = photoTurned(box, 8000);
    const [x, y, w, h] = photoFrame(box.st, src.width, src.height);
    const out = document.createElement('canvas');
    out.width = Math.round(w); out.height = Math.round(h);
    const g = out.getContext('2d');
    g.filter = photoFilter(box.st);
    g.drawImage(src, x, y, w, h, 0, 0, out.width, out.height);
    const png = box.mime === 'image/png';
    const url = out.toDataURL(png ? 'image/png' : 'image/jpeg', 0.92);
    const from = box.path;
    window.pine.blob({ what: 'photosave', path: from, b64: url, replace }).then(r => {
      if (r && r.saved) {
        // Android: the copy goes into the phone's gallery too, and Replace writes
        // over the picked file itself, not only PineOS's copy (LauncherActivity.savePicture).
        const phone = photoPhone();
        if (phone) try { phone.savePicture(url, r.saved, from, !!replace); } catch (_) {}
      }
      // The screen again, now showing the saved picture (or why it couldn't be saved).
      if (r && r.error) { const m = document.querySelector('.w-head small'); if (m) m.textContent = r.error; return; }
      send({ type: 'open', app: 'photo' });
    });
  }
  function photoPhone() {
    if (window.PineAndroid && window.PineAndroid.savePicture) return window.PineAndroid;
    return window.pineTestPhone || null;
  }
  // Vector: SVG drawings, edited on the drawing itself and kept across redraws.
  let vecBox = null;
  const VX_COLORS = ['#000000', '#ffffff', '#e53935', '#fb8c00', '#fdd835', '#43a047', '#1e88e5', '#8e24aa', '#6d4c41', '#9e9e9e', 'none'];
  const VX_MODES = [['select', '↖', 'Select and move'], ['rect', '▭', 'Draw a box'], ['ellipse', '◯', 'Draw a circle'], ['line', '╱', 'Draw a line'], ['pen', '✎', 'Draw freehand'], ['text', 'T', 'Add text']];
  const VX_NS = 'http://www.w3.org/2000/svg';
  function vectorMount(root) {
    const el = root.querySelector('.vx-view');
    if (!el) return;
    const key = el.dataset.path + '|' + el.dataset.ver;
    if (vecBox && vecBox.key === key) { if (vecBox.el !== el) el.replaceWith(vecBox.el); return; }
    const box = vecBox = { key, el, path: el.dataset.path, svg: null, sel: null, mode: 'select', target: 'fill', color: '#1e88e5', undo: [] };
    if (!window.pine || !window.pine.blob) { el.innerHTML = '<p class="a-quiet pdf-msg">Drawings are edited in the phone app.</p>'; return; }
    window.pine.blob({ what: 'svg', path: box.path }).then(r => {
      if (r.error) throw new Error(r.error);
      const svg = vxClean(r.text);
      if (!svg) throw new Error("it isn't a drawing this app can read");
      if (box === vecBox) vxBuild(box, svg);
    }).catch(e => { if (box === vecBox) pdfMsg(box, "Couldn't open this drawing: " + ((e && e.message) || e)); });
  }
  // Nothing in a drawing may run code or reach out: scripts, embedded pages,
  // event handlers and links other than to its own parts or pictures are taken out.
  function vxClean(text) {
    const doc = new DOMParser().parseFromString(text, 'image/svg+xml');
    const svg = doc.documentElement;
    if (!svg || svg.localName !== 'svg' || doc.getElementsByTagName('parsererror').length) return null;
    svg.querySelectorAll('script,foreignObject,iframe,object,embed,audio,video,set,animate,animateMotion,animateTransform').forEach(n => n.remove());
    for (const n of [svg, ...svg.querySelectorAll('*')]) for (const a of [...n.attributes]) {
      const name = a.name.toLowerCase(), v = a.value.trim().toLowerCase();
      if (name.startsWith('on')) n.removeAttribute(a.name);
      else if ((name === 'href' || name.endsWith(':href')) && !(v.startsWith('#') || v.startsWith('data:image/'))) n.removeAttribute(a.name);
    }
    return document.importNode(svg, true);
  }
  function vxBuild(box, svg) {
    const el = box.el;
    el.innerHTML = '';
    const h = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text) e.textContent = text; return e; };
    const btn = (label, aria, fn, cls) => { const b = h('button', cls || 'a-chip', label); if (aria) b.setAttribute('aria-label', aria); b.addEventListener('click', e => { e.stopPropagation(); fn(b); }); return b; };
    box.stage = h('div', 'vx-stage');
    const modes = h('div', 'vx-tools');
    box.modeBtns = VX_MODES.map(([m, label, aria]) => { const b = btn(label, aria, () => { box.mode = m; vxSync(box); }); b.dataset.mode = m; modes.appendChild(b); return b; });
    const acts = h('div', 'vx-tools');
    box.undoBtn = btn('Undo', 'Undo', () => vxUndo(box));
    box.delBtn = btn('Delete', 'Delete the selected shape', () => { if (!box.sel) return; vxKeep(box); box.sel.remove(); vxSelect(box, null); });
    box.frontBtn = btn('To front', 'Bring to front', () => { if (!box.sel) return; vxKeep(box); box.sel.parentNode.appendChild(box.sel); vxSelect(box, box.sel); });
    box.thinBtn = btn('Thinner', 'Thinner line', () => vxWidth(box, 1 / 1.5));
    box.thickBtn = btn('Thicker', 'Thicker line', () => vxWidth(box, 1.5));
    acts.append(box.undoBtn, box.delBtn, box.frontBtn, box.thinBtn, box.thickBtn);
    const colors = h('div', 'vx-colors');
    box.targetBtns = [['fill', 'Fill'], ['stroke', 'Line']].map(([t, label]) => { const b = btn(label, label + ' color', () => { box.target = t; vxSync(box); }); b.dataset.target = t; colors.appendChild(b); return b; });
    box.swatches = VX_COLORS.map(c => {
      const b = btn(c === 'none' ? '⌀' : '', c === 'none' ? 'No color' : 'Color ' + c, () => vxColor(box, c), 'vx-swatch');
      b.dataset.color = c; if (c !== 'none') b.style.background = c;
      colors.appendChild(b); return b;
    });
    box.textRow = h('div', 'vx-text');
    box.textIn = h('input'); box.textIn.id = 'vx-text'; box.textIn.setAttribute('aria-label', 'Text');
    let typing = false;
    box.textIn.addEventListener('focus', () => { typing = false; });
    box.textIn.addEventListener('input', () => {
      const t = box.sel; if (!t || t.localName !== 'text') return;
      if (!typing) { vxKeep(box); typing = true; }
      t.textContent = box.textIn.value; vxOutline(box);
    });
    box.textRow.append(box.textIn, btn('A−', 'Smaller text', () => vxFont(box, 1 / 1.25)), btn('A+', 'Bigger text', () => vxFont(box, 1.25)));
    const save = h('div', 'ph-save');
    box.replaceBtn = btn('Replace this drawing', 'Replace this drawing', b => {
      clearTimeout(b.disarm);
      if (!b.classList.contains('vx-armed')) {
        b.classList.add('vx-armed'); b.textContent = 'Tap again to replace ' + box.path.split('/').pop();
        b.disarm = setTimeout(() => { b.classList.remove('vx-armed'); b.textContent = 'Replace this drawing'; }, 6000);
        return;
      }
      b.classList.remove('vx-armed'); b.textContent = 'Replace this drawing';
      vxSave(box, true);
    }, 'a-chip');
    save.append(btn('Save a copy', 'Save a copy', () => vxSave(box, false), 'primary'), box.replaceBtn);
    el.append(box.stage, modes, acts, colors, box.textRow, save);
    vxSet(box, svg);
    vxPointer(box);
    vxSync(box);
  }
  function vxSet(box, svg) {
    if (!svg.getAttribute('viewBox')) {
      const w = parseFloat(svg.getAttribute('width')) || 0, hh = parseFloat(svg.getAttribute('height')) || 0;
      if (w && hh) svg.setAttribute('viewBox', `0 0 ${w} ${hh}`);
    }
    box.stage.innerHTML = '';
    box.stage.appendChild(svg);
    if (!svg.getAttribute('viewBox')) { try { const b = svg.getBBox(); if (b.width && b.height) svg.setAttribute('viewBox', `${b.x} ${b.y} ${b.width} ${b.height}`); } catch (_) {} }
    box.svg = svg;
    const vb = svg.viewBox.baseVal;
    box.unit = Math.max(vb && vb.width ? vb.width : 800, vb && vb.height ? vb.height : 600) / 100;
    box.ui = document.createElementNS(VX_NS, 'g');
    box.ui.setAttribute('class', 'vx-ui'); box.ui.setAttribute('pointer-events', 'none');
    box.outline = document.createElementNS(VX_NS, 'rect');
    for (const [k, v] of [['fill', 'none'], ['stroke', '#1e88e5'], ['stroke-width', '2'], ['stroke-dasharray', '6 4'], ['vector-effect', 'non-scaling-stroke']]) box.outline.setAttribute(k, v);
    box.ui.appendChild(box.outline);
    svg.appendChild(box.ui);
    vxSelect(box, null);
  }
  function vxSync(box) {
    box.modeBtns.forEach(b => b.classList.toggle('on', b.dataset.mode === box.mode));
    box.targetBtns.forEach(b => b.classList.toggle('on', b.dataset.target === box.target));
    box.swatches.forEach(b => b.classList.toggle('on', b.dataset.color === box.color));
    const s = box.sel;
    box.delBtn.disabled = box.frontBtn.disabled = !s;
    box.undoBtn.disabled = !box.undo.length;
    box.textRow.hidden = !(s && s.localName === 'text');
    if (!box.textRow.hidden && document.activeElement !== box.textIn) box.textIn.value = s.textContent;
  }
  // Where a finger is, in the drawing's own units (of `el`'s parent, or the drawing).
  function vxPoint(box, e, el) {
    const m = (el || box.svg).getScreenCTM();
    const p = box.svg.createSVGPoint(); p.x = e.clientX; p.y = e.clientY;
    return m ? p.matrixTransform(m.inverse()) : p;
  }
  function vxPick(box, t) {
    if (!t || !box.svg.contains(t) || t === box.svg || box.ui.contains(t)) return null;
    if (t.localName === 'tspan' || t.localName === 'textPath') t = t.closest('text') || t;
    if (t.closest('defs,clipPath,mask,pattern,marker,symbol')) return null;
    // The page under everything (a box as big as the drawing) isn't picked up.
    if (t.localName === 'rect') {
      try {
        const b = t.getBBox(), vb = box.svg.viewBox.baseVal;
        if (vb && vb.width && b.width >= vb.width * 0.98 && b.height >= vb.height * 0.98) return null;
      } catch (_) {}
    }
    return t;
  }
  function vxSelect(box, el) {
    box.sel = el;
    vxOutline(box);
    if (box.modeBtns) vxSync(box);
  }
  function vxOutline(box) {
    const o = box.outline, el = box.sel;
    if (!el || !el.isConnected) { o.setAttribute('visibility', 'hidden'); return; }
    try {
      const b = el.getBBox();
      const m = box.svg.getScreenCTM().inverse().multiply(el.getScreenCTM());
      const pad = box.unit * 0.8;
      o.setAttribute('x', b.x - pad / (m.a || 1)); o.setAttribute('y', b.y - pad / (m.d || 1));
      o.setAttribute('width', b.width + 2 * pad / (m.a || 1)); o.setAttribute('height', b.height + 2 * pad / (m.d || 1));
      o.setAttribute('transform', `matrix(${m.a} ${m.b} ${m.c} ${m.d} ${m.e} ${m.f})`);
      o.setAttribute('visibility', 'visible');
    } catch (_) { o.setAttribute('visibility', 'hidden'); }
  }
  function vxText(box) {
    const s = box.svg.cloneNode(true);
    s.querySelectorAll('.vx-ui').forEach(n => n.remove());
    const t = new XMLSerializer().serializeToString(s);
    return '<?xml version="1.0" encoding="UTF-8"?>\n' + t + '\n';
  }
  function vxKeep(box) {
    box.undo.push(vxText(box));
    if (box.undo.length > 40) box.undo.shift();
  }
  function vxUndo(box) {
    const t = box.undo.pop();
    if (!t) return;
    const svg = vxClean(t);
    if (svg) vxSet(box, svg);
    vxSync(box);
  }
  function vxPaint(el, prop, c) {
    el.style.setProperty(prop, c);
    if (el.localName === 'text') el.querySelectorAll('tspan').forEach(t => { if (t.style.getPropertyValue(prop) || t.getAttribute(prop)) t.style.setProperty(prop, c); });
  }
  function vxColor(box, c) {
    box.color = c;
    if (box.sel) {
      vxKeep(box);
      vxPaint(box.sel, box.target, c);
      if (box.target === 'stroke' && c !== 'none' && !(parseFloat(getComputedStyle(box.sel).strokeWidth) > 0)) box.sel.style.setProperty('stroke-width', box.unit * 0.5);
    }
    vxSync(box);
  }
  function vxWidth(box, k) {
    const s = box.sel; if (!s) return;
    vxKeep(box);
    const cs = getComputedStyle(s);
    if (cs.stroke === 'none') s.style.setProperty('stroke', box.color === 'none' ? '#000000' : box.color);
    const w = parseFloat(cs.strokeWidth) || box.unit * 0.3;
    s.style.setProperty('stroke-width', Math.max(box.unit * 0.05, w * k).toFixed(2));
    vxOutline(box);
  }
  function vxFont(box, k) {
    const s = box.sel; if (!s || s.localName !== 'text') return;
    vxKeep(box);
    const f = parseFloat(getComputedStyle(s).fontSize) || box.unit * 5;
    s.style.setProperty('font-size', (f * k).toFixed(1) + 'px');
    s.querySelectorAll('tspan').forEach(t => t.style.removeProperty('font-size'));
    vxOutline(box);
  }
  function vxMake(box, tag, attrs) {
    const n = document.createElementNS(VX_NS, tag);
    for (const k in attrs) n.setAttribute(k, attrs[k]);
    box.svg.insertBefore(n, box.ui);
    return n;
  }
  function vxPointer(box) {
    const st = box.stage;
    let act = null;
    st.addEventListener('pointerdown', e => {
      if (!box.svg) return;
      const p = vxPoint(box, e);
      const fill = box.color, u = box.unit;
      const line = fill === 'none' || fill === '#ffffff' ? '#000000' : fill;
      if (box.mode === 'select') {
        const t = vxPick(box, e.target);
        vxSelect(box, t);
        if (!t) return;
        // Moving: a translate in front of what the shape already has.
        let tr = t.getAttribute('transform') || '', dx0 = 0, dy0 = 0;
        const mm = /^\s*translate\(\s*(-?[\d.e+-]+)[\s,]+(-?[\d.e+-]+)\s*\)\s*/.exec(tr);
        if (mm) { dx0 = +mm[1]; dy0 = +mm[2]; tr = tr.slice(mm[0].length); }
        act = { kind: 'move', el: t, p0: vxPoint(box, e, t.parentNode), x0: e.clientX, y0: e.clientY, dx0, dy0, rest: tr, moved: false };
      } else if (box.mode === 'text') {
        vxKeep(box);
        const t = vxMake(box, 'text', { x: p.x.toFixed(1), y: p.y.toFixed(1), 'font-size': (u * 6).toFixed(1), 'font-family': 'sans-serif', fill: fill === 'none' ? '#000000' : fill });
        t.textContent = 'Text';
        box.mode = 'select';
        vxSelect(box, t);
        box.textIn.value = 'Text';
        // After the tap is over, or the tap itself takes the keyboard away again.
        e.preventDefault();
        setTimeout(() => { box.textIn.focus(); box.textIn.select(); }, 0);
        return;
      } else {
        vxKeep(box);
        const sw = (u * (box.mode === 'rect' || box.mode === 'ellipse' ? 0.4 : 0.8)).toFixed(2);
        const n = box.mode === 'rect' ? vxMake(box, 'rect', { x: p.x, y: p.y, width: 0, height: 0, fill, stroke: line, 'stroke-width': sw })
          : box.mode === 'ellipse' ? vxMake(box, 'ellipse', { cx: p.x, cy: p.y, rx: 0, ry: 0, fill, stroke: line, 'stroke-width': sw })
          : box.mode === 'line' ? vxMake(box, 'line', { x1: p.x, y1: p.y, x2: p.x, y2: p.y, stroke: line, 'stroke-width': sw, 'stroke-linecap': 'round' })
          : vxMake(box, 'path', { d: `M${p.x.toFixed(1)} ${p.y.toFixed(1)}`, fill: 'none', stroke: line, 'stroke-width': sw, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' });
        act = { kind: box.mode, el: n, p0: p, pts: [p] };
      }
      try { st.setPointerCapture(e.pointerId); } catch (_) {}
      e.preventDefault();
    });
    st.addEventListener('pointermove', e => {
      if (!act) return;
      const n = act.el;
      if (act.kind === 'move') {
        if (!act.moved && Math.hypot(e.clientX - act.x0, e.clientY - act.y0) < 4) return;
        if (!act.moved) { vxKeep(box); act.moved = true; }
        const p = vxPoint(box, e, n.parentNode);
        const dx = act.dx0 + p.x - act.p0.x, dy = act.dy0 + p.y - act.p0.y;
        n.setAttribute('transform', `translate(${dx.toFixed(2)} ${dy.toFixed(2)})${act.rest ? ' ' + act.rest : ''}`);
        vxOutline(box);
        return;
      }
      const p = vxPoint(box, e), a = act.p0;
      if (act.kind === 'rect') { n.setAttribute('x', Math.min(a.x, p.x)); n.setAttribute('y', Math.min(a.y, p.y)); n.setAttribute('width', Math.abs(p.x - a.x)); n.setAttribute('height', Math.abs(p.y - a.y)); }
      else if (act.kind === 'ellipse') { n.setAttribute('cx', (a.x + p.x) / 2); n.setAttribute('cy', (a.y + p.y) / 2); n.setAttribute('rx', Math.abs(p.x - a.x) / 2); n.setAttribute('ry', Math.abs(p.y - a.y) / 2); }
      else if (act.kind === 'line') { n.setAttribute('x2', p.x); n.setAttribute('y2', p.y); }
      else { n.setAttribute('d', n.getAttribute('d') + ` L${p.x.toFixed(1)} ${p.y.toFixed(1)}`); }
    });
    const end = () => {
      if (!act) return;
      const a = act; act = null;
      if (a.kind === 'move') return;
      const n = a.el, u = box.unit;
      // A tap, not a drag: a shape of a usual size there.
      let b = { width: 0, height: 0 }; try { b = n.getBBox(); } catch (_) {}
      if (b.width < u && b.height < u) {
        const s = u * 10;
        if (a.kind === 'rect') { n.setAttribute('x', a.p0.x - s / 2); n.setAttribute('y', a.p0.y - s / 2); n.setAttribute('width', s); n.setAttribute('height', s); }
        else if (a.kind === 'ellipse') { n.setAttribute('rx', s / 2); n.setAttribute('ry', s / 2); }
        else if (a.kind === 'line') { n.setAttribute('x2', a.p0.x + s); }
        else { n.remove(); box.undo.pop(); vxSync(box); return; }
      }
      if (a.kind !== 'pen') box.mode = 'select';
      vxSelect(box, n);
    };
    st.addEventListener('pointerup', end); st.addEventListener('pointercancel', end);
  }
  function vxSave(box, replace) {
    if (!box.svg) return;
    const from = box.path;
    window.pine.blob({ what: 'vectorsave', path: from, text: vxText(box), replace }).then(r => {
      if (r && r.error) { const m = document.querySelector('.w-head small'); if (m) m.textContent = r.error; return; }
      send({ type: 'open', app: 'vector' });
    });
  }
  function pdfMsg(box, text) { box.el.innerHTML = ''; const p = document.createElement('p'); p.className = 'a-quiet pdf-msg'; p.textContent = text; box.el.appendChild(p); }
  function pdfMount(root) {
    const ph = root.querySelector('.pdf-view');
    if (!ph) return;
    const key = ph.dataset.path + '|' + ph.dataset.ver, zoom = +ph.dataset.zoom || 100;
    if (pdfBox && pdfBox.key === key) {
      if (pdfBox.el !== ph) ph.replaceWith(pdfBox.el);
      if (pdfBox.zoom !== zoom) { pdfBox.zoom = zoom; pdfLayout(pdfBox); }
      return;
    }
    if (pdfBox && pdfBox.doc) pdfBox.doc.destroy();
    const box = pdfBox = { key, el: ph, zoom, path: ph.dataset.path, sizes: [], pages: [] };
    if (!window.pine || !window.pine.blob) return pdfMsg(box, 'PDF pages show in the phone app.');
    Promise.all([pdfjs(), window.pine.blob({ what: 'pdf', path: box.path })]).then(async ([lib, r]) => {
      if (box !== pdfBox) return;
      if (r.error) throw new Error(r.error);
      const bin = atob(r.b64), bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      const doc = await lib.getDocument({ data: bytes, isEvalSupported: false }).promise;
      if (box !== pdfBox) { doc.destroy(); return; }
      box.doc = doc;
      const first = (await doc.getPage(1)).getViewport({ scale: 1 });
      for (let i = 0; i < doc.numPages; i++) box.sizes.push([first.width, first.height]);
      box.el.innerHTML = '';
      box.count = document.createElement('div'); box.count.className = 'pdf-count';
      box.list = document.createElement('div'); box.list.className = 'pdf-pages';
      box.el.append(box.count, box.list);
      for (let i = 0; i < doc.numPages; i++) {
        const d = document.createElement('div'); d.className = 'pdf-page'; d.dataset.n = i + 1;
        box.list.appendChild(d); box.pages.push(d);
      }
      box.seen = new IntersectionObserver(es => es.forEach(e => {
        const n = +e.target.dataset.n;
        if (e.isIntersecting) pdfDraw(box, n);
      }), { rootMargin: '800px 0px' });
      box.pages.forEach(p => box.seen.observe(p));
      box.count.textContent = `Page 1 of ${doc.numPages}`;
      pdfLayout(box);
    }).catch(e => { if (box === pdfBox) pdfMsg(box, "Couldn't open this PDF: " + ((e && e.message) || e)); });
  }
  // "Page 3 of 12": the page across the upper third of the screen.
  function pdfCount() {
    const box = pdfBox;
    if (!box || !box.count || !box.el.isConnected) return;
    const y = window.innerHeight / 3;
    let n = 1;
    for (const p of box.pages) { if (p.getBoundingClientRect().top <= y) n = +p.dataset.n; else break; }
    const t = `Page ${n} of ${box.pages.length}`;
    if (box.count.textContent !== t) box.count.textContent = t;
  }
  document.addEventListener('scroll', pdfCount, { capture: true, passive: true });
  function pdfLayout(box) {
    if (!box.pages.length) return;
    const w = Math.max(200, (box.el.clientWidth || 340) - 8) * box.zoom / 100;
    box.pages.forEach((p, i) => {
      const [pw, ph] = box.sizes[i];
      p.style.width = w + 'px'; p.style.height = (w * ph / pw) + 'px';
      if (p.dataset.drawn && p.dataset.drawn !== String(w)) { p.dataset.drawn = ''; p.innerHTML = ''; }
    });
    box.width = w;
    box.pages.forEach(p => { box.seen.unobserve(p); box.seen.observe(p); });
  }
  async function pdfDraw(box, n) {
    const p = box.pages[n - 1], w = box.width;
    if (!p || p.dataset.drawn === String(w) || p.dataset.busy === String(w)) return;
    p.dataset.busy = String(w);
    try {
      const page = await box.doc.getPage(n);
      const base = page.getViewport({ scale: 1 });
      if (Math.abs(base.width - box.sizes[n - 1][0]) > .5 || Math.abs(base.height - box.sizes[n - 1][1]) > .5) {
        box.sizes[n - 1] = [base.width, base.height];
        p.style.height = (w * base.height / base.width) + 'px';
      }
      // Sharp on the phone's screen, but not more pixels than a phone can hold.
      let scale = w / base.width * (window.devicePixelRatio || 1);
      const most = 12e6 / (base.width * base.height);
      if (scale * scale > most) scale = Math.sqrt(most);
      const vp = page.getViewport({ scale });
      const c = document.createElement('canvas');
      c.width = Math.floor(vp.width); c.height = Math.floor(vp.height);
      await page.render({ canvasContext: c.getContext('2d'), viewport: vp }).promise;
      if (box.width !== w) return;
      p.innerHTML = ''; p.appendChild(c); p.dataset.drawn = String(w);
    } catch (e) {
      p.textContent = "This page couldn't be drawn.";
    } finally { if (p.dataset.busy === String(w)) p.dataset.busy = ''; }
  }

  // The phone's own file picker (Android: LauncherActivity.pick); the file comes back opened in the app.
  function picker() {
    if (window.PineAndroid && window.PineAndroid.pick) return app => window.PineAndroid.pick(app);
    return window.pineTestPick || null;
  }

  function pad(n) { return String(n).padStart(2, '0'); }
  function left(ms) {
    const s = Math.max(0, Math.ceil(ms / 1000));
    const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60);
    return h ? `${h}:${pad(m)}:${pad(s % 60)}` : `${m}:${pad(s % 60)}`;
  }
  function sw(ms) {
    const cs = Math.floor(ms / 10);
    return `${pad(Math.floor(cs / 6000))}:${pad(Math.floor(cs / 100) % 60)}.${pad(cs % 100)}`;
  }

  function tick() {
    const now = Date.now();
    document.querySelectorAll('[data-until]').forEach(el => { const u = +el.dataset.until; if (u) el.textContent = left(u - now); });
    document.querySelectorAll('[data-since]').forEach(el => {
      const since = +el.dataset.since; if (!since) return;
      el.textContent = sw(+el.dataset.base + (now - since));
    });
  }

  // Alarms and timers show up as notifications marked .alert: beep and buzz once each.
  function beep() {
    // The Android app rings them itself (JoyRing.kt), also with the screen off.
    try { if (window.PineAndroid && PineAndroid.rings && PineAndroid.rings()) return; } catch (_) {}
    try {
      const C = window.AudioContext || window.webkitAudioContext; if (!C) return;
      const ctx = new C();
      [0, 0.35, 0.7].forEach(t => {
        const o = ctx.createOscillator(), g = ctx.createGain();
        o.frequency.value = 880; o.connect(g); g.connect(ctx.destination);
        g.gain.setValueAtTime(0.0001, ctx.currentTime + t);
        g.gain.exponentialRampToValueAtTime(0.4, ctx.currentTime + t + 0.02);
        g.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + t + 0.25);
        o.start(ctx.currentTime + t); o.stop(ctx.currentTime + t + 0.3);
      });
    } catch (_) {}
    try { navigator.vibrate && navigator.vibrate([300, 120, 300, 120, 300]); } catch (_) {}
  }
  function alerts(root) {
    let fresh = false;
    (root || document).querySelectorAll('.p-note.alert[data-id]').forEach(n => {
      if (!seenAlerts.has(n.dataset.id)) { seenAlerts.add(n.dataset.id); fresh = true; }
    });
    if (fresh && !firstAlerts) beep();
    firstAlerts = false;
  }

  document.addEventListener('input', e => {
    const el = e.target;
    if (!el.dataset || !el.dataset.live) return;
    clearTimeout(liveTimer);
    liveTimer = setTimeout(() => send({ type: 'app_call', method: el.dataset.live, args: { query: el.value, ui: true } }), 250);
  });

  document.addEventListener('keydown', e => {
    const el = e.target;
    if (e.key !== 'Enter' || !el.dataset || el.tagName === 'TEXTAREA') return;
    const form = el.closest && el.closest('[data-form]');
    if (!form || !el.hasAttribute('data-enter')) return;
    const go = form.querySelector('[data-submit]');
    if (go) { e.preventDefault(); click(go); }
  });

  // Writer's editor: keep it in view above the on-screen keyboard.
  function editorInView() {
    const ed = document.activeElement && document.activeElement.closest && document.activeElement.closest('.w-edit');
    if (ed) ed.scrollIntoView({ block: 'start', behavior: 'smooth' });
  }
  document.addEventListener('focusin', e => { if (e.target.closest && e.target.closest('.w-edit')) setTimeout(editorInView, 350); });
  if (window.visualViewport) window.visualViewport.addEventListener('resize', editorInView);

  setInterval(tick, 250);
  window.pineApps = { click, save, restore, tick, closeViewer };
})();
