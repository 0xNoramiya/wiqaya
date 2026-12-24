// The demonstration at the top of the page, and the working copies of the app's pages below it.
// No ayah is written in this file. They are loaded from Quran.com, unchanged, when the page opens.

const $ = (id) => document.getElementById(id);
const API = 'https://api.quran.com/api/v4';
const AUDIO = 'https://audio.qurancdn.com/';
const TRANSLATION = 85; // M.A.S. Abdel Haleem
const RECITER = 7; // Mishari Rashid al-Afasy
const still = matchMedia('(prefers-reduced-motion: reduce)');
const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const el = (tag, props = {}, ...inside) => {
  const e = Object.assign(document.createElement(tag), props);
  e.append(...inside);
  return e;
};

// --- The rosette, as gfx.rs draws it ---

function rosette(progress = 0) {
  const inner = 0.2;
  const half = Math.tan(Math.PI / 8) * (inner + 1) * 0.5 * 1.15;
  const mid = (t) => -(inner + (1 - inner) * t);
  const petal =
    `M0 ${-inner}C${half} ${mid(0.2)} ${half} ${mid(0.65)} 0 -1C${-half} ${mid(0.65)} ${-half} ${mid(0.2)} 0 ${-inner}Z`;
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '-1 -1 2 2');
  svg.setAttribute('class', 'rosette');
  svg.setAttribute('aria-hidden', 'true');
  const lit = [];
  for (let i = 0; i < 8; i++) {
    for (const kind of ['un', 'lit']) {
      const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      path.setAttribute('d', petal);
      path.setAttribute('class', kind);
      path.setAttribute('transform', `rotate(${i * 45})`);
      svg.append(path);
      if (kind === 'lit') lit.push(path);
    }
  }
  svg.light = (p) => lit.forEach((path, i) => (path.style.opacity = clamp(p * 8 - i)));
  svg.light(progress);
  return svg;
}

const rosettes = {};
for (const slot of document.querySelectorAll('[data-rosette]')) {
  const r = rosette(Number(slot.dataset.lit ?? 0));
  if (slot.id) rosettes[slot.id] = r;
  slot.replaceWith(r);
}

// --- Words ---

/** As words.rs does it: signs that stand apart belong to the word before them. */
function split(arabic) {
  const words = [];
  let before = '';
  for (const part of arabic.split(' ').filter(Boolean)) {
    if (!/^[\u06D6-\u06ED]+$/.test(part)) {
      words.push(before + part);
      before = '';
    } else if (words.length) {
      words[words.length - 1] += ' ' + part;
    } else {
      before += part + ' ';
    }
  }
  return words;
}

/** Each step covers the same words as the one before, and some more. */
function covered(count, step) {
  const place = (i) => ((i + 1) * 0.61803398875) % 1;
  const order = [...Array(count).keys()].sort((a, b) => place(a) - place(b));
  return new Set(order.slice(0, Math.ceil((count * step) / 4)));
}

const mark = (n) => '\u06DD' + [...String(n)].map((d) => String.fromCharCode(0x660 + Number(d))).join('');

/** Puts ayat into a paragraph and returns the element of every word, by ayah. */
function setAyat(into, ayat) {
  into.replaceChildren();
  return ayat.map((a) => {
    const words = split(a.text_uthmani).map((w) => el('span', { className: 'w', textContent: w }));
    words.forEach((w, i) => into.append(i ? ' ' : '', w));
    into.append(el('span', { className: 'end', textContent: '\u00A0' + mark(a.verse_number) }), ' ');
    return words;
  });
}

/** Covered words, for when the ayat have not arrived. */
function setBlank(into, lengths) {
  into.replaceChildren();
  return lengths.map((ayah) =>
    ayah.map((n) => {
      const w = el('span', { className: 'w covered', textContent: '\u00A0'.repeat(n) });
      into.append(w, ' ');
      return w;
    }),
  );
}

const plain = (html) =>
  new DOMParser().parseFromString(html.replace(/<sup.*?<\/sup>/g, ''), 'text/html').body.textContent;

function setTranslation(into, ayat) {
  into.replaceChildren(
    ...ayat.map((a) => {
      const li = el('li', {}, el('span', { textContent: plain(a.translations[0].text) }));
      li.setAttribute('value', a.verse_number);
      return li;
    }),
  );
}

