// A time the way a person says it in Hebrew: "בעוד 20 דקות (18:30)", "היום ב-18:30", "מחר ב-09:00",
// "ביום שלישי ב-09:00", "ב-24.12 ב-09:00". Not "12.12.2026, 9:00:00", which the model would copy as is.
// Local time is the process time zone (config sets TZ, Asia/Jerusalem by default).
const DAYS = ['ראשון', 'שני', 'שלישי', 'רביעי', 'חמישי', 'שישי', 'שבת']
const pad = (n) => String(n).padStart(2, '0')
const clock = (d) => `${pad(d.getHours())}:${pad(d.getMinutes())}`
const midnight = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()

export function spokenWhen(at, now = new Date()) {
  const d = at instanceof Date ? at : new Date(at)
  const n = now instanceof Date ? now : new Date(now)
  if (isNaN(d)) return ''
  const mins = Math.round((d - n) / 60000)
  if (mins >= 1 && mins < 60) return `בעוד ${mins === 1 ? 'דקה' : minutesText(mins)} (${clock(d)})`
  const days = Math.round((midnight(d) - midnight(n)) / 86400000)
  // Within the next hour and three quarters, the same day: "בעוד שעה (18:30)", "בעוד שעה וחצי (19:00)", the way
  // a person says it (SPOKEN_TIME=plain: "היום ב-18:30").
  if (days === 0 && !plainTime()) {
    if (mins >= 60 && mins < 75) return `בעוד שעה (${clock(d)})`
    if (mins >= 75 && mins < 105) return `בעוד שעה וחצי (${clock(d)})`
  }
  if (days === 0) return `היום ב-${clock(d)}`
  if (days === 1) return `מחר ב-${clock(d)}`
  if (days === -1) return `אתמול ב-${clock(d)}`
  if (days > 1 && days < 7) return `ביום ${DAYS[d.getDay()]} ב-${clock(d)}`
  const year = d.getFullYear() === n.getFullYear() ? '' : `.${d.getFullYear()}`
  return `ב-${d.getDate()}.${d.getMonth() + 1}${year} ב-${clock(d)}`
}

// A reminder that fires late (the computer was off): when it was meant for, in words. '' when it is on time.
export function lateNote(was, now = new Date(), graceMs = 5 * 60000) {
  const d = new Date(was), n = now instanceof Date ? now : new Date(now)
  if (isNaN(d) || n - d <= graceMs) return ''
  return ` (באיחור, הייתה אמורה להגיע ${spokenWhen(d, n)})`
}

// How long ago, as a person says it: "דקה", "12 דקות", "שעה", "שעתיים", "3 שעות", "יום". Not "180 דקות".
// Also "רבע שעה", "חצי שעה", "שעה וחצי", "שעתיים וחצי", the way people say them, so 90 minutes is not rounded to
// "שעתיים". SPOKEN_TIME=plain: minutes and whole hours only, as before.
const plainTime = () => String(process.env.SPOKEN_TIME || '').toLowerCase() === 'plain'
// "שתי דקות", not "2 דקות" (SPOKEN_TIME=plain: the digit).
function minutesText(mins) {
  return mins === 2 && !plainTime() ? 'שתי דקות' : `${mins} דקות`
}
export function spokenAgo(seconds) {
  const mins = Math.max(1, Math.round(Number(seconds || 0) / 60))
  if (mins === 1) return 'דקה'
  if (!plainTime()) {
    if (mins >= 14 && mins <= 16) return 'רבע שעה'
    if (mins >= 28 && mins <= 32) return 'חצי שעה'
    if (mins >= 44 && mins <= 46) return 'שלושת רבעי שעה'
  }
  if (mins < 60) return minutesText(mins)
  if (!plainTime()) {
    if (mins < 75) return 'שעה'
    if (mins < 105) return 'שעה וחצי'
    if (mins < 135) return 'שעתיים'
    if (mins < 165) return 'שעתיים וחצי'
  }
  const hours = Math.round(mins / 60)
  if (hours === 1) return 'שעה'
  if (hours === 2) return 'שעתיים'
  if (hours < 24) return `${hours} שעות`
  const days = Math.round(hours / 24)
  // Whole weeks and then months, as people say it ("שבועיים", not "14 ימים"); other days under four weeks stay
  // exact, because "לפני 9 ימים" about a deadline says more than "שבוע".
  if (!plainTime() && days >= 7) {
    if (days < 28 && days % 7 === 0) return days === 7 ? 'שבוע' : days === 14 ? 'שבועיים' : '3 שבועות'
    if (days < 28) return `${days} ימים`
    if (days < 45) return 'חודש'
    if (days < 75) return 'חודשיים'
    if (days < 365) return `${Math.round(days / 30)} חודשים`
    return days < 545 ? 'שנה' : days < 912 ? 'שנתיים' : `${Math.round(days / 365)} שנים`
  }
  return days === 1 ? 'יום' : days === 2 ? 'יומיים' : `${days} ימים`
}
