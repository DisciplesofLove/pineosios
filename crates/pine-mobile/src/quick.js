// What Joy says out loud while the real answer is on its way, when you talk
// to her. Silence sounds like she didn't hear. Plain rules pick a phrase from
// what you said, so it takes no time of its own; it never states a fact, says
// something was done or promises anything. Calls have their own
// (JoyCreate, crates/joy-crm/src/quick.rs). Typed chats and texts get none.
(() => {
  const SAY = {
    // The weather, a time, a place, something to look up.
    lookup: ['Hang on a second, let me get that for you.', 'Let me look that up.', 'One moment while I find that.', 'Let me check on that for you.', 'Give me a second to look.', "Let me see what I can find.", "Hold on, I'm looking now.", 'Okay, taking a quick look.', 'Just a second, checking.', 'Let me dig that up.', 'Bear with me while I look.', 'Let me take a look for you.', "Sure, I'm on the hunt.", 'One second, let me check.'],
    // Your messages, mail, calendar, notes, files.
    mine: ['Let me check yours, one second.', 'Give me a second to look through those.', 'Okay, let me go through that.', 'One moment, looking through your things.', 'Let me see what you have.', "Sure, let me pull that up.", 'Hang on, opening that up.', "Let me take a look at what's there."],
    question: ['Good question, give me a second.', 'Hmm, let me think.', 'Let me think about that for a second.', 'Ooh, let me see.', 'One second, thinking.', 'Let me think that through.', "That's a good one. One moment.", 'Hmm, give me a moment on that.', 'Glad you asked. Just a second.', 'Okay, let me work that out.', 'Let me puzzle over that a second.', 'Hmm, one second.'],
    // Something to do.
    task: ['Okay, let me work on that.', "Sure, I'm on it.", 'Okay, give me a second.', 'Sure thing, one moment.', 'Alright, let me see to that.', 'Okay, working on it.', 'You got it, one second.', 'Sure, let me try that.', 'On it, just a second.', 'Okay, let me get going on that.', 'Alright, one moment.', 'Sure, bear with me a second.'],
    // Something to write or make.
    make: ['Ooh, let me put that together.', 'Okay, let me work on a draft.', 'Give me a moment to write that.', 'Fun, let me get started.', 'Sure, let me come up with something.', 'Okay, thinking up something good.', 'Let me sketch that out, one moment.', 'Alright, putting that together now.', 'Give me a little bit to make that.', 'Okay, let me get creative.'],
    // A call, text or email: nothing goes out until Yes is tapped.
    reach: ['Okay, let me get that ready.', 'Sure, one second while I set that up.', 'Let me get that ready for you.', 'Okay, getting that set up.', 'One moment, lining that up.', 'Sure, let me find them.', 'Alright, let me set that up.', 'Hang on, getting it ready.'],
    plan: ['Okay, let me look at the timing.', 'Sure, let me see about that time.', 'One second, checking the day.', 'Okay, let me work on that for you.', 'Let me see how that fits.', 'Alright, one moment on the timing.'],
    problem: ['Hmm, let me see what is going on.', "Oh no. Give me a second.", "That's no good. Let me think.", 'Okay, let me look into it.', "Hmm, that doesn't sound right. One second.", "Let me see what I can figure out."],
    // Danger, illness, a loss: nothing cheerful.
    gentle: ["I'm right here.", "I hear you. I'm right here.", "Okay. I'm here with you.", "I'm listening. One second."],
    plain: ['Okay, one second.', 'Mm-hm, give me a second.', 'Alright, let me think.', 'Gotcha, one moment.', 'Okay, just a second.', "I'm with you. One second.", 'I see. Give me a moment.', 'Right, just a moment.', 'Okay, let me take that in.', 'Hmm, okay. One second.'],
    still: ['Still on it, just another second.', 'Almost there, thanks for waiting.', "I'm still here, one more second.", 'Sorry, this one is taking me a moment.', 'Just a little longer.', "Bear with me, I haven't gone anywhere.", 'Still working on it.', 'Thanks for hanging on.'],
  };
  const has = (t, list) => list.split('|').some(w => t.includes(' ' + w + ' '));

  // Which kind fits, or null when nothing should be said first.
  function kind(said) {
    const t = ' ' + String(said || '').toLowerCase().replace(/’/g, "'").replace(/[^\p{L}\p{N}']+/gu, ' ').trim() + ' ';
    const n = t.trim() ? t.trim().split(' ').length : 0;
    if (!n || has(t, 'bye|goodbye|good night|goodnight|never mind|nevermind|cancel|stop|be quiet|shut up|thanks|thank you|that\'s all')) return null;
    if (has(t, "911|ambulance|emergency|hospital|bleeding|hurt|died|dying|passed away|funeral|heart attack|stroke|suicide|kill myself|hurt myself|overdose|can't breathe|accident|cancer|scared|in danger")) return 'gentle';
    if (/^ (please |can you |could you |hey joy )*(call|text|email|message|send|reply|dial|ring) /.test(t)) return 'reach';
    if (has(t, "broken|not working|doesn't work|won't work|stopped working|problem|went wrong|stuck|error")) return 'problem';
    if (/^ (please |can you |could you |i want you to |help me )*(write|make|create|draw|design|build|draft|compose|come up with) /.test(t)) return 'make';
    if (has(t, 'my messages|my texts|my email|my emails|my mail|my calendar|my day|my notes|my files|my photos|my contacts|any messages|new messages|did anyone')) return 'mine';
    if (has(t, 'remind me|schedule|reschedule|appointment|meeting|alarm')) return 'plan';
    if (/^ (please |can you |could you )*(find|search|look up|look for|check|show me|tell me|where|when|weather|directions) /.test(t) || has(t, "weather|how much|how many|how far|how long|price|open now|near me|nearby|what time|score|news|look up|find me|address")) return 'lookup';
    if (/\?\s*$/.test(said) || /^ (what|what's|who|who's|why|how|how's|which|is|are|do|does|did|can|could|will|would|should) /.test(t) && !/^ (can|could|will|would) you /.test(t)) return 'question';
    if (/^ (please |can you |could you |will you |would you )*(turn|set|open|start|play|pause|add|put|take|get|go|install|delete|move|change|save|book|order|read|translate|help|close|run|do) /.test(t)) return 'task';
    return 'plain';
  }

  const used = [];
  let turn = Math.floor(Math.random() * 50);
  // A phrase for what was said ('' = say nothing), not one of the last forty; `again` = the answer still isn't there.
  function pick(said, again) {
    const k = kind(said);
    if (!k) return '';
    const all = SAY[again && k !== 'gentle' ? 'still' : k], from = turn++;
    const fresh = all.map((_, i) => all[(from + i) % all.length]).find(p => !used.includes(p));
    const p = fresh || all.slice().sort((a, b) => used.lastIndexOf(a) - used.lastIndexOf(b))[0];
    used.push(p); if (used.length > 40) used.shift();
    return p;
  }
  window.pineQuick = { pick, kind, all: SAY, wait: 1200, still: 7000 };
})();