async function get(path) {
  const answer = await fetch(`${API}/${path}`, { signal: AbortSignal.timeout(8000) });
  if (!answer.ok) throw new Error(`${path}: ${answer.status}`);
  return answer.json();
}

// --- The demonstration ---

const film = $('film');
const layers = Object.fromEntries(['run', 'due', 'peek', 'read', 'reflect', 'done'].map((n) => [n, $('l-' + n)]));
const NOTE = 'I read this on a morning when I felt behind. It slowed me down.';
const LINE = 'Remember to bring the long cable, and ask about the smaller room for the';

let ayat = setBlank($('ayat'), [[14], [7, 5, 6], [4, 8, 6, 5, 6], [12, 6, 5, 5, 8], [9, 9, 6, 10]]);
let meanings = null;
// When each word starts, in seconds, until the answer brings the real ones.
let tracks = null;

/** A spring that never overshoots, as in spring.rs. `moves` are [time, target, speed]. */
function spring(t, start, moves) {
  let from = start;
  let at = start;
  for (const [begin, target, speed] of moves) {
    if (t < begin) break;
    from = at;
    const s = speed * (t - begin);
    at = target + (from - target) * (1 + s) * Math.exp(-s);
  }
  return at;
}

// Seconds. A step begins at each time in STEPS.
const STEPS = [0, 3.6, 7.0, 13.9, 17.1];
const PEEK = 7.2;
const OPEN = 8.7;
const RECITE = 9.3;
const TAP_WORD = 14.8;
const TAP_AWAY = 16.9;
const TAP_REFLECT = 17.5;
const WRITE = 18.0;
const TAP_SAVE = 21.6;
const FOLD = 23.4;
const END = 24.4;
const FAST = 17;
const CLOSE = 26;

let size = {};

function measure() {
  const stage = $('stage').clientWidth;
  const wide = Math.min(616, stage - 40);
  for (const layer of film.querySelectorAll('.lay.wide')) layer.style.width = wide + 'px';
  for (const [name, layer] of Object.entries(layers)) size[name] = [layer.offsetWidth, layer.offsetHeight];
  size.run[0] = Math.max(size.run[0], 90);
  $('stage').style.minHeight = Math.max(560, size.read[1] + 70) + 'px';
  const box = film.parentElement.getBoundingClientRect();
  const at = (target) => {
    // Layers are centred on the hanging point, whatever size the island has now.
    const r = target.getBoundingClientRect();
    return [r.left - box.left + r.width / 2, r.top - box.top + r.height / 2];
  };
  spots = { word: at(ayat[0][0]), reflect: at($('b-reflect')), save: at($('b-save')), away: at($('translation')) };
}
let spots = {};

/** Where the finger is: glides on a bowed path, and stands still while it presses. */
function touch(t) {
  const rest = [spots.save[0] + 40, size.reflect[1] + 120];
  const off = [size.read[0] / 2 + 30, size.read[1] * 0.8];
  const path = [
    [14.0, off],
    [14.6, spots.word],
    [16.2, spots.word],
    [16.75, spots.away],
    [16.95, spots.away],
    [17.4, spots.reflect],
    [18.1, spots.reflect],
    [18.7, rest],
    [20.9, rest],
    [21.5, spots.save],
    [22.0, spots.save],
    [22.6, [spots.save[0] + 60, spots.save[1] + 190]],
  ];
  if (t < path[0][0] || t > path.at(-1)[0]) return null;
  const i = path.findIndex(([at], n) => t >= at && t <= path[n + 1][0]);
  const [[t0, a], [t1, b]] = [path[i], path[i + 1]];
  const p = (t - t0) / (t1 - t0);
  const e = p < 0.5 ? 4 * p ** 3 : 1 - (-2 * p + 2) ** 3 / 2;
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const bow = [(a[0] + b[0]) / 2 - dy * 0.1, (a[1] + b[1]) / 2 + dx * 0.1];
  const on = (k) => (1 - e) ** 2 * a[k] + 2 * (1 - e) * e * bow[k] + e * e * b[k];
  const pressed = [TAP_WORD, TAP_AWAY, TAP_REFLECT, TAP_SAVE].reduce((m, at) => Math.max(m, press(t, at)), 0);
  const seen = Math.min(1, (t - path[0][0]) / 0.15, (path.at(-1)[0] - t) / 0.15);
  return { x: on(0), y: on(1), pressed, seen };
}

