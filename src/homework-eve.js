// The evening before homework is due, one short message with what is still open for tomorrow, from the school
// groups and Webtop. Classroom work already gets its own evening-before reminder (scheduler.js classroomRound), so it
// is not said twice. 19:00 to 21:30 in the school's zone, outside quiet hours, once a day, only while the homework
// list is on (SCHOOLWORK=on). It only reminds: nothing is marked or sent anywhere.
// HOMEWORK_EVE=off: never sent.
import { state, save } from './store.js'
import { inQuietHours } from './outbox.js'
import * as SW from './schoolwork.js'

export const homeworkEveOn = () => String(process.env.HOMEWORK_EVE || '').toLowerCase() !== 'off'
const FROM = 19 * 60
const UNTIL = 21 * 60 + 30
const MAX_LINES = 6

export function eveHomeworkText(items = []) {
  if (!items.length) return ''
  const line = (i) => `• ${i.title} (${i.where}${i.time ? `, עד ${i.time}` : ''})`
  const head = items.length === 1 ? 'תזכורת: למחר יש להגיש את זה, ועוד לא סימנת שסיימת:' : `תזכורת: למחר יש ${items.length} דברים להגיש, ועוד לא סימנת שסיימת:`
  const lines = items.slice(0, MAX_LINES).map(line)
  if (items.length > MAX_LINES) lines.push(`ועוד ${items.length - MAX_LINES}. הרשימה המלאה: "מה פתוח בשיעורי בית?"`)
  return [head, ...lines, items.length === 1 ? 'כשסיימת תגיד «עשיתי» ואסמן.' : 'כשסיימת משהו תגיד "סיימתי את" והמספר מהרשימה, ואסמן.'].join('\n')
}

export async function homeworkEveJob(notify, nowMs = Date.now()) {
  if (!homeworkEveOn() || !SW.enabled() || !state.owner) return null
  const now = SW.wall(nowMs)
  if (now.minutes < FROM || now.minutes >= UNTIL || inQuietHours(new Date(nowMs))) return null
  const box = (state.homeworkEve ??= {})
  if (box.day === now.day) return null
  // When the day's homework summary is set for the evening and already went out today, it listed tomorrow's work
  // too, so this would only say it again.
  const { dailyTime } = SW.settings()
  if (dailyTime && dailyTime >= '17:00' && SW.load().lastDaily === now.day) {
    box.day = now.day
    save()
    return null
  }
  const items = SW.dueTomorrow(nowMs)
  box.day = now.day
  save()
  if (!items.length) return null
  const text = eveHomeworkText(items)
  await notify(text, false, `homework-eve:${now.day}`)
  return text
}

// The morning after: homework from the groups or Webtop that was due yesterday and is still open here, asked about
// once, so the list stays true (he often hands work in without telling Helper). 07:30 to 11:00 in the school's zone,
// outside quiet hours, once a day. Nothing is marked until he says so. HOMEWORK_OVERDUE_ASK=off: never asked.
export const overdueAskOn = () => String(process.env.HOMEWORK_OVERDUE_ASK || '').toLowerCase() !== 'off'
export function overdueText(items = []) {
  if (!items.length) return ''
  if (items.length === 1) return `אתמול היה להגיש את ${items[0].title} (${items[0].where}), ואצלי זה עוד פתוח. הגשת? אם כן, תגיד «עשיתי» ואסמן.`
  const lines = items.slice(0, MAX_LINES).map((i) => `${i.n}. ${i.title} (${i.where})`)
  return [`אתמול היה להגיש ${items.length} דברים שאצלי עוד פתוחים:`, ...lines, 'מה מהם הגשת? תגיד "סיימתי את" והמספרים, ואסמן.'].join('\n')
}
export async function homeworkOverdueJob(notify, nowMs = Date.now()) {
  if (!overdueAskOn() || !SW.enabled() || !state.owner) return null
  const now = SW.wall(nowMs)
  if (now.minutes < 7 * 60 + 30 || now.minutes >= 11 * 60 || inQuietHours(new Date(nowMs))) return null
  const box = (state.homeworkEve ??= {})
  if (box.askedDay === now.day) return null
  box.askedDay = now.day
  save()
  const items = SW.dueYesterday(nowMs)
  if (!items.length) return null
  const text = overdueText(items)
  await notify(text, false, `homework-overdue:${now.day}`)
  return text
}
