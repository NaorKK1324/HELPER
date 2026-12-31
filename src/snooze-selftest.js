// node src/snooze-selftest.js: "עוד 10 דקות" after a reminder (src/snooze.js), offline, temp data folder.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'helper-snooze-'))
process.env.HELPER_DATA_DIR = dir
process.env.LLM_API_KEY = 'fake-test-key-0123456789abcdef0123456789abcdef'

const { parseSnooze, snoozeReply, noteRung } = await import('./snooze.js')
const { state } = await import('./store.js')
const { config } = await import('./config.js')

let passed = 0
let failed = 0
const ok = (cond, name) => {
  if (cond) passed++
  else {
    failed++
    console.log(`FAIL  ${name}`)
  }
}

// The words.
ok(parseSnooze('עוד 10 דקות')?.min === 10 && parseSnooze('עוד 10 דקות').strong === false, 'a bare time')
ok(parseSnooze('תזכיר לי עוד רבע שעה')?.min === 15 && parseSnooze('תזכיר לי עוד רבע שעה').strong, 'remind me in a quarter of an hour')
ok(parseSnooze('בעוד חצי שעה')?.min === 30 && parseSnooze('עוד שעה')?.min === 60 && parseSnooze('עוד שעתיים')?.min === 120, 'half an hour, an hour, two hours')
ok(parseSnooze('תזכיר לי שוב')?.min === 10 && parseSnooze('נודניק')?.strong, 'remind me again: 10 minutes')
ok(parseSnooze('עוד חמש דקות')?.min === 5 && parseSnooze("עוד עשר דק'")?.min === 10, 'five and ten, in words')
ok(parseSnooze('עוד 5 דקות שוב')?.strong, 'again at the end')
ok(parseSnooze('עוד שעה וחצי')?.min === 90 && parseSnooze('תזכיר לי בעוד שעתיים וחצי')?.min === 150, 'an hour and a half, two and a half')
ok(parseSnooze('עוד שלוש שעות')?.min === 180 && parseSnooze('עוד 3 שעות')?.min === 180 && parseSnooze('עוד 4 שעות שוב')?.strong, 'three hours, in words and digits')
ok(parseSnooze('עוד 13 שעות') === null, 'more than twelve hours: not a snooze')
ok(parseSnooze('עוד שעה')?.min === 60 && parseSnooze('עוד 20')?.min === 20, 'the old ones still work')
for (const t of ['עוד 10 דקות אני מגיע הביתה', 'תזכיר לי מחר בשמונה', 'מה עוד', 'עוד', 'עוד 0 דקות', 'כמה זמן עוד?'])
  ok(parseSnooze(t) === null, `not a snooze: ${t}`)

// The reminder again.
const T = new Date(2026, 11, 21, 15, 0).getTime()
state.reminders = []
const r = { id: 7, text: 'להתקשר לסבתא', at: new Date(T).toISOString() }
noteRung(r, T)
const out = snoozeReply('עוד 10 דקות', { now: T + 2 * 60000 })
ok(out && out.includes('15:12') && state.reminders.length === 1 && state.reminders[0].text === 'להתקשר לסבתא' && Date.parse(state.reminders[0].at) === T + 12 * 60000, `set again for 10 minutes from now: ${out}`)
ok(state.lastRung === null && snoozeReply('עוד 10 דקות', { now: T + 3 * 60000 }) === null, 'once per ring')

noteRung(r, T)
ok(snoozeReply('עוד 10 דקות', { now: T + 20 * 60000 }) === null, 'a bare time 20 minutes later is about something else')
ok(snoozeReply('תזכיר לי עוד 10 דקות', { now: T + 20 * 60000 }) !== null, 'but "remind me" within half an hour is a snooze')
noteRung(r, T)
ok(snoozeReply('עוד 10 דקות', { now: T + 3 * 3600000, quoted: '⏰ *תזכורת:* להתקשר לסבתא' }) !== null, 'a swipe-reply on the reminder works any time')
noteRung(r, T)
ok(snoozeReply('תזכיר לי שוב', { now: T + 2 * 3600000 }) === null, 'hours later, with nothing pointing at it: the model')
state.lastRung = null
ok(snoozeReply('עוד 10 דקות', { now: T }) === null, 'no reminder rang: the model')
noteRung(r, T)
config.snoozeFast = false
ok(snoozeReply('עוד 10 דקות', { now: T + 60000 }) === null, 'SNOOZE_FAST=off: the model')
config.snoozeFast = true

// A part of the day.
{
  const { parsePart } = await import('./snooze.js')
  const noon = new Date(2026, 11, 20, 12, 0).getTime()
  const eve = parsePart('תזכיר לי בערב', noon)
  ok(eve && new Date(eve.at).getHours() === 19 && new Date(eve.at).getDate() === 20 && eve.strong, 'this evening at 19:00')
  const tm = parsePart('מחר בבוקר', noon)
  ok(tm && new Date(tm.at).getDate() === 21 && new Date(tm.at).getHours() === 8 && !tm.strong, 'tomorrow morning at 08:00, bare')
  ok(new Date(parsePart('תזכיר לי מחר', noon).at).getHours() === 9, 'tomorrow alone: 09:00')
  ok(parsePart('בבוקר', noon) === null, 'this morning is already past: not guessed')
  ok(parsePart('מה יש בערב', noon) === null && parsePart('ערב טוב', noon) === null, 'not a snooze: other words')
  state.lastRung = { id: 9, text: 'לקנות חלב', at: noon - 60000 }
  const said = snoozeReply('תזכיר לי בערב', { now: noon })
  ok(/בסדר, אזכיר לך שוב היום ב-19:00/.test(said || ''), 'reply says when, in words', said)
  ok(state.reminders.some((x) => x.text === 'לקנות חלב' && new Date(x.at).getHours() === 19), 'the reminder is set for the evening')
  state.lastRung = { id: 10, text: 'לקנות חלב', at: noon - 60000 }
  ok(/מחר ב-08:00/.test(snoozeReply('מחר בבוקר', { now: noon }) || ''), 'bare "tomorrow morning" right after: snoozed')
  process.env.SNOOZE_PARTS = 'off'
  ok(parsePart('תזכיר לי בערב', noon) === null, 'SNOOZE_PARTS=off')
  delete process.env.SNOOZE_PARTS
}

console.log('הכול תקין')

fs.rmSync(dir, { recursive: true, force: true })
console.log(`${passed} בדיקות עברו, ${failed} נכשלו`)
if (failed) process.exit(1)