/** 0 to 1 and back: down in 90 ms, up in 160 ms. */
const press = (t, at) => (t < at ? clamp((t - at + 0.09) / 0.09) : clamp(1 - (t - at) / 0.16));

const typing = (text, t, from, speed) => text.slice(0, clamp(Math.floor((t - from) * speed), 0, text.length));

let reciting = null; // While the visitor listens: the ayah and the second in it.

/** How far the recitation has come: the ayah and how many of its words were heard. */
function heard(t) {
  if (reciting) return reciting;
  if (!tracks || t < RECITE || t > TAP_REFLECT + 0.5) return null;
  let left = Math.min(t, TAP_WORD) - RECITE;
  for (let i = 0; i < tracks.length; i++) {
    const long = tracks[i].at(-1)[1] + 0.15;
    if (left < long) return { ayah: i, words: tracks[i].filter(([start]) => start <= left).length };
    left -= long;
  }
  return null;
}

function show(layer, opacity) {
  layer.style.visibility = opacity > 0.01 ? 'visible' : 'hidden';
  layer.style.opacity = opacity;
}

function render(t) {
  // The island's shape.
  const [w, h] = [0, 1].map((k) =>
    spring(t, size.run[k], [
      [STEPS[1], size.due[k], FAST],
      [PEEK, size.peek[k], FAST],
      [OPEN, size.read[k], FAST],
      [TAP_REFLECT, size.reflect[k], FAST],
      [TAP_SAVE, size.done[k], FAST],
      [FOLD, size.run[k], CLOSE],
    ]),
  );
  const open = spring(t, 0, [[OPEN, 1, FAST], [FOLD, 0, CLOSE]]);
  film.style.cssText =
    `width:${w}px;height:${h}px;transform:translateX(-50%);--open:${open.toFixed(4)};--r:${Math.min(13 + 11 * open, h - 10)}px`;

  // What it shows.
  const page = clamp(open * 1.6 - 0.6);
  const since = (at) => clamp((t - at) / 0.16);
  const small = clamp(1 - open * 2);
  show(layers.run, t < STEPS[1] || t > FOLD ? small : 0);
  show(layers.due, t >= STEPS[1] && t < PEEK ? since(STEPS[1]) : 0);
  show(layers.peek, t >= PEEK && t < FOLD ? since(PEEK) * small : 0);
  show(layers.read, t >= OPEN && t < TAP_REFLECT ? page : 0);
  show(layers.reflect, t >= TAP_REFLECT && t < TAP_SAVE ? since(TAP_REFLECT) : 0);
  show(layers.done, t >= TAP_SAVE ? since(TAP_SAVE) * page : 0);

  // The timer: 45 minutes go by in the first step.
  const gone = t > FOLD ? 0 : clamp((t - 0.4) / (STEPS[1] - 0.5));
  $('run-label').textContent = `${Math.max(1, Math.ceil(45 * (1 - gone)))} min`;
  rosettes['r-run'].light(gone);
  rosettes['r-peek'].style.transform = `rotate(${45 * (1 - spring(t, 0, [[PEEK, 1, 6]]))}deg)`;

  // Someone types, stops, and the page opens. The line starts over while the island covers it.
  $('typed').textContent = t < OPEN + 1 ? typing(LINE, t, 0.3, 12) : '';
  const writes = t < 0.3 + LINE.length / 12;
  $('typed').nextSibling.style.opacity = writes || t % 1.06 < 0.53 ? 1 : 0;

  // The recitation.
  const now = heard(t);
  ayat.forEach((words, i) =>
    words.forEach((word, n) => word.classList.toggle('lit', !!now && i === now.ayah && n < now.words)),
  );
  $('listen').classList.toggle('on', !!now);
  $('listen').lastChild.textContent = now ? 'Pause' : 'Listen';

  // The meaning of a word.
  const bubble = $('bubble');
  const asked = meanings && t >= TAP_WORD && t < TAP_AWAY;
  bubble.style.visibility = asked ? 'visible' : 'hidden';
  if (asked) {
    const half = bubble.offsetWidth / 2;
    const middle = size.read[0] / 2 + spots.word[0];
    const x = clamp(middle, half + 16, size.read[0] - half - 16);
    bubble.style.left = x + 'px';
    bubble.style.top = spots.word[1] - 30 + 'px';
    bubble.style.setProperty('--tip', middle - x + 'px');
  }

  // The reflection.
  $('written').textContent = typing(NOTE, t, WRITE, 22);
  $('written').nextSibling.style.opacity = t < WRITE + NOTE.length / 22 || t % 1.06 < 0.53 ? 1 : 0;
  $('b-reflect').classList.toggle('down', press(t, TAP_REFLECT) > 0.5);
  $('b-save').classList.toggle('down', press(t, TAP_SAVE) > 0.5);

  const finger = touch(t);
  $('touch').style.opacity = finger ? finger.seen : 0;
  if (finger) $('touch').style.transform = `translate(${finger.x}px, ${finger.y}px) scale(${1 - 0.18 * finger.pressed})`;

  // The steps beside it.
  const step = STEPS.findLastIndex((at) => t >= at);
  steps.forEach((b, i) => {
    if (i === step) b.setAttribute('aria-current', 'step');
    else b.removeAttribute('aria-current');
    b.style.setProperty('--done', i === step ? clamp((t - STEPS[i]) / ((STEPS[i + 1] ?? END) - STEPS[i])) : 0);
  });
}

