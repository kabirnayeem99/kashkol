// Made from scripts/reader.ts. Do not edit: change that file and run ./check.sh --format
// Shows one section of the book at a time. The frame runs no scripts, all is
// done from out here. Safari calls no listeners added inside such a frame, so
// nothing important depends on them.
'use strict';
const APPEARANCE_KEY = 'kashkol:reader';
/** Of the style element put into each section */
const STYLE_ID = 'kashkol-style';
/** Text sizes, in percent */
const DEFAULT_SIZE = 100;
const MIN_SIZE = 60;
const MAX_SIZE = 240;
const SIZE_STEP = 10;
const PERCENT = 100;
/** Indent of a line of the contents, in pixels */
const CONTENTS_INDENT = 14;
const INDENT_PER_DEPTH = 18;
const REMEMBER_EVERY_MS = 1000;
const FORWARD = 1;
const BACKWARD = -1;
/** What `indexOf` and `step` give when there is none */
const NOT_FOUND = -1;
const COLOURS = {
    light: ['#fff', '#1c1b19', '#8a4b14'],
    sepia: ['#f6ecd9', '#43341f', '#8a4b14'],
    dark: ['#141311', '#cfcbc3', '#e0a262'],
};
const isObject = (value) => typeof value === 'object' && value !== null;
const isList = (value) => Array.isArray(value);
const isTheme = (value) => value === 'light' || value === 'sepia' || value === 'dark';
/** A property of any value, undefined where it has none. */
function property(value, key) {
    return isObject(value) ? Reflect.get(value, key) : undefined;
}
/** As `Number(value)`, but never throws: a stored object may not convert. */
function toNumber(value) {
    try {
        return Number(value);
    }
    catch {
        return Number.NaN;
    }
}
/**
 * `size + by` as JavaScript adds a stored value of any kind: text, lists and
 * objects are joined as text, not added.
 */
function added(size, by) {
    try {
        return typeof size === 'string' || isObject(size) ? Number(String(size) + by) : Number(size) + by;
    }
    catch {
        return Number.NaN;
    }
}
function readSection(value) {
    if (!isList(value))
        return null;
    const [name, linear] = value;
    return typeof name === 'string' && typeof linear === 'boolean' ? { name, linear } : null;
}
function readContentsEntry(value) {
    if (!isList(value))
        return null;
    const [title, name, anchor, depth] = value;
    if (typeof title !== 'string' || typeof name !== 'string' || typeof depth !== 'number')
        return null;
    return typeof anchor === 'string' || anchor === null ? { title, name, anchor, depth } : null;
}
/** All items of a list, or null if it is none or one of them is wrong. */
function readAll(value, read) {
    if (!isList(value))
        return null;
    const all = [];
    for (const item of value) {
        const one = read(item);
        if (one === null)
            return null;
        all.push(one);
    }
    return all;
}
function readBookInfo(value) {
    const base = property(value, 'base');
    const key = property(value, 'key');
    const rtl = property(value, 'rtl');
    const rtlText = property(value, 'rtlText');
    const spine = readAll(property(value, 'spine'), readSection);
    const toc = readAll(property(value, 'toc'), readContentsEntry);
    if (typeof base !== 'string' || typeof key !== 'string')
        return null;
    if (typeof rtl !== 'boolean' || typeof rtlText !== 'boolean' || !spine || !toc)
        return null;
    return { base, key, rtl, rtlText, spine, toc };
}
/** The element, which must be of this kind. */
function required(found, kind) {
    if (found instanceof kind)
        return found;
    throw new Error(`the reader's page has no such ${kind.name}`);
}
function element(id, kind) {
    return required(document.getElementById(id), kind);
}
function pageInfo() {
    const data = JSON.parse(element('info', HTMLScriptElement).textContent ?? '');
    const read = readBookInfo(data);
    if (!read)
        throw new Error('the book information is not as expected');
    return read;
}
/** What is stored under a key, null where there is nothing readable. */
function load(key) {
    try {
        const value = JSON.parse(localStorage.getItem(key) ?? 'null');
        return value;
    }
    catch {
        return null;
    }
}
function store(key, value) {
    try {
        localStorage.setItem(key, JSON.stringify(value));
    }
    catch { /* private browsing */ }
}
const info = pageInfo();
const frame = element('page', HTMLIFrameElement);
const toc = element('toc', HTMLElement);
const where = element('where', HTMLSpanElement);
const previousButton = element('previous', HTMLButtonElement);
const nextButton = element('next', HTMLButtonElement);
const contentsButton = element('contents', HTMLButtonElement);
const names = info.spine.map(section => section.name);
const indexOfName = (name) => typeof name === 'string' ? names.indexOf(name) : NOT_FOUND;
const nameAt = (index) => names[index] ?? '';
const appearance = Object.assign({ size: DEFAULT_SIZE, theme: null }, load(APPEARANCE_KEY));
const saved = load(info.key);
let current = saved ? Math.max(indexOfName(property(saved, 'name')), 0) : info.spine.findIndex(section => section.linear);
if (current < 0)
    current = 0;
