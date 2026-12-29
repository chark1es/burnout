// The sample year in the hero. Shared by the build and the page, so the
// squares are there before any script runs.
const DAY = 86400000;

/** Sets logged `ago` days before today by someone who started in spring. */
export function sets(ago) {
  if (ago < 1 || ago > 262) return 0;
  if ((ago > 148 && ago < 161) || (ago > 24 && ago < 29)) return 0; // Holidays.
  const roll = (ago * 7919 + ago * ago * 31 + 17) % 97;
  // Never more than two days off in a row since the last one.
  const trained = ago < 58 ? [1, 3, 4, 6].includes(ago % 7) || roll > 88 : roll < 34 + (262 - ago) / 9;
  return trained ? 3 + (roll * 5 + ago) % 16 : 0;
}

/** Four steps, at the same counts as the app. */
export const level = n => n === 0 ? 0 : n < 5 ? 1 : n < 10 ? 2 : n < 16 ? 3 : 4;

/** Days trained, up to two rest days apart. */
export function streak(today) {
  let days = 0;
  for (let ago = today ? 0 : 1, rest = 0; rest <= 2; ago++) {
    if (ago === 0 || sets(ago)) { days++; rest = 0; } else rest++;
  }
  return days;
}

/** 53 weeks from Monday, ending on `now`. */
export function year(now) {
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  const weekday = (new Date(today).getUTCDay() + 6) % 7;
  const cells = [];
  for (let ago = 52 * 7 + weekday; ago >= 0; ago--) {
    cells.push({ ago, month: new Date(today - ago * DAY).getUTCMonth(), date: new Date(today - ago * DAY).getUTCDate() });
  }
  return cells;
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
export function squares(now) {
  const cells = year(now);
  const days = cells.map(c => `<i class="l${level(sets(c.ago))}${c.ago ? '' : ' today'}"></i>`).join('');
  const months = [];
  for (let week = 0; week < 53; week++) {
    const first = cells.slice(week * 7, week * 7 + 7).find(c => c.date === 1);
    months.push(`<span>${first && week < 51 ? MONTHS[first.month] : ''}</span>`);
  }
  return { days, months: months.join('') };
}
