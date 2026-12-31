// "עוד 10 דקות" right after a reminder rang: the same reminder again later, at once, with no model. People answer a
// reminder this way, and the model used to read it as a new request (or as a remark) and sometimes set nothing.
// Taken as a snooze only when it is clearly about the reminder: a swipe-reply on it, or words like "תזכיר לי שוב"
// within 30 minutes of the ring, or a bare time within 10 minutes. Anything else goes to the model as before.
// SNOOZE_FAST=off: always the model.
import { config } from './config.js'
import { state, save, newId } from './store.js'
import { spokenWhen } from './when-text.js'

const WORDS = { 'חמש': 5, 'עשר': 10, 'רבע שעה': 15, 'עשרים': 20, 'חצי שעה': 30, 'שעה': 60, 'שעה וחצי': 90, 'שעתיים': 120, 'שעתיים וחצי': 150, 'שלוש שעות': 180 }
const UNIT = "(?:דקות|דקה|דק'?|ד'?)"
// "שעה וחצי", "שלוש שעות" and "3 שעות" too (SNOOZE_HOURS=off: minutes and the words before only).
const hoursOn = String(process.env.SNOOZE_HOURS || '').toLowerCase() !== 'off'
const AMOUNT = hoursOn
  ? `(\\d{1,3})(?: ?${UNIT})?|(חמש|עשר|עשרים)(?: ${UNIT})?|(רבע שעה|חצי שעה|שעתיים וחצי|שעה וחצי|שלוש שעות|שעתיים|שעה)|(\\d{1,2}) ?שעות`
  : `(\\d{1,3})(?: ?${UNIT})?|(חמש|עשר|עשרים)(?: ${UNIT})?|(רבע שעה|חצי שעה|שעתיים|שעה)`
const ASK = '(?:תזכיר(?:י)?(?: לי)?|תזכורת)'
const RE = new RegExp(`^(${ASK} )?(שוב )?(?:עוד|בעוד|תוך|אחרי) (?:${AMOUNT})( שוב)?$`)
const BARE = new RegExp(`^(?:נודניק|${ASK} (?:לי )?שוב|שוב (?:בעוד|עוד) קצת|עוד קצת)$`)

const hhmm = (ms) => new Date(ms).toLocaleTimeString('he-IL', { hour: '2-digit', minute: '2-digit' })

// { min, strong } or null. strong: the words themselves say "remind me again", not only a time.
export function parseSnooze(text) {
  const t = String(text || '').trim().replace(/[.!?,]+$/, '').replace(/\s+/g, ' ')
  if (BARE.test(t)) return { min: 10, strong: true }
  const m = t.match(RE)
  if (!m) return null
  const hours = hoursOn ? m[6] : undefined
  const again = hoursOn ? m[7] : m[6]
  const min = m[3] ? Number(m[3]) : hours ? Number(hours) * 60 : WORDS[m[4] || m[5]]
  if (!(min >= 1 && min <= 720)) return null
  return { min, strong: Boolean(m[1] || m[2] || again) }
}

// A part of the day instead of a number: "תזכיר לי בערב", "מחר בבוקר", "בצהריים". -> { at, strong } or null.
// Today's part when it is still ahead, tomorrow's when the words say tomorrow; a part already past today is not
// guessed. SNOOZE_PARTS=off: numbers only.
const PARTS = { 'בבוקר': [8, 0], 'בצהריים': [13, 0], 'אחר הצהריים': [16, 0], 'אחה"צ': [16, 0], 'בערב': [19, 0], 'הלילה': [21, 0], 'בלילה': [21, 0] }
const PART_RE = new RegExp(`^(${ASK} )?(?:לי )?(שוב )?(מחר)?(?: ?(בבוקר|בצהריים|אחר הצהריים|אחה"צ|בערב|הלילה|בלילה))?( שוב)?$`)
export function parsePart(text, now = Date.now()) {
  if (String(process.env.SNOOZE_PARTS || '').toLowerCase() === 'off') return null
  const t = String(text || '').trim().replace(/[.!?,]+$/, '').replace(/\s+/g, ' ')
  const m = t.match(PART_RE)
  if (!m || (!m[3] && !m[4])) return null
  const [h, min] = PARTS[m[4]] || [9, 0]
  const d = new Date(now)
  if (m[3]) d.setDate(d.getDate() + 1)
  d.setHours(h, min, 0, 0)
  if (d.getTime() <= now + 5 * 60000) return null
  return { at: d.getTime(), strong: Boolean(m[1] || m[2] || m[5]) }
}

// Kept by the scheduler each time a reminder rings (src/scheduler.js).
export function noteRung(r, now = Date.now()) {
  state.lastRung = { id: r.id, text: r.text, at: now }
}

// The reply when it was a snooze (the reminder is already set again), or null to let the message go on.
export function snoozeReply(text, { now = Date.now(), quoted = '' } = {}) {
  if (!config.snoozeFast) return null
  const part = parseSnooze(text) ? null : parsePart(text, now)
  const p = parseSnooze(text) || part
  const r = state.lastRung
  if (!p || !r?.text || !(now >= r.at)) return null
  const age = now - r.at
  const onIt = Boolean(quoted) && String(quoted).includes(String(r.text).slice(0, 40))
  if (!(onIt || (p.strong && age <= 30 * 60000) || age <= 10 * 60000)) return null
  const at = part ? part.at : now + p.min * 60000
  state.reminders.push({ id: newId(), text: r.text, at: new Date(at).toISOString(), repeat: 'none', snoozed: true })
  state.lastRung = null
  save()
  return part ? `בסדר, אזכיר לך שוב ${spokenWhen(at, now)}.` : `בסדר, אזכיר לך שוב ב-${hhmm(at)}.`
}
