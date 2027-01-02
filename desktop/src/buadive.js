// BUA Dive (MIT, Ali Sharjeel, v6.0.1) as the PC agent's hands, unchanged, in its own process: `buadive.exe mcp`,
// JSON-RPC one line each way on stdin/stdout. HELPER stays the brain. Off until settings.buadiveHands is true.
//
// Three things BUA Dive does not do for us in this mode (read in its v6.0.1 source), so they are done here:
//  - its confirm dialog knows English, German, French, Chinese, Polish and Romanian labels, NOT Hebrew ("שלח", "מחק"):
//    every risky step is asked here first, and its own dialog still has to be on;
//  - its stdio loop handles one request at a time, so desktop_stop waits behind a running action: stop() ends the process;
//  - it logs to stdout by default: RUST_LOG=off, and a line that is not JSON is skipped.
'use strict'
const fs = require('fs')
const crypto = require('crypto')
const cp = require('child_process')

const VERSION = '6.0.1'
// Everything else is refused: files, clipboard reads, memory, held keys and free drags (a stop could leave a key down).
const FREE = new Set(['inspect', 'read_page', 'list_windows', 'list_apps', 'wait', 'scroll', 'show_numbers', 'hide_numbers'])
const GATED = new Set(['click', 'type_text', 'hotkey', 'open_url', 'open_app', 'switch_tab', 'focus_window', 'window_control'])
const RISKY = /שלח|שליחה|שגר|פרסם|פרסום|שתף|מחק|מחיק|הסר|קנ(ה|ייה|יה)|רכוש|רכישה|שלם|תשלום|הזמן|הזמנה|אשר|אישור|העבר|התקן|הסכמ|צא|התנתק|send|post|publish|share|delete|remove|erase|buy|purchase|pay|order|checkout|submit|confirm|approve|transfer|install|uninstall|agree|sign.?out|log.?out/i
const SAFE_KEYS = new Set(['escape', 'esc', 'tab', 'shift+tab', 'up', 'down', 'left', 'right', 'home', 'end', 'pageup', 'pagedown', 'ctrl+c', 'ctrl+t', 'ctrl+tab', 'ctrl+l', 'ctrl+f'])

/** Why this step needs his yes; '' when it may run alone. `seen` is the text of a fresh desktop_observe. */
function needsYes(tool, args, seen) {
  if (FREE.has(tool)) return ''
  if (tool === 'switch_tab' || tool === 'focus_window') return ''
  if (tool === 'window_control') return /^(focus|minimize|maximize|restore)$/i.test(args.action || 'focus') ? '' : 'לסגור חלון'
  if (tool === 'open_url') return /^https?:\/\//i.test(String(args.url || '')) ? '' : 'לפתוח כתובת שאינה אתר'
  if (tool === 'open_app') return args.args || /cmd|powershell|pwsh|terminal|regedit|wscript|cscript|mshta|bash|wsl|^wt$/i.test(String(args.app || '')) ? 'להפעיל תוכנה רגישה' : ''
  if (tool === 'hotkey') return SAFE_KEYS.has(String(args.keys || '').toLowerCase().replace(/\s/g, '')) ? '' : 'ללחוץ על קיצור מקלדת'
  if (tool === 'type_text') return args.press_enter || /[\r\n]/.test(String(args.text || '')) ? 'להקליד ולשלוח ב-Enter' : ''
  if (tool === 'click') {
    const name = String(args.name || '').trim()
    if (!name) return 'ללחוץ על משהו בלי שם'
    if (RISKY.test(name)) return 'ללחוץ'
    // The name must be on the screen exactly: BUA Dive also matches a part of a name, and could hit another button.
    if (!String(seen || '').split('\n').some((l) => !/^(WIN|OPEN|TABS):/.test(l) && l.toLowerCase().includes(` "${name.toLowerCase()}"`))) return 'ללחוץ על משהו שלא זיהיתי בוודאות'
    return ''
  }
  return 'להריץ פעולה'
}

/** The window line of an observe ("WIN: "title" (app.exe) [..]"), without its position. */
const windowOf = (seen) => (/^WIN: (.*) \[[^\]]*\]\s*$/m.exec(String(seen || '')) || [])[1] || ''

const sha256 = (file) => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex')

/**
 * @param {{exe: string, sha256: string, ask: (q: string) => Promise<boolean>, spawn?: Function, kill?: Function,
 *          hash?: (file: string) => string, timeoutMs?: number, askMs?: number}} o
 */
