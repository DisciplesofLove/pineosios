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
  const grad = (id, stops, cx) => `<radialGradient id="${id}" cx="${cx || '38%'}" cy="30%" r="75%">` +
    stops.map((c, i) => `<stop offset="${i / (stops.length - 1)}" stop-color="${c}"/>`).join('') + '</radialGradient>';

  const ART = {
    atom: s => `<defs>${grad('pmg' + s, ['#ffe08a', '#ffb52e', '#d9750f'])}${grad('pmv' + s, ['#2a2550', '#0c0a1f'], '50%')}` +
      `<radialGradient id="pml${s}" cx="50%" cy="50%" r="50%"><stop offset="0" stop-color="#fff"/><stop offset=".5" stop-color="#bff8ef"/><stop offset="1" stop-color="#2ee3c7" stop-opacity="0"/></radialGradient></defs>` +
      `<line x1="60" y1="20" x2="60" y2="8" stroke="#e9e6ff" stroke-width="2.5"/><circle class="pm-sbot-tip" cx="60" cy="7" r="4.5" fill="#fff"/>` +
      `<rect x="14" y="36" width="10" height="24" rx="5" fill="#8b7cff"/><rect x="96" y="36" width="10" height="24" rx="5" fill="#8b7cff"/>` +
      `<rect x="20" y="20" width="80" height="58" rx="28" fill="url(#pmg${s})"/><rect x="29" y="31" width="62" height="36" rx="18" fill="url(#pmv${s})"/>` +
      eyes(47, 73, 49, 9, 4.5) +
      `<circle cx="73" cy="49" r="12" fill="none" stroke="#e9e6ff" stroke-width="2.5"/><line x1="82" y1="57" x2="88" y2="63" stroke="#e9e6ff" stroke-width="3" stroke-linecap="round"/>` +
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
      `<path d="M56 63 L64 63 L60 67 Z" fill="#ff6b8a"/><path d="M60 67 Q56 72 52 69 M60 67 Q64 72 68 69" stroke="#7a3b10" stroke-width="1.8" fill="none" stroke-linecap="round"/>` +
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
      `<ellipse cx="60" cy="75" rx="4.5" ry="3.2" fill="#2a1a12"/>` +
      `<circle class="pm-hand l" cx="39" cy="98" r="6.5" fill="url(#kit${s})"/><circle class="pm-hand pm-hand-r r" cx="81" cy="98" r="6.5" fill="url(#kit${s})"/>`,

    astro: s => `<defs>${grad('ast' + s, ['#ffffff', '#e8ecf6', '#b9c2d9'])}${grad('asv' + s, ['#5b47d9', '#1d1650', '#0c0a1f'], '40%')}</defs>` +
      `<rect x="30" y="82" width="60" height="34" rx="10" fill="#9aa4bd"/>` +
      `<rect x="42" y="112" width="14" height="14" rx="5" fill="url(#ast${s})"/><rect x="64" y="112" width="14" height="14" rx="5" fill="url(#ast${s})"/>` +
      `<rect x="37" y="78" width="46" height="42" rx="16" fill="url(#ast${s})"/>` +
      `<rect x="50" y="90" width="20" height="13" rx="3" fill="#8b7cff"/><circle cx="55" cy="96.5" r="2.2" fill="#2ee3c7"/><circle cx="65" cy="96.5" r="2.2" fill="#ff5fa3"/>` +
      `<line x1="60" y1="17" x2="60" y2="7" stroke="#e9e6ff" stroke-width="2.5"/><circle class="pm-sbot-tip" cx="60" cy="6" r="4" fill="#ff5fa3"/>` +
      `<circle cx="60" cy="50" r="34" fill="url(#ast${s})" stroke="#b8c0d6" stroke-width="2"/>` +
      `<ellipse cx="60" cy="52" rx="25" ry="20" fill="url(#asv${s})"/>` +
      eyes(50, 70, 52, 6.5, 3.6, '#e6fbff') +
      `<path d="M42 42 Q48 35 57 34" stroke="#fff" stroke-width="3" fill="none" stroke-linecap="round" opacity=".55"/>` +
      `<circle class="pm-hand l" cx="31" cy="98" r="8" fill="url(#ast${s})"/><circle class="pm-hand pm-hand-r r" cx="89" cy="98" r="8" fill="url(#ast${s})"/>`,

    bloop: s => `<defs>${grad('blo' + s, ['#c8ffb0', '#48d47e', '#1f9e57'])}</defs>` +
      `<path d="M22 118 Q16 70 40 50 Q60 34 80 50 Q104 70 98 118 Q88 126 78 118 Q70 128 60 120 Q50 128 42 118 Q32 126 22 118 Z" fill="url(#blo${s})"/>` +
      `<ellipse cx="42" cy="60" rx="9" ry="5" fill="#fff" opacity=".55" transform="rotate(-32 42 60)"/><circle cx="54" cy="52" r="2.5" fill="#fff" opacity=".6"/>` +
      eyes(48, 72, 80, 10, 5) +
      `<path d="M50 98 Q60 108 70 98" stroke="#145c33" stroke-width="3.2" fill="none" stroke-linecap="round"/>` +
      `<circle cx="38" cy="96" r="4" fill="#ff8fb1" opacity=".55"/><circle cx="82" cy="96" r="4" fill="#ff8fb1" opacity=".55"/>` +
      `<circle class="pm-hand l" cx="18" cy="98" r="7" fill="url(#blo${s})"/><circle class="pm-hand pm-hand-r r" cx="102" cy="98" r="7" fill="url(#blo${s})"/>`,

    nova: s => `<defs>${grad('nov' + s, ['#fffbe0', '#ffd25e', '#ff8a3d'], '45%')}` +
      `<radialGradient id="nog${s}" cx="50%" cy="50%" r="50%"><stop offset="0" stop-color="#b9adff" stop-opacity=".75"/><stop offset="1" stop-color="#8b7cff" stop-opacity="0"/></radialGradient></defs>` +
      `<circle cx="60" cy="68" r="46" fill="url(#nog${s})"/>` +
      `<g class="pm-orbit"><path d="M18 52 l2 5 5 2 -5 2 -2 5 -2 -5 -5 -2 5 -2z" fill="#fff"/><path d="M104 84 l1.6 4 4 1.6 -4 1.6 -1.6 4 -1.6 -4 -4 -1.6 4 -1.6z" fill="#bff8ef"/><path d="M76 16 l1.4 3.4 3.4 1.4 -3.4 1.4 -1.4 3.4 -1.4 -3.4 -3.4 -1.4 3.4 -1.4z" fill="#ffd25e"/></g>` +
      `<path d="M60 22 L71 52 L103 55 L78 75 L87 108 L60 91 L33 108 L42 75 L17 55 L49 52 Z" fill="url(#nov${s})" stroke="#fff3c4" stroke-width="2.5" stroke-linejoin="round"/>` +
      eyes(52, 68, 63, 6.5, 3.6) +
      `<path d="M54 75 Q60 81 66 75" stroke="#9a4a10" stroke-width="2.2" fill="none" stroke-linecap="round"/>` +
      `<circle cx="45" cy="73" r="3" fill="#ff8fb1" opacity=".6"/><circle cx="75" cy="73" r="3" fill="#ff8fb1" opacity=".6"/>` +
      `<circle class="pm-hand l" cx="20" cy="55" r="5" fill="#fff3c4"/><circle class="pm-hand pm-hand-r r" cx="100" cy="55" r="5" fill="#fff3c4"/>`,
  };

  const LIST = [['atom', 'ATOM'], ['pip', 'Pip the cat'], ['kit', 'Kit the fox'], ['astro', 'Astro'], ['bloop', 'Bloop'], ['nova', 'Nova']];
  let n = 0;
  window.pineAvatars = {
    list: LIST,
    has: id => !!ART[id],
    name: id => (LIST.find(a => a[0] === id) || LIST[0])[1],
    svg: id => `<svg viewBox="0 0 120 150" aria-hidden="true" data-avatar="${ART[id] ? id : 'atom'}">${(ART[id] || ART.atom)('-' + (n++))}</svg>`,
  };
})();
