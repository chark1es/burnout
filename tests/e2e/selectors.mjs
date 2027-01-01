// Shared DOM contract for Playwright and Android's CDP probes. Prefer
// accessible names. Only presentation details without roles need CSS.
export const ui = {
  layer: '.layer:not(.leaving):not(.covered)',
  layers: '.layer:not(.leaving)',
  pane: '.pane:not([hidden])',
  scrollers: '.pane:not([hidden]),.screen,.sheet-body',
  move: '.move',
  panel: '.hero',
  dial: '.dial',
  logButton: '.stick button',
  tileIcon: '.thumb svg.i',
  tab: 'nav [aria-current]',
  keyboard: 'html.kb',
  email: 'input[type=email]',
  code: 'input[autocomplete="one-time-code"]',
  digits: '.boxes span',
  firstName: 'input[autocomplete="given-name"]',
  timer: '[role=timer]',
  alert: '[role=alert],[role=alertdialog]',
  meal: 'textarea[aria-label="What did you eat?"]',
  send: 'button[aria-label="Next"],button[aria-label="Estimate"]',
  addFood: '.food-fab',
  dock: '.dock',
  pad: '.dock.composing',
  calories: '.sum .num',
  macros: '.macros b',
  set: '[aria-label="Sets so far"] li',
  cell: 'i',
  version: '.row .end',
  canvas: '.anim-canvas',
  dots: '.anim-dot',
  preview: '.anim-stage [role=img] path',
};
export const top = page => page.locator(ui.layer);
export const button = (page, name) => top(page).getByRole('button', { name, exact: true });
export const field = (page, name) => top(page).locator('label').filter({ hasText: name }).locator('input');
export const food = (page, name) => top(page).getByRole('button', { name: new RegExp('^' + name + ', ') });
export const streak = page => button(page, /^\d+\s*day streak$/);
export const graph = page => top(page).getByRole('region', { name: /Workout days/ });
export const day = (page, sets) => graph(page).getByRole('button', { name: new RegExp(', ' + sets + ' sets?$') });
export const meal = page => top(page).getByRole('textbox', { name: 'What did you eat?' });
export const ai = (page, on) => top(page).getByRole('switch', { name: 'AI estimates', ...(on === undefined ? {} : { checked: on }) });
export const send = page => button(page, /^(Next|Estimate)$/);
export const sheet = page => top(page).getByRole('dialog');
export const theme = (page, mode) => page.locator('html[data-theme=' + mode + ']');