function createBuadive(o) {
  const spawn = o.spawn || cp.spawn
  const hash = o.hash || sha256
  // The whole tree: BUA Dive reads the screen from a helper process of its own.
  const kill = o.kill || ((p) => (process.platform === 'win32' ? cp.spawn('taskkill', ['/PID', String(p.pid), '/T', '/F'], { windowsHide: true }) : p.kill('SIGKILL')))
  const pending = new Map()
  let proc = null, ready = null, id = 0, stops = 0

  function drop(p, why) {
    if (p !== proc) return
    proc = null
    ready = null
    for (const r of pending.values()) r.reject(new Error(why))
    pending.clear()
  }

  function request(method, params, ms = o.timeoutMs || 20000) {
    return new Promise((resolve, reject) => {
      if (!proc) return reject(new Error('BUA Dive לא רץ'))
      const n = ++id, p = proc
      // A late answer could still be an action about to happen, so a timeout ends the process too.
      const timer = setTimeout(() => { kill(p); drop(p, 'BUA Dive לא ענה בזמן, עצרתי אותו') }, ms)
      const done = (f) => (v) => { clearTimeout(timer); pending.delete(n); f(v) }
      pending.set(n, { resolve: done(resolve), reject: done(reject) })
      p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: n, method, params }) + '\n')
    })
  }

  async function call(name, args, ms) {
    const r = await request('tools/call', { name, arguments: args || {} }, ms)
    const text = (r.content || []).map((c) => c.text || '').join('\n')
    if (r.isError) throw new Error(text || 'הפעולה נכשלה')
    return text
  }

  async function start() {
    if (!/^[0-9a-f]{64}$/i.test(o.sha256 || '')) throw new Error('חסר SHA-256 של BUA Dive בהגדרות')
    if (hash(o.exe).toLowerCase() !== o.sha256.toLowerCase()) throw new Error('הקובץ של BUA Dive לא תואם ל-SHA-256 שאושר')
    // Only what Windows needs: none of HELPER's keys reach it.
    const keep = ['PATH', 'SYSTEMROOT', 'WINDIR', 'SYSTEMDRIVE', 'USERPROFILE', 'USERNAME', 'APPDATA', 'LOCALAPPDATA', 'PROGRAMDATA', 'PROGRAMFILES', 'PROGRAMFILES(X86)', 'PUBLIC', 'TEMP', 'TMP', 'HOME']
    const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => keep.includes(k.toUpperCase())))
    const p = spawn(o.exe, ['mcp'], { env: { ...env, RUST_LOG: 'off' }, stdio: ['pipe', 'pipe', 'ignore'], windowsHide: true, shell: false })
    proc = p
    let buf = ''
    p.stdout.setEncoding('utf8')
    p.stdout.on('data', (c) => {
      buf += c
      for (let i; (i = buf.indexOf('\n')) >= 0;) {
        const line = buf.slice(0, i)
        buf = buf.slice(i + 1)
        let m
        try { m = JSON.parse(line) } catch { continue }
        const r = pending.get(m && m.id)
        if (r) m.error ? r.reject(new Error(m.error.message || 'שגיאה')) : r.resolve(m.result || {})
      }
    })
    p.stdin.on('error', () => {})
    p.on('error', (e) => drop(p, `BUA Dive לא עלה: ${e.message}`))
    p.on('exit', () => drop(p, 'BUA Dive נסגר'))
    try {
      const init = await request('initialize', { protocolVersion: '2024-11-05', capabilities: {}, clientInfo: { name: 'helper-pn', version: '1' } })
      if (init.serverInfo?.name !== 'buadive' || init.serverInfo?.version !== VERSION) throw new Error(`גרסה לא צפויה של BUA Dive: ${init.serverInfo?.version || '?'}`)
      p.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n')
      const status = JSON.parse(await call('desktop_status'))
      if (status.confirm_dialog_enabled !== true) throw new Error('חלון האישור של BUA Dive כבוי, לא ממשיך')
    } catch (e) {
      if (proc === p) { kill(p); drop(p, e.message) }
      throw e
    }
  }

  const connect = () => (ready ??= start().catch((e) => { ready = null; throw e }))

  async function observe(maxNodes = 90) {
    await connect()
    return call('desktop_observe', { max_nodes: maxNodes })
  }

  /** One action. Throws when it is refused, denied, stopped or failed; "sent" is not "done", so observe again after it. */
  async function act(tool, args = {}) {
    if (!FREE.has(tool) && !GATED.has(tool)) throw new Error(`הפעולה ${tool} חסומה`)
    const mine = stops
    const still = () => { if (stops !== mine) throw new Error('נעצר') }
    const a = { ...args }
    // The ids change between two reads of the screen, and BUA Dive reads it again before a click. The name stays.
    if (tool === 'click' && a.name) { delete a.id; delete a.x; delete a.y; delete a.number }
    const seen = FREE.has(tool) ? '' : await observe(200)
    still()
    const why = needsYes(tool, a, seen)
    if (why) {
      const what = a.name || a.keys || a.url || a.app || a.title || (a.text ? `"${String(a.text).slice(0, 60)}"` : '')
      if (!(await o.ask(`${why}${what ? `: ${what}` : ''} (${windowOf(seen) || 'החלון הפעיל'})?`))) throw new Error('לא אישרת')
      still()
      // The question may have taken the focus, and then the click would land in another window.
      if (windowOf(await observe(10)) !== windowOf(seen)) throw new Error('החלון הפעיל התחלף בזמן האישור, לא נגעתי')
      still()
    }
    await connect()
    still()
    // Its own confirm dialog may be waiting for him, so an action gets longer than a read.
    return call('desktop_act', { tool, args: a }, o.askMs || 60000)
  }

  /** Stops at once, also in the middle of an action. The next call starts a fresh process. */
  function stop() {
    stops++
    const p = proc
    if (p) { kill(p); drop(p, 'נעצר') }
  }

  return { observe, act, stop, running: () => Boolean(proc) }
}

module.exports = { createBuadive, needsYes, windowOf, VERSION }