let target = saved ? { at: toNumber(property(saved, 'at') || 0) } : {};
let ready = false;
const address = (name, html) => info.base + name.split('/').map(encodeURIComponent).join('/') + (html ? '?as=html' : '');
const inner = () => frame.contentDocument;
function scroller() {
    const doc = inner();
    return doc && (doc.scrollingElement || doc.documentElement);
}
/** How far down the section is scrolled, from 0 to 1. */
function fraction() {
    const s = scroller();
    const room = s ? s.scrollHeight - s.clientHeight : 0;
    return s && room > 0 ? s.scrollTop / room : 0;
}
function remember() {
    if (ready)
        store(info.key, { name: nameAt(current), at: fraction() });
}
function scrollToTarget() {
    const doc = inner();
    const s = scroller();
    if (!doc || !s)
        return;
    const anchor = target.anchor && (doc.getElementById(target.anchor) || doc.getElementsByName(target.anchor)[0]);
    if (anchor)
        anchor.scrollIntoView();
    else
        s.scrollTop = (target.at || 0) * (s.scrollHeight - s.clientHeight);
}
function show(index, to = {}, html = false) {
    remember();
    ready = false;
    current = index;
    target = to;
    frame.style.visibility = 'hidden';
    // replace, so that the back button leaves the book
    frame.contentWindow?.location.replace(address(nameAt(index), html));
    update();
}
/** The next section in this direction that is turned to. */
function step(by) {
    for (let i = current + by; i >= 0 && i < names.length; i += by) {
        if (info.spine[i]?.linear)
            return i;
    }
    return NOT_FOUND;
}
function turn(by) {
    const index = step(by);
    if (index >= 0)
        show(index);
}
/** Shows the place in the bars and marks it in the contents. */
function update() {
    const linear = info.spine.filter(section => section.linear).length;
    const before = info.spine.slice(0, current + 1).filter(section => section.linear).length;
    where.textContent = `${before} / ${linear}`;
    previousButton.disabled = step(BACKWARD) < 0;
    nextButton.disabled = step(FORWARD) < 0;
    let here = null;
    for (const button of toc.children) {
        if (!(button instanceof HTMLButtonElement))
            continue;
        button.removeAttribute('aria-current');
        const index = indexOfName(button.dataset['name']);
        if (index >= 0 && index <= current && (!here || index > indexOfName(here.dataset['name'])))
            here = button;
    }
    here?.setAttribute('aria-current', 'true');
}
const dark = matchMedia('(prefers-color-scheme: dark)');
/** The chosen theme, or else the system's. */
function theme() {
    if (isTheme(appearance.theme))
        return appearance.theme;
    return dark.matches ? 'dark' : 'light';
}
function nextTheme(now) {
    switch (now) {
        case 'light': return 'sepia';
        case 'sepia': return 'dark';
        case 'dark': return 'light';
    }
}
/** Applies the appearance to this page and to the section in the frame. */
function style() {
    document.body.dataset['theme'] = theme();
    const doc = inner();
    if (!doc?.documentElement || !doc.body)
        return;
    let sheet = doc.getElementById(STYLE_ID);
    if (!sheet) {
        sheet = doc.createElementNS('http://www.w3.org/1999/xhtml', 'style');
        sheet.id = STYLE_ID;
        (doc.head || doc.documentElement).appendChild(sheet);
    }
    const [back, ink, link] = COLOURS[theme()];
    // Books set their own colours, which would leave dark text on a dark page
    const forced = theme() === 'light' ? '' : `body * { color: inherit !important; background-color: transparent !important; }
    a[href], a[href] * { color: ${link} !important; }`;
    sheet.textContent = `
    html { background: ${back} !important; color: ${ink}; height: auto !important; }
    body { zoom: ${toNumber(appearance.size) / PERCENT}; background: transparent !important; max-width: 38em; margin: 0 auto !important; padding: 16px 18px 48px !important;
           height: auto !important; overflow-wrap: break-word; color: ${ink}; line-height: 1.6; }
    img, svg, video { max-width: 100% !important; height: auto; }
    img, svg { max-height: 90vh; object-fit: contain; }
    ${forced}`;
}
/** A section has arrived in the frame. */
function loaded() {
    const doc = inner();
    const arrived = frame.contentWindow?.location;
    if (!doc || !arrived || arrived.href === 'about:blank')
        return;
    const path = arrived.pathname;
    if (!path.startsWith(info.base))
        return;
    const name = decodeURIComponent(path.slice(info.base.length));
    const index = names.indexOf(name);
    // A link inside the book may have led here
    if (index >= 0 && index !== current) {
        current = index;
        target = {};
    }
    const fragment = arrived.hash.slice(1);
    if (fragment)
        target = { anchor: decodeURIComponent(fragment) };
    if (doc.getElementsByTagName('parsererror').length && !arrived.search) {
        show(current, target, true);
        return;
    }
    style();
    if (info.rtlText && doc.body && !doc.documentElement.getAttribute('dir') && !doc.body.getAttribute('dir')) {
        doc.body.setAttribute('dir', 'rtl');
    }
    scrollToTarget();
    frame.style.visibility = '';
    ready = true;
    update();
    try {
        doc.addEventListener('keydown', keys);
    }
    catch { /* see above */ }
}
function keys(event) {
    if (event.metaKey || event.ctrlKey || event.altKey)
        return;
    const forward = info.rtl ? 'ArrowLeft' : 'ArrowRight';
    const back = info.rtl ? 'ArrowRight' : 'ArrowLeft';
    if (event.key === forward && step(FORWARD) >= 0)
        turn(FORWARD);
    else if (event.key === back && step(BACKWARD) >= 0)
        turn(BACKWARD);
    else if (event.key === 'Escape')
        contents(false);
}
/** Opens or closes the contents. */
function contents(open) {
    toc.hidden = !open;
    contentsButton.setAttribute('aria-expanded', String(open));
    if (open)
        toc.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' });
}
// A book without contents lists its sections
const entries = info.toc.length
    ? info.toc
    : names.map((name, i) => ({ title: `Part ${i + 1}`, name, anchor: null, depth: 0 }));
