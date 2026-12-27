'use strict'
// Shows one document of the book at a time. The frame runs no scripts, all is
// done from out here. Safari calls no listeners added inside such a frame, so
// nothing important depends on them.
const info = JSON.parse(document.getElementById('info').textContent)
const frame = document.getElementById('page')
const toc = document.getElementById('toc')
const byId = id => document.getElementById(id)

function load(key) {
  try { return JSON.parse(localStorage.getItem(key)) } catch { return null }
}
function store(key, value) {
  try { localStorage.setItem(key, JSON.stringify(value)) } catch { /* private browsing */ }
}

const names = info.spine.map(([name]) => name)
const settings = Object.assign({ size: 100, theme: null }, load('kashkol:reader'))
const saved = load(info.key)
let current = saved ? Math.max(names.indexOf(saved.name), 0) : info.spine.findIndex(([, linear]) => linear)
if (current < 0) current = 0
// Where to go once the document is there: a fraction of its height or an anchor
let target = saved ? { at: saved.at } : {}
let ready = false

const address = (name, html) => info.base + name.split('/').map(encodeURIComponent).join('/') + (html ? '?as=html' : '')
const inner = () => frame.contentDocument
const scroller = () => inner() && (inner().scrollingElement || inner().documentElement)

function fraction() {
  const s = scroller()
  const room = s ? s.scrollHeight - s.clientHeight : 0
  return room > 0 ? s.scrollTop / room : 0
}

function remember() {
  if (ready) store(info.key, { name: names[current], at: fraction() })
}

function scrollToTarget() {
  const s = scroller()
  if (!s) return
  const anchor = target.anchor && (inner().getElementById(target.anchor) || inner().getElementsByName(target.anchor)[0])
  if (anchor) anchor.scrollIntoView()
  else s.scrollTop = (target.at || 0) * (s.scrollHeight - s.clientHeight)
}

function show(index, to = {}, html = false) {
  remember()
  ready = false
  current = index
  target = to
  frame.style.visibility = 'hidden'
  // replace, so that the back button leaves the book
  frame.contentWindow.location.replace(address(names[index], html))
  update()
}

function step(by) {
  for (let i = current + by; i >= 0 && i < names.length; i += by) {
    if (info.spine[i][1]) return i
  }
  return -1
}

function update() {
  const linear = info.spine.filter(([, l]) => l).length
  const before = info.spine.slice(0, current + 1).filter(([, l]) => l).length
  byId('where').textContent = `${before} / ${linear}`
  byId('previous').disabled = step(-1) < 0
  byId('next').disabled = step(1) < 0
  let here = null
  for (const button of toc.children) {
    button.removeAttribute('aria-current')
    const index = names.indexOf(button.dataset.name)
    if (index >= 0 && index <= current && (!here || index > names.indexOf(here.dataset.name))) here = button
  }
  here?.setAttribute('aria-current', 'true')
}

const colours = {
  light: ['#fff', '#1c1b19', '#8a4b14'],
  sepia: ['#f6ecd9', '#43341f', '#8a4b14'],
  dark: ['#141311', '#cfcbc3', '#e0a262'],
}
const dark = matchMedia('(prefers-color-scheme: dark)')
const theme = () => settings.theme || (dark.matches ? 'dark' : 'light')

function style() {
  document.body.dataset.theme = theme()
  const doc = inner()
  if (!doc?.documentElement || !doc.body) return
  let sheet = doc.getElementById('kashkol-style')
  if (!sheet) {
    sheet = doc.createElementNS('http://www.w3.org/1999/xhtml', 'style')
    sheet.id = 'kashkol-style'
    ;(doc.head || doc.documentElement).appendChild(sheet)
  }
  const [back, ink, link] = colours[theme()]
  // Books set their own colours, which would leave dark text on a dark page
  const forced = theme() === 'light' ? '' : `body * { color: inherit !important; background-color: transparent !important; }
    a[href], a[href] * { color: ${link} !important; }`
  sheet.textContent = `
    html { background: ${back} !important; color: ${ink}; height: auto !important; }
    body { zoom: ${settings.size / 100}; background: transparent !important; max-width: 38em; margin: 0 auto !important; padding: 16px 18px 48px !important;
           height: auto !important; overflow-wrap: break-word; color: ${ink}; line-height: 1.6; }
    img, svg, video { max-width: 100% !important; height: auto; }
    img, svg { max-height: 90vh; object-fit: contain; }
    ${forced}`
}

