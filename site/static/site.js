import { level, squares, streak } from './year.js';

const calm = matchMedia('(prefers-reduced-motion: reduce)');
const $ = selector => document.querySelector(selector);

// Build a frame between two recorded ones. Both have the same numbers in the
// same places, so mixing them pairwise is enough.
const NUMBER = /-?\d+(?:\.\d+)?/g;
function mix(a, b, t) {
  const to = b.match(NUMBER);
  let i = 0;
  return a.replace(NUMBER, n => (+n + (to[i++] - n) * t).toFixed(1));
}
function draw(svg, move, at) {
  const last = move.frames.length - 1;
  const i = Math.min(last - 1, Math.floor(at * last));
  const paths = move.frames[i].map((path, k) => path && mix(path, move.frames[i + 1][k], at * last - i));
  svg.querySelectorAll('path').forEach((node, k) => node.setAttribute('d', paths[k]));
  const [x, y] = paths[4].split(' ');
  const head = svg.querySelector('circle');
  head.setAttribute('cx', x);
  head.setAttribute('cy', y);
}
/** Down and up again. The recorded frames already ease in and out. */
function rep(svg, move, ms, done) {
  const start = performance.now();
  let alive = true;
  requestAnimationFrame(function step(now) {
    if (!alive) return;
    const t = Math.min(1, Math.max(0, (now - start) / ms));
    draw(svg, move, t < .5 ? t * 2 : 2 - t * 2);
    if (t < 1) requestAnimationFrame(step); else done?.();
  });
  return () => { alive = false; };
}

const moves = fetch(new URL('moves.json', import.meta.url)).then(r => r.json());

// ------------------------------------------------------------------- hero
const grid = $('.year');
if (grid) {
  const { days, months } = squares(new Date());
  grid.innerHTML = days;
  $('.months').innerHTML = months;
  const today = $('.today');
  const figure = $('.athlete');
  let count = 0;
  let stop;
  const show = () => {
    count++;
    today.className = `l${level(count)} today done`;
    today.classList.remove('pop');
    void today.offsetWidth;
    today.classList.add('pop');
    $('.streak b').textContent = streak(true);
    $('.today-note').textContent = count === 1 ? '1 set today' : `${count} sets today`;
  };
  $('.log').addEventListener('click', async () => {
    if (calm.matches) return show();
    const [squat] = await moves;
    stop?.();
    // The set counts once he stands again, like in the gym.
    stop = rep(figure, squat, 1150, show);
  });
}

// ------------------------------------------------------------------ moves
const picker = $('.picker');
if (picker) {
  const buttons = [...picker.querySelectorAll('button')];
  let stop, pause, visible = false, current = buttons[0];
  const halt = () => { stop?.(); clearTimeout(pause); };
  const play = async () => {
    halt();
    if (calm.matches || !visible) return;
    const move = (await moves)[buttons.indexOf(current)];
    const svg = current.querySelector('svg');
    halt();
    stop = rep(svg, move, move.ms * 2, () => { pause = setTimeout(play, 500); });
  };
  const choose = async button => {
    const all = await moves;
    halt();
    draw(current.querySelector('svg'), all[buttons.indexOf(current)], 0);
    current = button;
    for (const b of buttons) b.setAttribute('aria-pressed', b === button);
    $('.tip').textContent = button.dataset.tip;
    play();
  };
  for (const button of buttons) button.addEventListener('click', () => choose(button));
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    if (visible) play(); else halt();
  }, { threshold: .3 }).observe(picker);
}