const steps = [...document.querySelectorAll('#steps button')];
// A moment that shows each step well, for when nothing should move.
const POSES = [2, 5, 12.6, 15.8, 21.1];

// It starts shortly before the page opens, so that comes first for someone who has just arrived.
let time = still.matches ? POSES[2] : 5.4;
let playing = !still.matches;
let visible = true;
let last = 0;
let frame = 0;

function tick(now) {
  frame = 0;
  // After a pause the film goes on from where it was, not from where it would have been.
  if (playing && !reciting) time = (time + Math.min(0.1, (now - last) / 1000)) % END;
  last = now;
  render(time);
  wake();
}

function wake() {
  if (!frame && visible && !document.hidden && (playing || reciting)) frame = requestAnimationFrame(tick);
}

function play(on) {
  playing = on;
  $('hold').textContent = on ? 'Stop the demo' : 'Play the demo';
  last = performance.now();
  wake();
}

$('hold').onclick = () => play(!playing);
steps.forEach((b, i) => {
  b.onclick = () => {
    stopListening();
    time = playing ? STEPS[i] : POSES[i];
    render(time);
  };
});
new IntersectionObserver(([seen]) => {
  visible = seen.isIntersecting;
  last = performance.now();
  wake();
}).observe($('stage'));
document.addEventListener('visibilitychange', () => {
  last = performance.now();
  wake();
});

// --- Hearing it for real ---

const sound = new Audio();
let urls = [];

function stopListening() {
  if (!reciting) return;
  sound.pause();
  reciting = null;
  $('hear').textContent = 'Hear the recitation';
  render(time);
}

function recite(i) {
  reciting = { ayah: i, words: 0 };
  sound.src = urls[i];
  sound.play().catch(() => {
    stopListening();
    $('hear').textContent = 'The recitation can’t be reached. Try again';
  });
}

$('hear').hidden = true;
$('hear').onclick = () => {
  if (reciting) return stopListening();
  time = RECITE;
  $('hear').textContent = 'Stop the recitation';
  recite(0);
  wake();
};
sound.ontimeupdate = () => follow();
sound.onended = () => {
  if (!reciting) return;
  if (reciting.ayah + 1 < urls.length) return recite(reciting.ayah + 1);
  stopListening();
  time = TAP_WORD - 0.8;
  if (playing) wake();
};
function follow() {
  if (!reciting) return;
  const { ayah } = reciting;
  reciting.words = tracks[ayah].filter(([start]) => start <= sound.currentTime).length;
  if (!sound.paused) requestAnimationFrame(follow);
}
sound.onplaying = follow;

// --- Learning by heart ---

const learn = { words: [], step: 1, checked: new Set(), known: false };

