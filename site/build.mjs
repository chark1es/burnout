// Builds the website into site/dist. Needs only Node: node site/build.mjs
// SITE_URL=https://example.org adds the full addresses that link previews need.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { squares, streak } from './static/year.js';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..');
const out = join(here, 'dist');
const read = path => readFileSync(join(root, path), 'utf8');
const site = (process.env.SITE_URL || '').replace(/\/$/, '');

const escape = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const slug = s => s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');

// The policies use a few Markdown shapes. Anything else should stop the build
// before it reaches a legal page as stray symbols.
function inline(text) {
  const html = escape(text)
    .replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
    .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, '<a href="$2">$1</a>')
    .replace(/[\w.+-]+@[\w-]+(?:\.[\w-]+)+/g, '<a href="mailto:$&">$&</a>')
    .replace(/\[OWNER: ([^\]]+)\]/g, '<mark>[$1]</mark>');
  if (/\*\*|`|\]\(/.test(html)) throw Error('Unknown formatting: ' + text);
  return html;
}
function document_(path) {
  const blocks = read(path).trim().split(/\n\s*\n/);
  const title = blocks.shift().replace(/^# Burnout /, '');
  const date = blocks.shift();
  const sections = [];
  const body = blocks.map(block => {
    if (block.startsWith('## ')) {
      const name = block.slice(3);
      sections.push(name);
      return `<h2 id="${slug(name)}">${inline(name)}</h2>`;
    }
    if (block.startsWith('- ')) return `<ul>${block.split('\n').map(l => `<li>${inline(l.replace(/^- /, ''))}</li>`).join('')}</ul>`;
    if (/^[#>|]|^\d+\. /.test(block)) throw Error('Unknown block: ' + block);
    return `<p>${inline(block)}</p>`;
  }).join('\n');
  const missing = read(path).match(/\[OWNER: [^\]]+\]/g);
  if (missing) console.warn(`${path} still has blanks to fill in: ${missing.join(', ')}`);
  return { title: title[0].toUpperCase() + title.slice(1), date, sections, body };
}

const moves = JSON.parse(read('site/static/moves.json'));
/** The box around every frame, so nothing is cut off while moving. */
function figure(move, { side, foot, className = '' } = {}) {
  const x = [], y = [];
  for (const frame of move.frames) for (const path of frame) {
    (path.match(/-?\d+(\.\d+)?/g) || []).forEach((n, i) => (i % 2 ? y : x).push(+n));
  }
  const [left, right, top, bottom] = [Math.min(...x) - 5, Math.max(...x) + 5, Math.min(...y) - 20, Math.max(...y) + 4.5];
  const box = side ? [(left + right - side) / 2, bottom - side, side, side] : [left, top, (foot ?? right) - left, bottom - top];
  const [gear, far, near, grips, head] = move.frames[0];
  const [cx, cy] = head.split(' ');
  return `<svg class="figure ${className}" viewBox="${box.map(n => +n.toFixed(1)).join(' ')}" aria-hidden="true"><path class="gear" d="${gear}"/><path class="far" d="${far}"/><path d="${near}"/><path class="grips" d="${grips}"/><circle cx="${cx}" cy="${cy}" r="15"/></svg>`;
}

const mark = '<svg class="mark" viewBox="0 0 44 44" aria-hidden="true">' +
  [0, 1, 2, 3].flatMap(col => Array.from({ length: col + 1 }, (_, i) =>
    `<rect x="${col * 11.4}" y="${(3 - i) * 11.4}" width="9.8" height="9.8" rx="2.4" opacity="${[.4, .58, .8, 1][col]}"/>`)).join('') + '</svg>';

const page = ({ path, title, description, body, script = '', panel = '' }) => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>${escape(title)}</title>
<meta name="description" content="${escape(description)}">
<meta name="theme-color" content="#D43E08" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#C23A08" media="(prefers-color-scheme: dark)">
<meta property="og:title" content="${escape(title)}">
<meta property="og:description" content="${escape(description)}">
<meta property="og:type" content="website">${site ? `
<meta property="og:url" content="${site}${path}">
<meta property="og:image" content="${site}/share.png">
<meta name="twitter:card" content="summary_large_image">
<link rel="canonical" href="${site}${path}">` : ''}
<link rel="icon" href="/icon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/icon.png">
<link rel="preload" href="/host-grotesk.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/site.css">${script}
</head>
<body>
<a class="skip" href="#main">Skip to content</a>
<header class="panel ${panel}"><div class="wrap">
<div class="top"><a class="brand" href="/">${mark}Burnout</a><span>Coming soon to iPhone and Android</span></div>
${body.panel}
</div></header>
<main id="main">
${body.main}
</main>
<footer><div class="wrap">
<a class="brand" href="/">${mark}Burnout</a>
<nav aria-label="Legal"><a href="/privacy/">Privacy policy</a><a href="/terms/">Terms of service</a><a href="/privacy/#export-sign-out-and-delete">Delete your account</a></nav>
</div></footer>
</body>
</html>
`;

const { days, months } = squares(new Date());
const names = ['Squat', 'Push-up', 'Lat pulldown', 'Seated row', 'Dumbbell curl', 'Dumbbell deadlift'];
const library = read('crates/core/src/library.rs');
/** The wording comes from the app, so a changed tip changes here too. */
function tip(name) {
  const entry = library.split(`"${name}",`)[1]?.match(/"[^"]+",\s*"([^"]+)"/);
  if (!entry) throw Error('No tip for ' + name);
  return entry[1];
}

const shot = (name, alt) => `<picture><source media="(prefers-color-scheme: dark)" srcset="/screens/dark/${name}.png"><img src="/screens/light/${name}.png" width="780" height="1688" alt="${alt}" loading="lazy"></picture>`;

const week = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
let run = 0;
const rests = [1, 0, 0, 1, 1, 0, 1, 1, 0, 1, 0, 0, 1, 1].map((on, i) =>
  on ? `<li class="on"><b>${++run}</b><span>${week[i % 7]}</span></li>` : `<li><b>Rest</b><span>${week[i % 7]}</span></li>`).join('');

const foods = [
  ['Porridge with banana', '≈342', 11, 62, 6], ['Flat white', '120', 6, 10, 6],
  ['Chicken wrap and a side salad', '≈512', 41, 44, 17], ['Greek yoghurt, honey', '218', 17, 24, 5],
];
const sum = i => foods.reduce((n, f) => n + +String(f[i]).replace('≈', ''), 0);

const home = page({
  path: '/', title: 'Burnout, a workout and food log for beginners', panel: 'hero',
  description: 'Log a set in one tap, see how every move is done and keep an eye on what you eat. Works offline and without an account.',
  script: '\n<script type="module" src="/site.js"></script>',
  body: {
    panel: `<div class="lead">
<h1>Train, eat, keep going.</h1>
<p>Burnout is a workout and food log for people who are just getting started. Every day you train fills a square.</p>
<div class="try"><button class="log" type="button">Log a set</button>
<p class="streak" aria-live="polite"><span><b>${streak(false)}</b> day streak</span><span class="today-note">Try it, today is still empty</span></p></div>
</div>
<div class="stage">
${figure(moves[0], { className: 'athlete', foot: 176 })}
<div class="year" role="img" aria-label="A sample year of training, one square per day">${days}</div>
<div class="months" aria-hidden="true">${months}</div>
</div>`,
    main: `<section class="wrap moves">
<h2>New to a move? Watch it first.</h2>
<div class="picker" role="group" aria-label="Moves">${names.map((name, i) =>
  `<button type="button" aria-pressed="${i === 0}" data-tip="${escape(tip(name))}">${figure(moves[i], { side: 262 })}<span>${name}</span></button>`).join('')}</div>
<p class="tip" aria-live="polite">${escape(tip(names[0]))}</p>
<p class="note">${library.match(/^        \($/gm).length} moves come with the app. You can add your own and pose the figure yourself.</p>
</section>

<section class="wrap screens">
<div><h2>Then log it and rest.</h2>
<p>Burnout remembers your last weight and reps for each move, so most sets take one tap. The rest timer starts by itself and tells you when to go again.</p></div>
${shot('train', 'The Train screen: a streak, a graph of past days and moves ready to log')}
${shot('rest', 'A rest timer counting down after a set of squats')}
</section>

<section class="wrap rest">
<h2>Two days off won’t break your streak.</h2>
<ol class="fortnight">${rests}</ol>
<p>Muscles recover while you rest, so rest days don’t count against you. Only a third day off in a row starts the number again. If you want it stricter, allow one rest day or none.</p>
</section>

<section class="wrap food">
<div><h2>Your meals, in one short list.</h2>
<p>Type in the numbers yourself, for free. With an account that includes estimates, describe the meal or take a photo, then correct anything that looks off.</p>
<p class="note">Estimated meals are marked with ≈. Estimates are not on sale yet.</p></div>
<table><caption>Today, <b>${sum(1).toLocaleString('en')}</b> of 2,200 kcal</caption>
<thead><tr><th scope="col">Food</th><th scope="col">kcal</th><th scope="col">Protein</th><th scope="col">Carbs</th><th scope="col">Fat</th></tr></thead>
<tbody>${foods.map(([name, ...n]) => `<tr><th scope="row">${name}</th>${n.map(v => `<td>${v}</td>`).join('')}</tr>`).join('')}</tbody>
<tfoot><tr><th scope="row">Total</th>${[1, 2, 3, 4].map(i => `<td>${sum(i).toLocaleString('en')}</td>`).join('')}</tr></tfoot></table>
</section>

<section class="wrap yours">
<h2>It’s your diary.</h2>
<dl>
<div><dt>No account needed</dt><dd>Everything works offline and stays on your phone. Sign in only if you want it on a second device.</dd></div>
<div><dt>No ads, no tracking</dt><dd>We don’t sell your information or follow you around.</dd></div>
<div><dt>Health data stays put</dt><dd>Heart rate from Apple Health or Health Connect is shown next to a workout. It never leaves your phone through Burnout.</dd></div>
<div><dt>Leave whenever you like</dt><dd>Export the whole diary as one file, or delete your account in the app.</dd></div>
</dl>
<p class="soon">Coming soon to the App Store and Google Play. For iPhone with iOS 15 or later and phones with Android 8 or later.</p>
</section>`,
  },
});

const legal = (path, file, description) => {
  const doc = document_(file);
  return page({
    path, title: `${doc.title} | Burnout`, description, panel: 'slim',
    body: {
      panel: `<h1>${doc.title}</h1><p>${doc.date}</p>`,
      main: `<div class="wrap legal"><nav aria-label="On this page"><ul>${doc.sections.map(s => `<li><a href="#${slug(s)}">${escape(s)}</a></li>`).join('')}</ul></nav>
<article>${doc.body}</article></div>`,
    },
  });
};

const pages = {
  'index.html': home,
  'privacy/index.html': legal('/privacy/', 'docs/PRIVACY.md', 'What Burnout stores, what it sends and how to delete it.'),
  'terms/index.html': legal('/terms/', 'docs/TERMS.md', 'The agreement for using Burnout, in plain words.'),
  '404.html': page({
    path: '/404', title: 'Page not found | Burnout', description: 'This page does not exist.', panel: 'slim',
    body: { panel: '<h1>Rest day.</h1><p>There’s nothing at this address.</p>', main: '<div class="wrap lost"><p><a href="/">Go to the start page</a></p></div>' },
  }),
};

rmSync(out, { recursive: true, force: true });
cpSync(join(here, 'static'), out, { recursive: true });
cpSync(join(root, 'crates/ui/fonts/host-grotesk.woff2'), join(out, 'host-grotesk.woff2'));
cpSync(join(root, 'crates/ui/fonts/host-grotesk-OFL.txt'), join(out, 'host-grotesk-OFL.txt'));
for (const theme of ['light', 'dark']) for (const name of ['train', 'rest']) {
  cpSync(join(root, `docs/screenshots/${theme}/${name}.png`), join(out, `screens/${theme}/${name}.png`));
}
for (const [name, html] of Object.entries(pages)) {
  mkdirSync(dirname(join(out, name)), { recursive: true });
  writeFileSync(join(out, name), html);
}

// Every link to our own pages must lead somewhere.
for (const [name, html] of Object.entries(pages)) {
  for (const [, href] of html.matchAll(/(?:href|src|srcset)="([#/][^"]*)"/g)) {
    const [path, hash] = href.split('#');
    const file = path === '' ? name : path.slice(1) + (path.endsWith('/') ? 'index.html' : '');
    const target = pages[file] ?? readFileSync(join(out, file));
    if (hash && !target.includes(`id="${hash}"`)) throw Error(`${name} links to a missing section: ${href}`);
  }
}
console.log('Built site/dist');
