// Where the reader opens a book, from the place saved in the browser. It stands
// apart from reader.ts, which it is joined to, so that a test can run it.

'use strict'

/** Where to open: a section of the book and a fraction of its height. */
interface Start {
  readonly index: number
  readonly at: number
}

/** The ends of the fraction of a section's height */
const SECTION_START = 0
const SECTION_END = 1

const isObject = (value: unknown): value is object => typeof value === 'object' && value !== null

/** A property of any value, undefined where it has none. */
function property(value: unknown, key: string): unknown {
  return isObject(value) ? Reflect.get(value, key) : undefined
}

/** As `Number(value)`, but never throws: a stored object may not convert. */
function toNumber(value: unknown): number {
  try { return Number(value) } catch { return Number.NaN }
}

/**
 * A saved section that the book still has is opened, its height brought into
 * the section. Else nothing says where the reader was: the start of the book.
 */
function openingPlace(spine: readonly { readonly name: string, readonly linear: boolean }[], saved: unknown): Start {
  const found = spine.findIndex(section => section.name === property(saved, 'name'))
  if (found >= 0) {
    const at = toNumber(property(saved, 'at')) || 0
    return { index: found, at: Math.min(SECTION_END, Math.max(SECTION_START, at)) }
  }
  return { index: Math.max(spine.findIndex(section => section.linear), 0), at: SECTION_START }
}