function drawLearn() {
  const { words, step, checked, known } = learn;
  const hidden = covered(words.length, step);
  words.forEach((w, i) => {
    const hides = !known && hidden.has(i) && !checked.has(i);
    w.classList.toggle('covered', hides);
    if (hides) {
      w.tabIndex = 0;
      w.setAttribute('role', 'button');
      w.setAttribute('aria-label', `Check word ${i + 1}`);
    } else {
      ['tabindex', 'role', 'aria-label'].forEach((a) => w.removeAttribute(a));
    }
  });
  rosettes['r-learn'].light(known ? 1 : step / 4);
  $('guide').textContent = known
    ? 'You know this ayah by heart. It comes back tomorrow, so you keep it.'
    : ['Read it aloud until it feels familiar.', , , , 'Recite all of it, then press the words to check.'][step] ??
      'Recite it with the covered words. Press one to check.';
  $('not-yet').hidden = known || step === 0;
  $('knew').textContent = known ? 'Practise again' : step === 0 ? 'Cover some words' : 'I knew it';
}

function check(e) {
  const i = learn.words.indexOf(e.target);
  if (i < 0 || !e.target.classList.contains('covered')) return;
  if (e.type === 'keydown' && e.key !== 'Enter' && e.key !== ' ') return;
  e.preventDefault();
  learn.checked.add(i);
  drawLearn();
  (learn.words.slice(i).find((w) => w.tabIndex === 0) ?? $('knew')).focus({ preventScroll: true });
}
$('learn-ayah').onclick = check;
$('learn-ayah').onkeydown = check;
$('knew').onclick = () => {
  learn.checked.clear();
  if (learn.known) Object.assign(learn, { known: false, step: 1 });
  else if (learn.step === 4) learn.known = true;
  else learn.step++;
  drawLearn();
};
$('not-yet').onclick = () => {
  learn.checked.clear();
  learn.step = Math.max(0, learn.step - 1);
  drawLearn();
};
learn.words = setBlank($('learn-ayah'), [[6, 8, 9, 8, 6, 5, 6, 6, 5, 7, 9]]).flat();
drawLearn();

// --- An alarm beside a prayer ---

const DAY = 86_400_000;
const midnight = (() => {
  const d = new Date();
  return Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
})();
const longDay = (t, options = { day: 'numeric', month: 'long' }) =>
  new Date(t).toLocaleDateString('en-GB', { timeZone: 'UTC', ...options });

/** Prayer times in Istanbul by the schedule of Diyanet, worked out as in prayer.rs. In minutes. */
function istanbul(t) {
  const [lat, lon] = [41.01, 28.95];
  const rad = (d) => (d * Math.PI) / 180;
  const deg = (r) => (r * 180) / Math.PI;
  const wrap = (x, n) => ((x % n) + n) % n;
  const position = (hour) => {
    const d = t / DAY - 10957.5 + (hour - lon / 15) / 24;
    const g = rad(357.529 + 0.98560028 * d);
    const q = wrap(280.459 + 0.98564736 * d, 360);
    const l = rad(q + 1.915 * Math.sin(g) + 0.02 * Math.sin(2 * g));
    const e = rad(23.439 - 0.00000036 * d);
    const ascension = deg(Math.atan2(Math.cos(e) * Math.sin(l), Math.cos(l))) / 15;
    return [deg(Math.asin(Math.sin(e) * Math.sin(l))), wrap(q / 15 - ascension + 12, 24) - 12];
  };
  const noon = (hour) => 12 - position(hour)[1];
  const below = (angle, side) => (hour) => {
    const dec = rad(position(hour)[0]);
    const cos = (-Math.sin(rad(angle)) - Math.sin(dec) * Math.sin(rad(lat))) / (Math.cos(dec) * Math.cos(rad(lat)));
    return noon(hour) + (side * deg(Math.acos(cos))) / 15;
  };
  const settle = (guess, time) => time(time(time(guess)));
  const rise = settle(6, below(0.833, -1));
  const set = settle(18, below(0.833, 1));
  const night = 24 - (set - rise);
  const orNight = (x, other, pick) => (Number.isNaN(x) ? other : pick(x, other));
  const asr = settle(15, (hour) => {
    const lean = Math.tan(rad(Math.abs(lat - position(hour)[0])));
    return below(-deg(Math.atan(1 / (1 + lean))), 1)(hour);
  });
  const hours = [
    orNight(settle(5, below(18, -1)), rise - (night * 18) / 60, Math.max),
    settle(12, noon),
    asr,
    set,
    orNight(settle(19, below(17, 1)), set + (night * 17) / 60, Math.min),
  ];
  const add = [0, 4.7, 3.5, 6.4, -0.6];
  return hours.map((x, i) => Math.round(x * 60 + 180 - lon * 4 + add[i]));
}

