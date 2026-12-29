// The characters that can stand in the middle of Joy Space. Each is one SVG
// (viewBox 0 0 120 150, standing on y ≈ 124) with the same moving parts, so
// space.js can bring any of them to life: .pm-eyes (blink, sleep), .pm-pupils
// (follow the finger), .pm-hand-r (wave). Ids get a suffix so a picker can
// show them next to the one on the floor.
(function () {
  const eyes = (lx, rx, y, r, pr, white) =>
    `<g class="pm-eyes"><circle cx="${lx}" cy="${y}" r="${r}" fill="${white || '#fff'}"/><circle cx="${rx}" cy="${y}" r="${r}" fill="${white || '#fff'}"/>` +
    `<g class="pm-pupils"><circle cx="${lx + 1}" cy="${y + 1}" r="${pr}" fill="#16132e"/><circle cx="${rx + 1}" cy="${y + 1}" r="${pr}" fill="#16132e"/>` +
    `<circle cx="${lx - 1}" cy="${y - 2}" r="${pr * 0.35}" fill="#fff"/><circle cx="${rx - 1}" cy="${y - 2}" r="${pr * 0.35}" fill="#fff"/></g></g>`;
  // A mouth: the smile it wears, and an open one that shows while Joy is talking.
  const mouth = (cx, cy, w, color, inside) =>
    `<g class="pm-mouth"><path class="pm-smile" d="M${cx - w} ${cy} Q${cx} ${cy + w * 0.9} ${cx + w} ${cy}" stroke="${color}" stroke-width="2.4" fill="none" stroke-linecap="round"/>` +
    `<ellipse class="pm-open" cx="${cx}" cy="${cy + w * 0.35}" rx="${w * 0.75}" ry="${w * 0.6}" fill="${inside || '#5a1630'}"/></g>`;
  const grad = (id, stops, cx) => `<radialGradient id="${id}" cx="${cx || '38%'}" cy="30%" r="75%">` +
    stops.map((c, i) => `<stop offset="${i / (stops.length - 1)}" stop-color="${c}"/>`).join('') + '</radialGradient>';

  const ART = {
    atom: s => `<defs>${grad('pmg' + s, ['#ffe08a', '#ffb52e', '#d9750f'])}${grad('pmv' + s, ['#2a2550', '#0c0a1f'], '50%')}` +
      `<radialGradient id="pml${s}" cx="50%" cy="50%" r="50%"><stop offset="0" stop-color="#fff"/><stop offset=".5" stop-color="#bff8ef"/><stop offset="1" stop-color="#2ee3c7" stop-opacity="0"/></radialGradient></defs>` +
      `<line x1="60" y1="20" x2="60" y2="8" stroke="#e9e6ff" stroke-width="2.5"/><circle class="pm-sbot-tip" cx="60" cy="7" r="4.5" fill="#fff"/>` +
      `<rect x="14" y="36" width="10" height="24" rx="5" fill="#8b7cff"/><rect x="96" y="36" width="10" height="24" rx="5" fill="#8b7cff"/>` +
      `<rect x="20" y="20" width="80" height="58" rx="28" fill="url(#pmg${s})"/><rect x="29" y="31" width="62" height="36" rx="18" fill="url(#pmv${s})"/>` +
      eyes(47, 73, 47, 8, 4.2) + mouth(60, 60, 6, '#9ff7e8', '#2ee3c7') +
      `<circle cx="73" cy="47" r="11" fill="none" stroke="#e9e6ff" stroke-width="2.5"/><line x1="81" y1="55" x2="87" y2="61" stroke="#e9e6ff" stroke-width="3" stroke-linecap="round"/>` +
      `<path d="M40 80 Q60 76 80 80 L76 116 Q60 124 44 116 Z" fill="url(#pmg${s})"/>` +
      `<circle cx="60" cy="98" r="10" fill="url(#pml${s})"/><circle cx="60" cy="98" r="5" fill="#fff"/>` +
      `<circle class="pm-hand l" cx="24" cy="96" r="8" fill="url(#pmg${s})"/><circle class="pm-hand pm-hand-r r" cx="96" cy="96" r="8" fill="url(#pmg${s})"/>`,

    pip: s => `<defs>${grad('pip' + s, ['#ffd9a8', '#ffa24a', '#e07a1f'])}</defs>` +
      `<path d="M84 112 C106 108 110 84 98 74" stroke="#e98a2c" stroke-width="9" fill="none" stroke-linecap="round"/>` +
      `<ellipse cx="60" cy="102" rx="25" ry="22" fill="url(#pip${s})"/><ellipse cx="60" cy="107" rx="13" ry="13" fill="#fff1dc"/>` +
      `<ellipse cx="48" cy="123" rx="9" ry="5" fill="#e98a2c"/><ellipse cx="72" cy="123" rx="9" ry="5" fill="#e98a2c"/>` +
      `<path d="M28 46 L35 12 L57 34 Z" fill="#ffa24a"/><path d="M92 46 L85 12 L63 34 Z" fill="#ffa24a"/>` +
      `<path d="M34 39 L37 21 L50 34 Z" fill="#ffb3c7"/><path d="M86 39 L83 21 L70 34 Z" fill="#ffb3c7"/>` +
      `<ellipse cx="60" cy="53" rx="35" ry="29" fill="url(#pip${s})"/>` +
      `<path d="M50 26 Q60 32 70 26 M54 31 Q60 35 66 31" stroke="#e07a1f" stroke-width="2.5" fill="none" stroke-linecap="round"/>` +
      eyes(46, 74, 52, 8.5, 4.6) +
      `<path d="M56 63 L64 63 L60 67 Z" fill="#ff6b8a"/>` + mouth(60, 69, 5.5, '#7a3b10') +
      `<path d="M28 61 L43 64 M28 68 L43 67 M92 61 L77 64 M92 68 L77 67" stroke="#fff" stroke-width="1.5" stroke-linecap="round" opacity=".85"/>` +
      `<circle class="pm-hand l" cx="37" cy="98" r="7" fill="url(#pip${s})"/><circle class="pm-hand pm-hand-r r" cx="83" cy="98" r="7" fill="url(#pip${s})"/>`,

    kit: s => `<defs>${grad('kit' + s, ['#ffb27a', '#ff6a2b', '#c9461a'])}</defs>` +
      `<path d="M80 114 C112 114 114 80 96 68 C100 88 92 100 78 104 Z" fill="url(#kit${s})"/><path d="M96 68 C105 73 108 84 103 92 C101 83 99 76 96 68 Z" fill="#fff"/>` +
      `<ellipse cx="60" cy="102" rx="23" ry="21" fill="url(#kit${s})"/><path d="M47 90 Q60 122 73 90 Q60 97 47 90 Z" fill="#fff6ee"/>` +
      `<ellipse cx="48" cy="123" rx="8" ry="5" fill="#3a2218"/><ellipse cx="72" cy="123" rx="8" ry="5" fill="#3a2218"/>` +
      `<path d="M27 47 L31 9 L55 32 Z" fill="url(#kit${s})"/><path d="M93 47 L89 9 L65 32 Z" fill="url(#kit${s})"/>` +
      `<path d="M29 22 L31 9 L40 18 Z" fill="#3a2218"/><path d="M91 22 L89 9 L80 18 Z" fill="#3a2218"/>` +
      `<path d="M22 46 Q60 20 98 46 Q92 76 60 84 Q28 76 22 46 Z" fill="url(#kit${s})"/>` +
      `<path d="M26 52 Q44 60 52 80 Q32 74 26 52 Z" fill="#fff"/><path d="M94 52 Q76 60 68 80 Q88 74 94 52 Z" fill="#fff"/>` +
      `<path d="M49 67 Q60 86 71 67 Q60 73 49 67 Z" fill="#fff"/>` +
      eyes(46, 74, 53, 7.5, 4.2) +
      `<ellipse cx="60" cy="73" rx="4.5" ry="3.2" fill="#2a1a12"/>` + mouth(60, 78, 4.5, '#2a1a12') +
      `<circle class="pm-hand l" cx="39" cy="98" r="6.5" fill="url(#kit${s})"/><circle class="pm-hand pm-hand-r r" cx="81" cy="98" r="6.5" fill="url(#kit${s})"/>`,

    astro: s => `<defs>${grad('ast' + s, ['#ffffff', '#e8ecf6', '#b9c2d9'])}${grad('asv' + s, ['#5b47d9', '#1d1650', '#0c0a1f'], '40%')}</defs>` +
      `<rect x="30" y="82" width="60" height="34" rx="10" fill="#9aa4bd"/>` +
      `<rect x="42" y="112" width="14" height="14" rx="5" fill="url(#ast${s})"/><rect x="64" y="112" width="14" height="14" rx="5" fill="url(#ast${s})"/>` +
      `<rect x="37" y="78" width="46" height="42" rx="16" fill="url(#ast${s})"/>` +
      `<rect x="50" y="90" width="20" height="13" rx="3" fill="#8b7cff"/><circle cx="55" cy="96.5" r="2.2" fill="#2ee3c7"/><circle cx="65" cy="96.5" r="2.2" fill="#ff5fa3"/>` +
      `<line x1="60" y1="17" x2="60" y2="7" stroke="#e9e6ff" stroke-width="2.5"/><circle class="pm-sbot-tip" cx="60" cy="6" r="4" fill="#ff5fa3"/>` +
      `<circle cx="60" cy="50" r="34" fill="url(#ast${s})" stroke="#b8c0d6" stroke-width="2"/>` +
      `<ellipse cx="60" cy="52" rx="25" ry="20" fill="url(#asv${s})"/>` +
      eyes(50, 70, 50, 6.5, 3.6, '#e6fbff') + mouth(60, 62, 5, '#e6fbff', '#ff8fb1') +
      `<path d="M42 42 Q48 35 57 34" stroke="#fff" stroke-width="3" fill="none" stroke-linecap="round" opacity=".55"/>` +
      `<circle class="pm-hand l" cx="31" cy="98" r="8" fill="url(#ast${s})"/><circle class="pm-hand pm-hand-r r" cx="89" cy="98" r="8" fill="url(#ast${s})"/>`,

    bloop: s => `<defs>${grad('blo' + s, ['#c8ffb0', '#48d47e', '#1f9e57'])}</defs>` +
      `<path d="M22 118 Q16 70 40 50 Q60 34 80 50 Q104 70 98 118 Q88 126 78 118 Q70 128 60 120 Q50 128 42 118 Q32 126 22 118 Z" fill="url(#blo${s})"/>` +
      `<ellipse cx="42" cy="60" rx="9" ry="5" fill="#fff" opacity=".55" transform="rotate(-32 42 60)"/><circle cx="54" cy="52" r="2.5" fill="#fff" opacity=".6"/>` +
      eyes(48, 72, 80, 10, 5) +
      mouth(60, 98, 9, '#145c33', '#0f4426') +
      `<circle cx="38" cy="96" r="4" fill="#ff8fb1" opacity=".55"/><circle cx="82" cy="96" r="4" fill="#ff8fb1" opacity=".55"/>` +
      `<circle class="pm-hand l" cx="18" cy="98" r="7" fill="url(#blo${s})"/><circle class="pm-hand pm-hand-r r" cx="102" cy="98" r="7" fill="url(#blo${s})"/>`,

    nova: s => `<defs>${grad('nov' + s, ['#fffbe0', '#ffd25e', '#ff8a3d'], '45%')}` +
      `<radialGradient id="nog${s}" cx="50%" cy="50%" r="50%"><stop offset="0" stop-color="#b9adff" stop-opacity=".75"/><stop offset="1" stop-color="#8b7cff" stop-opacity="0"/></radialGradient></defs>` +
      `<circle cx="60" cy="68" r="46" fill="url(#nog${s})"/>` +
      `<g class="pm-orbit"><path d="M18 52 l2 5 5 2 -5 2 -2 5 -2 -5 -5 -2 5 -2z" fill="#fff"/><path d="M104 84 l1.6 4 4 1.6 -4 1.6 -1.6 4 -1.6 -4 -4 -1.6 4 -1.6z" fill="#bff8ef"/><path d="M76 16 l1.4 3.4 3.4 1.4 -3.4 1.4 -1.4 3.4 -1.4 -3.4 -3.4 -1.4 3.4 -1.4z" fill="#ffd25e"/></g>` +
      `<path d="M60 22 L71 52 L103 55 L78 75 L87 108 L60 91 L33 108 L42 75 L17 55 L49 52 Z" fill="url(#nov${s})" stroke="#fff3c4" stroke-width="2.5" stroke-linejoin="round"/>` +
      eyes(52, 68, 63, 6.5, 3.6) +
      mouth(60, 75, 6, '#9a4a10') +
      `<circle cx="45" cy="73" r="3" fill="#ff8fb1" opacity=".6"/><circle cx="75" cy="73" r="3" fill="#ff8fb1" opacity=".6"/>` +
      `<circle class="pm-hand l" cx="20" cy="55" r="5" fill="#fff3c4"/><circle class="pm-hand pm-hand-r r" cx="100" cy="55" r="5" fill="#fff3c4"/>`,
  };

  // Where things go on each character: the top of the head (hats), the eyes (glasses),
  // the shoulders (capes), and how wide the head is.
  const FIT = {
    atom: { top: 21, cx: 60, eyeY: 47, eyes: [47, 73], head: 80, neck: 80 },
    pip: { top: 27, cx: 60, eyeY: 52, eyes: [46, 74], head: 70, neck: 82 },
    kit: { top: 27, cx: 60, eyeY: 53, eyes: [46, 74], head: 72, neck: 84 },
    astro: { top: 17, cx: 60, eyeY: 50, eyes: [50, 70], head: 68, neck: 80 },
    bloop: { top: 42, cx: 60, eyeY: 80, eyes: [48, 72], head: 66, neck: 100 },
    nova: { top: 30, cx: 60, eyeY: 63, eyes: [52, 68], head: 44, neck: 84 },
  };
  const OUTFITS = {
    hat: [['', 'No hat'], ['santa', 'Santa hat'], ['party', 'Party hat'], ['top', 'Top hat'], ['crown', 'Crown'], ['cap', 'Cap'], ['flower', 'Flower'], ['wizard', 'Wizard hat']],
    glasses: [['', 'No glasses'], ['round', 'Round glasses'], ['shades', 'Star shades'], ['heart', 'Heart glasses']],
    cape: [['', 'No cape'], ['red', 'Red cape'], ['violet', 'Violet cape'], ['gold', 'Gold cape']],
  };
  function hat(kind, f, s) {
    const w = Math.max(30, Math.min(60, f.head * 0.62)), x = f.cx, y = f.top;
    switch (kind) {
      case 'santa': return `<g class="pm-hat"><path d="M${x - w / 2} ${y + 4} Q${x - w * 0.1} ${y - w * 0.95} ${x + w * 0.62} ${y - w * 0.45} L${x + w / 2} ${y + 4} Z" fill="#e23a3a"/>` +
        `<circle cx="${x + w * 0.64}" cy="${y - w * 0.42}" r="${w * 0.12}" fill="#fff"/><rect x="${x - w / 2 - 3}" y="${y - 1}" width="${w + 6}" height="${w * 0.2}" rx="${w * 0.1}" fill="#fff"/></g>`;
      case 'party': return `<g class="pm-hat"><path d="M${x - w * 0.32} ${y + 3} L${x} ${y - w * 0.95} L${x + w * 0.32} ${y + 3} Z" fill="#ff5fa3"/>` +
        `<path d="M${x - w * 0.2} ${y - w * 0.3} L${x + w * 0.24} ${y - w * 0.12} M${x - w * 0.1} ${y - w * 0.62} L${x + w * 0.14} ${y - w * 0.5}" stroke="#ffd25e" stroke-width="3"/><circle cx="${x}" cy="${y - w * 0.98}" r="${w * 0.1}" fill="#2ee3c7"/></g>`;
      case 'top': return `<g class="pm-hat"><rect x="${x - w * 0.5}" y="${y - 1}" width="${w}" height="${w * 0.12}" rx="2" fill="#1a1730"/><rect x="${x - w * 0.3}" y="${y - w * 0.62}" width="${w * 0.6}" height="${w * 0.64}" rx="3" fill="#1a1730"/>` +
        `<rect x="${x - w * 0.3}" y="${y - w * 0.14}" width="${w * 0.6}" height="${w * 0.1}" fill="#8b7cff"/></g>`;
      case 'crown': return `<g class="pm-hat"><path d="M${x - w * 0.4} ${y + 2} L${x - w * 0.42} ${y - w * 0.38} L${x - w * 0.2} ${y - w * 0.16} L${x} ${y - w * 0.48} L${x + w * 0.2} ${y - w * 0.16} L${x + w * 0.42} ${y - w * 0.38} L${x + w * 0.4} ${y + 2} Z" fill="#ffc24b" stroke="#d98a10" stroke-width="1.5" stroke-linejoin="round"/>` +
        `<circle cx="${x}" cy="${y - w * 0.12}" r="${w * 0.07}" fill="#ff5fa3"/><circle cx="${x - w * 0.24}" cy="${y - w * 0.06}" r="${w * 0.05}" fill="#2ee3c7"/><circle cx="${x + w * 0.24}" cy="${y - w * 0.06}" r="${w * 0.05}" fill="#2ee3c7"/></g>`;
      case 'cap': return `<g class="pm-hat"><path d="M${x - w * 0.45} ${y + 4} Q${x - w * 0.45} ${y - w * 0.5} ${x} ${y - w * 0.5} Q${x + w * 0.45} ${y - w * 0.5} ${x + w * 0.45} ${y + 4} Z" fill="#2e7cf6"/>` +
        `<path d="M${x + w * 0.1} ${y + 3} Q${x + w * 0.75} ${y - 2} ${x + w * 0.85} ${y + 6} L${x + w * 0.2} ${y + 7} Z" fill="#1b5fd0"/><circle cx="${x}" cy="${y - w * 0.5}" r="${w * 0.06}" fill="#fff"/></g>`;
      case 'flower': return `<g class="pm-hat">${[0, 72, 144, 216, 288].map(a => `<circle cx="${x + w * 0.3 + Math.cos(a * Math.PI / 180) * w * 0.13}" cy="${y - 2 + Math.sin(a * Math.PI / 180) * w * 0.13}" r="${w * 0.1}" fill="#ff8fb1"/>`).join('')}<circle cx="${x + w * 0.3}" cy="${y - 2}" r="${w * 0.08}" fill="#ffd25e"/></g>`;
      case 'wizard': return `<g class="pm-hat"><path d="M${x - w * 0.5} ${y + 3} Q${x} ${y - 4} ${x + w * 0.5} ${y + 3} L${x + w * 0.3} ${y - 2} L${x + w * 0.12} ${y - w * 1.05} Q${x - w * 0.05} ${y - w * 0.9} ${x - w * 0.3} ${y - 2} Z" fill="#5b3fd9"/>` +
        `<path d="M${x} ${y - w * 0.5} l2 4 4 1 -3 3 1 4 -4 -2 -4 2 1 -4 -3 -3 4 -1z" fill="#ffd25e"/></g>`;
    }
    return '';
  }
  function specs(kind, f) {
    const [l, r] = f.eyes, y = f.eyeY, d = (r - l) / 2, rr = Math.min(11, d * 0.85);
    switch (kind) {
      case 'round': return `<g class="pm-glasses" fill="none" stroke="#1a1730" stroke-width="2.4"><circle cx="${l}" cy="${y}" r="${rr}"/><circle cx="${r}" cy="${y}" r="${rr}"/><path d="M${l + rr} ${y} Q${(l + r) / 2} ${y - 4} ${r - rr} ${y}"/></g>`;
      case 'shades': return `<g class="pm-glasses">${[l, r].map(c => `<path d="M${c} ${y - rr} l${rr * 0.3} ${rr * 0.65} ${rr * 0.7} ${rr * 0.1} -${rr * 0.52} ${rr * 0.47} ${rr * 0.16} ${rr * 0.74} -${rr * 0.64} -${rr * 0.37} -${rr * 0.64} ${rr * 0.37} ${rr * 0.16} -${rr * 0.74} -${rr * 0.52} -${rr * 0.47} ${rr * 0.7} -${rr * 0.1}z" fill="#1a1730" stroke="#ffd25e" stroke-width="1.5"/>`).join('')}` +
        `<path d="M${l + rr * 0.6} ${y} L${r - rr * 0.6} ${y}" stroke="#ffd25e" stroke-width="2"/></g>`;
      case 'heart': return `<g class="pm-glasses">${[l, r].map(c => `<path d="M${c} ${y + rr * 0.8} C${c - rr * 1.4} ${y - rr * 0.1} ${c - rr * 0.6} ${y - rr * 1.2} ${c} ${y - rr * 0.35} C${c + rr * 0.6} ${y - rr * 1.2} ${c + rr * 1.4} ${y - rr * 0.1} ${c} ${y + rr * 0.8}Z" fill="#ff5fa3" opacity=".88" stroke="#c2185b" stroke-width="1.2"/>`).join('')}` +
        `<path d="M${l + rr * 0.7} ${y - 2} L${r - rr * 0.7} ${y - 2}" stroke="#c2185b" stroke-width="2"/></g>`;
    }
    return '';
  }
  function cape(kind, f) {
    const c = { red: ['#e23a3a', '#9e1f2a'], violet: ['#8b7cff', '#4b2fb0'], gold: ['#ffc24b', '#c27c0e'] }[kind];
    if (!c) return '';
    const y = f.neck, x = f.cx;
    return `<g class="pm-cape"><path d="M${x - 16} ${y} Q${x - 30} ${y + 26} ${x - 26} ${y + 44} Q${x} ${y + 50} ${x + 26} ${y + 44} Q${x + 30} ${y + 26} ${x + 16} ${y} Z" fill="${c[1]}"/>` +
      `<path d="M${x - 16} ${y} Q${x} ${y + 6} ${x + 16} ${y}" stroke="${c[0]}" stroke-width="5" fill="none" stroke-linecap="round"/></g>`;
  }
  // In December, with no hat picked, everyone wears a Santa hat; a party hat for New Year's Eve and Day.
  const season = () => { const d = new Date(), m = d.getMonth(), n = d.getDate(); return (m === 11 && n === 31) || (m === 0 && n === 1) ? 'party' : m === 11 ? 'santa' : ''; };
  const dressed = o => { o = o || {}; const h = 'hat' in o ? o.hat : season(); return { hat: h, glasses: o.glasses || '', cape: o.cape || '' }; };

  const LIST = [['atom', 'Joy'], ['pip', 'Pip the cat'], ['kit', 'Kit the fox'], ['astro', 'Astro'], ['bloop', 'Bloop'], ['nova', 'Nova']];
  let n = 0;
  window.pineAvatars = {
    list: LIST,
    has: id => !!ART[id],
    name: id => (LIST.find(a => a[0] === id) || LIST[0])[1],
    outfits: OUTFITS,
    dressed,
    // `outfit`: { hat, glasses, cape } (missing hat: the season's). Capes go behind, the rest in front.
    svg: (id, outfit) => {
      const k = ART[id] ? id : 'atom', f = FIT[k], o = dressed(outfit), sfx = '-' + (n++);
      return `<svg viewBox="0 -20 120 170" aria-hidden="true" data-avatar="${k}" data-hat="${o.hat}" data-glasses="${o.glasses}" data-cape="${o.cape}">` +
        cape(o.cape, f) + ART[k](sfx) + specs(o.glasses, f) + hat(o.hat, f) + '</svg>';
    },
  };
})();