function loaded() {
  const doc = inner()
  if (!doc || frame.contentWindow.location.href === 'about:blank') return
  const path = frame.contentWindow.location.pathname
  if (!path.startsWith(info.base)) return
  const name = decodeURIComponent(path.slice(info.base.length))
  const index = names.indexOf(name)
  // A link inside the book may have led here
  if (index >= 0 && index !== current) {
    current = index
    target = {}
  }
  const fragment = frame.contentWindow.location.hash.slice(1)
  if (fragment) target = { anchor: decodeURIComponent(fragment) }
  if (doc.getElementsByTagName('parsererror').length && !frame.contentWindow.location.search) {
    show(current, target, true)
    return
  }
  style()
  if (info.rtlText && doc.body && !doc.documentElement.getAttribute('dir') && !doc.body.getAttribute('dir')) {
    doc.body.setAttribute('dir', 'rtl')
  }
  scrollToTarget()
  frame.style.visibility = ''
  ready = true
  update()
  try { doc.addEventListener('keydown', keys) } catch { /* see above */ }
}

function keys(event) {
  if (event.metaKey || event.ctrlKey || event.altKey) return
  const forward = info.rtl ? 'ArrowLeft' : 'ArrowRight'
  const back = info.rtl ? 'ArrowRight' : 'ArrowLeft'
  if (event.key === forward && step(1) >= 0) show(step(1))
  else if (event.key === back && step(-1) >= 0) show(step(-1))
  else if (event.key === 'Escape') contents(false)
}

function contents(open) {
  toc.hidden = !open
  byId('contents').setAttribute('aria-expanded', open)
  if (open) toc.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' })
}

for (const [title, name, anchor, depth] of info.toc.length ? info.toc : names.map((n, i) => [`Part ${i + 1}`, n, null, 0])) {
  const button = document.createElement('button')
  button.textContent = title
  button.dir = 'auto'
  button.dataset.name = name
  button.style.paddingInlineStart = `${14 + depth * 18}px`
  button.addEventListener('click', () => {
    contents(false)
    const index = names.indexOf(name)
    if (index < 0) return
    if (index === current && ready) {
      target = { anchor, at: 0 }
      scrollToTarget()
    } else show(index, { anchor })
  })
  toc.appendChild(button)
}

if (info.rtl) {
  document.querySelector('footer').dir = 'rtl'
  toc.dir = 'rtl'
}
frame.addEventListener('load', loaded)
byId('previous').addEventListener('click', () => step(-1) >= 0 && show(step(-1)))
byId('next').addEventListener('click', () => step(1) >= 0 && show(step(1)))
byId('contents').addEventListener('click', () => contents(toc.hidden))
document.addEventListener('keydown', keys)

function resize(by) {
  const at = fraction()
  settings.size = Math.min(240, Math.max(60, settings.size + by))
  store('kashkol:reader', settings)
  style()
  target = { at }
  scrollToTarget()
}
byId('smaller').addEventListener('click', () => resize(-10))
byId('bigger').addEventListener('click', () => resize(10))
byId('theme').addEventListener('click', () => {
  const all = Object.keys(colours)
  settings.theme = all[(all.indexOf(theme()) + 1) % all.length]
  store('kashkol:reader', settings)
  style()
})
dark.addEventListener('change', style)
setInterval(remember, 1000)
addEventListener('pagehide', remember)

style()
show(current, target)
