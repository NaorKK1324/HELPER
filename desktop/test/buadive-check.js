// node test/buadive-check.js: the BUA Dive adapter (src/buadive.js) against a fake `buadive mcp`, offline. The real one is never run.
'use strict'
const cp = require('child_process')
const { createBuadive, needsYes } = require('../src/buadive')

let passed = 0, failed = 0
const ok = (c, name) => (c ? passed++ : (failed++, console.log(`FAIL  ${name}`)))
const fails = async (p, re, name) => { try { await p; ok(false, name) } catch (e) { ok(re.test(e.message), `${name} (${e.message})`) } }

const FAKE = `
const o = JSON.parse(process.argv[1]); let win = 'Shop', n = 0
console.log('INFO a log line on stdout')
require('readline').createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l); if (m.id === undefined) return
  const send = (result) => console.log(JSON.stringify({ jsonrpc: '2.0', id: m.id, result }))
  const text = (t, isError = false) => send({ content: [{ type: 'text', text: t }], isError })
  if (m.method === 'initialize') return send({ serverInfo: { name: 'buadive', version: o.version } })
  const { name, arguments: a } = m.params
  if (name === 'desktop_status') return text(JSON.stringify({ confirm_dialog_enabled: o.confirm, env: Object.keys(process.env) }))
  if (name === 'desktop_observe') { if (o.moves && ++n > 1) win = 'Other'; return text('WIN: "' + win + '" (app.exe) [0,0..9,9]\\nUI (2 nodes):\\ne1 btn "הבא" @(1,1)\\ne2 btn "שלח" @(2,2)\\n') }
  if (name === 'desktop_act') return a.tool === 'wait' ? undefined : text('did ' + JSON.stringify(a))
})`
const make = (fake = {}, opts = {}) => {
  const asked = [], spawned = []
  const b = createBuadive({
    exe: 'C:\\x y\\buadive.exe', sha256: 'a'.repeat(64), hash: () => 'a'.repeat(64),
    ask: async (q) => { asked.push(q); return opts.yes !== false }, kill: (p) => p.kill('SIGKILL'),
    spawn: (exe, args, so) => { spawned.push({ exe, args, so }); return cp.spawn(process.execPath, ['-e', FAKE, JSON.stringify({ version: '6.0.1', confirm: true, ...fake })], so) },
    ...opts,
  })
  return { b, asked, spawned }
}

;(async () => {
  process.env.SECRET_TEST_KEY = 'x'
  let t = make()
  ok(/הבא/.test(await t.b.observe()), 'reads the screen, past a log line on stdout')
  const s = t.spawned[0]
  ok(s.args.join() === 'mcp' && s.so.shell === false && s.so.env.RUST_LOG === 'off', 'starts `buadive.exe mcp`, no shell, no logs')
  ok(!('SECRET_TEST_KEY' in s.so.env), "HELPER's keys do not reach it")
  ok(/"name":"הבא"/.test(await t.b.act('click', { name: 'הבא', id: 'e2' })) && !t.asked.length, 'a plain click runs alone')
  ok(!/e2/.test(await t.b.act('click', { name: 'הבא', id: 'e2' })), 'a wrong id cannot point a harmless name at another button')
  await t.b.act('click', { name: 'שלח' })
  ok(t.asked.length === 1 && /שלח/.test(t.asked[0]), 'a Hebrew send button is asked first')
  await fails(t.b.act('read_file', { path: 'x' }), /חסומה/, 'files are blocked')
  await fails(t.b.act('hold_key', { key: 'w' }), /חסומה/, 'held keys are blocked')
  const slow = t.b.act('wait', {})
  setTimeout(() => t.b.stop(), 150)
  const at = Date.now()
  await fails(slow, /נעצר/, 'stop ends an action in the middle')
  ok(Date.now() - at < 2000 && !t.b.running(), 'and the process is gone')
  ok(/הבא/.test(await t.b.observe()) && t.spawned.length === 2, 'the next ask starts a fresh one')
  t.b.stop()

  t = make({}, { yes: false })
  await fails(t.b.act('click', { name: 'שלח' }), /לא אישרת/, 'a no stops it')
  t.b.stop()
  t = make({ moves: true })
  await fails(t.b.act('click', { name: 'שלח' }), /התחלף/, 'another window in front after the yes: nothing is clicked')
  t.b.stop()
  t = make()
  t.b.stop()
  let held
  t = make({}, { ask: () => new Promise((r) => { held = r }) })
  const waiting = t.b.act('click', { name: 'שלח' })
  while (!held) await new Promise((r) => setTimeout(r, 20))
  t.b.stop(); held(true)
  await fails(waiting, /נעצר/, 'a yes that comes after a stop does nothing')
  ok(!t.b.running(), 'and starts nothing')

  await fails(make({ version: '6.1.0' }).b.observe(), /גרסה/, 'another version is refused')
  await fails(make({ confirm: false }).b.observe(), /חלון האישור/, 'its confirm dialog off: refused')
  t = make({}, { hash: () => 'b'.repeat(64) })
  await fails(t.b.observe(), /SHA-256/, 'another file is refused')
  ok(!t.spawned.length, 'and never started')
  t = make({}, { askMs: 200 })
  await fails(t.b.act('wait', {}), /לא ענה/, 'no answer in time')
  ok(!t.b.running(), 'and the process is stopped')

  const seen = 'WIN: "ok" (a.exe) [0,0..1,1]\ne1 btn "Next" @(1,1)'
  for (const [tool, args, ask] of [
    ['click', { name: 'Next' }, false], ['click', { name: 'Nex' }, true], ['click', { name: 'ok' }, true], ['click', { x: 1, y: 1 }, true],
    ['click', { name: 'Delete' }, true], ['type_text', { text: 'שלום' }, false], ['type_text', { text: 'שלום', press_enter: true }, true],
    ['type_text', { text: 'a\nb' }, true], ['hotkey', { keys: 'Enter' }, true], ['hotkey', { keys: 'ctrl+c' }, false],
    ['open_url', { url: 'https://a.b' }, false], ['open_url', { url: 'file:///c:/x' }, true], ['open_app', { app: 'powershell' }, true],
    ['open_app', { app: 'notepad' }, false], ['window_control', { action: 'close' }, true], ['scroll', {}, false],
  ]) ok(Boolean(needsYes(tool, args, seen)) === ask, `${tool} ${JSON.stringify(args)} ${ask ? 'asks' : 'runs alone'}`)

  console.log(`buadive: ${passed} passed, ${failed} failed`)
  process.exit(failed ? 1 : 0)
})()