for (const { title, name, anchor, depth } of entries) {
    const button = document.createElement('button');
    button.textContent = title;
    button.dir = 'auto';
    button.dataset['name'] = name;
    button.style.paddingInlineStart = `${CONTENTS_INDENT + depth * INDENT_PER_DEPTH}px`;
    button.addEventListener('click', () => {
        contents(false);
        const index = names.indexOf(name);
        if (index < 0)
            return;
        if (index === current && ready) {
            target = { anchor, at: 0 };
            scrollToTarget();
        }
        else
            show(index, { anchor });
    });
    toc.appendChild(button);
}
if (info.rtl) {
    required(document.querySelector('footer'), HTMLElement).dir = 'rtl';
    toc.dir = 'rtl';
}
frame.addEventListener('load', loaded);
previousButton.addEventListener('click', () => turn(BACKWARD));
nextButton.addEventListener('click', () => turn(FORWARD));
contentsButton.addEventListener('click', () => contents(toc.hidden));
document.addEventListener('keydown', keys);
/** Changes the text size, staying at the same fraction of the section. */
function resize(by) {
    const at = fraction();
    appearance.size = Math.min(MAX_SIZE, Math.max(MIN_SIZE, added(appearance.size, by)));
    store(APPEARANCE_KEY, appearance);
    style();
    target = { at };
    scrollToTarget();
}
element('smaller', HTMLButtonElement).addEventListener('click', () => resize(-SIZE_STEP));
element('bigger', HTMLButtonElement).addEventListener('click', () => resize(SIZE_STEP));
element('theme', HTMLButtonElement).addEventListener('click', () => {
    appearance.theme = nextTheme(theme());
    store(APPEARANCE_KEY, appearance);
    style();
});
dark.addEventListener('change', style);
setInterval(remember, REMEMBER_EVERY_MS);
addEventListener('pagehide', remember);
style();
show(current, target);