const PRAYERS = ['Fajr', 'Dhuhr', 'Asr', 'Maghrib', 'Isha'];
const alarm = { prayer: 0, beside: 10, day: 0 };
const newYear = Date.UTC(new Date().getFullYear(), 0, 1);

function wait(minutes) {
  const count = (n, unit) => `${n} ${unit}${n === 1 ? '' : 's'}`;
  const [h, m] = [Math.floor(minutes / 60), minutes % 60];
  return [h && count(h, 'hour'), m && count(m, 'minute')].filter(Boolean).join(' ');
}

function drawAlarm() {
  const { prayer, beside, day } = alarm;
  [...$('prayers').children].forEach((b, i) => b.setAttribute('aria-pressed', i === prayer));
  const name = PRAYERS[prayer];
  $('beside').textContent = beside ? `${wait(Math.abs(beside))} ${beside > 0 ? 'after' : 'before'} ${name}` : `At ${name}`;
  const t = newYear + day * DAY;
  const at = (istanbul(t)[prayer] + beside + 1440) % 1440;
  const two = (n) => String(n).padStart(2, '0');
  $('rings').textContent = `Rings at ${two(Math.floor(at / 60))}:${two(at % 60)} on ${longDay(t)}.`;
  $('day-name').textContent = longDay(t);
}

PRAYERS.forEach((name, i) =>
  $('prayers').append(el('button', { type: 'button', textContent: name, onclick: () => ((alarm.prayer = i), drawAlarm()) })),
);
['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'].forEach((name) => {
  const b = el('button', { type: 'button', textContent: name });
  b.setAttribute('aria-pressed', 'true');
  b.onclick = () => {
    const on = b.getAttribute('aria-pressed') === 'true';
    // The last day stays, as in the app.
    if (on && $('days').querySelectorAll('[aria-pressed="true"]').length === 1) return;
    b.setAttribute('aria-pressed', String(!on));
  };
  $('days').append(b);
});
document.querySelectorAll('#alarm .s').forEach((b, i) => {
  b.onclick = () => {
    alarm.beside = clamp(alarm.beside + (i ? 5 : -5), -180, 180);
    drawAlarm();
  };
});
alarm.day = Math.min(364, Math.round((midnight - newYear) / DAY));
$('day').value = alarm.day;
$('day').oninput = () => {
  alarm.day = Number($('day').value);
  drawAlarm();
};
drawAlarm();

// --- Finishing by a date ---

/** The day before an Eid, by the Umm al-Qura calendar, or nothing in a browser without it. */
function beforeEid(month, day) {
  const hijri = new Intl.DateTimeFormat('en-u-ca-islamic-umalqura-nu-latn', { month: 'numeric', day: 'numeric', timeZone: 'UTC' });
  if (hijri.resolvedOptions().calendar !== 'islamic-umalqura') return null;
  for (let i = 1; i < 400; i++) {
    const parts = Object.fromEntries(hijri.formatToParts(midnight + (i + 1) * DAY).map((p) => [p.type, p.value]));
    if (Number(parts.month) === month && Number(parts.day) === day) return midnight + i * DAY;
  }
  return null;
}

const GOALS = [
  ['30 days', midnight + 29 * DAY],
  ['Eid al-Fitr', beforeEid(10, 1)],
  ['Eid al-Adha', beforeEid(12, 10)],
  ['A year', midnight + 364 * DAY],
].filter(([, until]) => until);
let until = GOALS[1][1];

function drawPlan() {
  const days = Math.round((until - midnight) / DAY) + 1;
  const pages = 604 / days;
  const share =
    pages < 0.4 ? `${Math.max(1, Math.round(pages * 15))} lines` : pages < 0.75 ? 'half a page' : pages < 1.5 ? '1 page' : `${Math.round(pages)} pages`;
  $('date').textContent = longDay(until, { day: 'numeric', month: 'long', year: 'numeric' });
  $('share').textContent = `From Al-Fatihah to the end, in ${days === 1 ? 'one day' : days + ' days'}. That is about ${share} a day.`;
}
GOALS.forEach(([name, day]) =>
  $('goals').append(el('button', { type: 'button', textContent: name, onclick: () => ((until = day), drawPlan()) })),
);
document.querySelectorAll('#by [data-by]').forEach((b) => {
  b.onclick = () => {
    until = clamp(until + Number(b.dataset.by) * DAY, midnight, midnight + 3650 * DAY);
    drawPlan();
  };
});
drawPlan();

// --- Looks ---

const LOOKS = [
  ['Kairouan', 'Gold on indigo parchment, after the Blue Quran.'],
  ['Mushaf', 'Black ink on burnished paper.'],
  ['Iznik', 'White and coral on glazed teal tile.'],
  ['Shiraz', 'Burgundy ink on rose paper flecked with gold.'],
  ['Night', 'Black and dim, for a dark room.'],
];
function wear(name) {
  const look = name.toLowerCase();
  document.documentElement.dataset.look = look;
  film.dataset.look = look === 'shiraz' ? 'kairouan' : look;
  $('about-look').textContent = LOOKS.find(([n]) => n === name)[1];
  [...$('tiles').children].forEach((b) => b.setAttribute('aria-pressed', b.lastChild.textContent === name));
  document.querySelector('meta[name="theme-color"]').content = getComputedStyle(document.documentElement).getPropertyValue('--page');
}
for (const [name] of LOOKS) {
  const island = el('div', { className: 'island' }, el('div', { className: 'skin' }), rosette(0.75));
  island.dataset.look = name.toLowerCase();
  $('tiles').append(el('button', { type: 'button', onclick: () => wear(name) }, island, el('span', { textContent: name })));
}
wear('Shiraz');

// --- Start ---

const NO_AYAT = 'The ayat come from Quran.com, which can’t be reached right now.';

async function loadPassage() {
  const [opening, verses, recitation] = await Promise.all([
    get('verses/by_key/1:1?fields=text_uthmani'),
    get(`verses/by_chapter/93?fields=text_uthmani&words=true&translations=${TRANSLATION}&per_page=5`),
    get(`recitations/${RECITER}/by_chapter/93?fields=segments&per_page=50`),
  ]);
  const five = verses.verses;
  $('bismillah').textContent = opening.verse.text_uthmani;
  ayat = setAyat($('ayat'), five);
  setTranslation($('translation'), five);
  $('quote').textContent = five.map((a) => plain(a.translations[0].text)).join(' ');

  const files = recitation.audio_files.slice(0, five.length);
  const times = files.map((f) => f.segments.map(([, , from, to]) => [from / 1000, to / 1000]));
  // Some ayat are counted differently, and then the words would light at the wrong time.
  if (times.every((words, i) => words.length === ayat[i].length)) {
    tracks = times;
    urls = files.map((f) => (/^https?:/.test(f.url) ? f.url : AUDIO + f.url));
    $('hear').hidden = false;
  }
  const words = five[0].words.filter((w) => w.char_type_name === 'word');
  if (words.length === ayat[0].length) {
    [$('bubble').firstChild.textContent, $('bubble').lastChild.textContent] = [words[0].translation.text, words[0].transliteration.text];
    meanings = true;
  }
}

async function loadLearn() {
  const { verse } = await get(`verses/by_key/13:28?fields=text_uthmani&translations=${TRANSLATION}`);
  learn.words = setAyat($('learn-ayah'), [verse]).flat();
  setTranslation($('learn-translation'), [verse]);
  drawLearn();
}

function refresh() {
  measure();
  render(time);
}

addEventListener('resize', refresh);
document.fonts.ready.then(refresh);
document.fonts.load('33px "Amiri Quran"', '\u06DD').then(refresh);
refresh();
loadPassage()
  .catch(() => $('translation').replaceChildren(el('li', {}, '', el('span', { textContent: NO_AYAT }))))
  .finally(() => {
    refresh();
    play(playing);
  });
loadLearn().catch(() => $('learn-translation').replaceChildren(el('li', {}, '', el('span', { textContent: NO_AYAT }))));

// For looking at one moment of the demonstration.
window.wiqayaDemo = (t) => {
  playing = false;
  time = t;
  refresh();
};
