// Whether a link is to a footnote, and the footnote's text. The rules are those
// of KOReader's isLinkToFootnote (koreader-base, cre.cpp, AGPL v3), with the
// flags its reader sets when it is not asked to show more links as notes.
// Two differences: Bangla and Arabic digits count as digits, and the text is
// given unformatted.
#pragma once

#include "cssdef.h"
#include "fb2def.h"
#include "lvdocview.h"
#include "lvstyles.h"
#include "lvtinydom.h"

#include <cstring>
#include <initializer_list>

namespace footnote {

const int MAX_TEXT = 10000;

inline bool one_of(lString32 value, std::initializer_list<const char *> names) {
    value.lowercase();
    lString32Collection words;
    words.parse(value, ' ', true);
    for (int i = 0; i < words.length(); i++)
        for (const char *name : names)
            if (words[i] == lString32(name)) return true;
    return false;
}

inline lString32 type_of(ldomNode *node) {
    lString32 type = node->getAttributeValue("epub", "type");
    return type.empty() ? node->getAttributeValue("type") : type;
}

inline bool heading(lUInt16 id) { return id >= el_h1 && id <= el_h6; }

inline bool space_only(const lString32 &text) { return text.empty() || (text.length() == 1 && text[0] == ' '); }

inline bool raised_tag(ldomNode *node) { return node->getNodeId() == el_sup || node->getNodeId() == el_sub; }

// The link's words are all set above or below the line
inline bool raised(ldomXPointer from) {
    const ldomXPointerEx start(from);
    ldomNode *source = from.getNode();
    ldomXPointerEx last = start;
    last.lastInnerTextNode(true);
    ldomXPointerEx at = start;
    ldomNode *block = start.getFinalNode();
    bool seen = false, all = true;
    while (at.nextText() && at.compare(last) <= 0) {
        if (space_only(at.getText())) continue;
        seen = true;
        bool shifted = false;
        for (ldomNode *p = at.getNode()->getParentNode(); p && !p->isNull(); p = p->getParentNode()) {
            const css_length_t align = p->getStyle()->vertical_align;
            if (align.type == css_val_unspecified) {
                const css_vertical_align_t va = css_vertical_align_t(align.value);
                shifted = va != css_va_inherit && va != css_va_baseline;
            } else {
                shifted = align.value != 0;
            }
            if (shifted || p == block) break;
        }
        if (!shifted) {
            all = false;
            break;
        }
    }
    if (seen && all) return true;
    ldomNode *above = source->getParentNode();
    for (int i = 0; i < 2 && above && !above->isNull(); i++, above = above->getParentNode())
        if (raised_tag(above)) return true;
    bool only = false;
    for (int i = 0; i < source->getChildCount(); i++) {
        ldomNode *child = source->getChildNode(i);
        if (child->isText()) {
            if (space_only(child->getText())) continue;
            return false;
        }
        if (!raised_tag(child)) return false;
        only = true;
    }
    return only;
}

// The link reads as a note's number or letter
inline bool numbered(const lString32 &text) {
    int digits = 0, letters = 0, others = 0, romans = 0;
    for (int i = 0; i < text.length(); i++) {
        const lChar32 c = text[i];
        if (lStr_isWordSeparator(c)) continue;
        const bool eastern = (c >= 0x0660 && c <= 0x0669) || (c >= 0x06F0 && c <= 0x06F9) ||
                             (c >= 0x09E6 && c <= 0x09EF);
        const int props = lGetCharProps(c);
        if (eastern || (props & CH_PROP_DIGIT)) digits++;
        else if (props & CH_PROP_ALPHA) {
            letters++;
            if (c < 128 && strchr("ivxlcdmIVXLCDM", char(c))) romans++;
        } else others++;
    }
    if (others) return false;
    if (digits >= 1 && digits <= 3 && !letters) return true;
    if (letters >= 1 && letters <= 2 && digits <= 2) return true;
    return romans >= 1 && romans <= 10 && romans == letters && !digits;
}

// What the link says, an image standing for a letter
inline lString32 shown(ldomXPointer from) {
    lString32 text = from.getNode()->getText();
    if (text.empty()) text = ldomXRange(from.getNode(), true).getRangeText('\n', 'Z');
    return text;
}

// 1 a note's mark, 0 certainly not, -1 cannot tell
inline int said(ldomXPointer from) {
    ldomNode *source = from.getNode();
    const css_style_ref_t style = source->getStyle();
    if (STYLE_HAS_CR_HINT(style, NOTEREF)) return 1;
    if (STYLE_HAS_CR_HINT(style, NOTEREF_IGNORE)) return 0;
    const lString32 type = type_of(source), role = source->getAttributeValue("role");
    if (one_of(type, {"noteref"}) || one_of(role, {"doc-noteref"})) return 1;
    if (one_of(type, {"link"}) || one_of(role, {"doc-link"})) return 0;
    return -1;
}

// The mark alone looks like a note's, for when what it names is not there
inline bool from_note_mark(ldomNode *source) {
    ldomXPointer from(source, 0);
    const int told = said(from);
    if (told >= 0) return told == 1;
    ldomNode *block = ldomXPointerEx(from).getFinalNode();
    const lString32 text = shown(from);
    if (text.empty() || (block && !block->isNull() && text == block->getText())) return false;
    return raised(from) || numbered(source->getText());
}

inline bool in_contents(LVTocItem *item, const lString32 &path) {
    for (int i = 0; i < item->getChildCount(); i++) {
        LVTocItem *child = item->getChild(i);
        if (child->getPath() == path || in_contents(child, path)) return true;
    }
    return false;
}

// The paragraphs after the named one that are still the same note
inline ldomXRange extended(ldomXPointerEx target) {
    ldomXPointerEx start, at;
    ldomNode *first = target.getFinalNode();
    bool more = true;
    if (first && !first->isNull()) {
        start = ldomXPointerEx(first, 0);
        at = start;
        more = at.nextOuterElement();
    } else {
        at = target;
        ldomXPointerEx end = at;
        while (end.lastChild()) {
        }
        // A block with blocks of text in it holds the whole note
        while (at.nextElement() && at.compare(end) <= 0)
            if (at.isFinalNode()) return ldomXRange();
        start = target;
        at = target;
        more = false;
        if (at.nextOuterElement()) {
            do {
                if (at.isFinalNode()) {
                    more = at.nextOuterElement();
                    break;
                }
            } while (at.nextElement());
        }
    }
    if (!more) return ldomXRange();
    ldomNode *good = nullptr, *current = nullptr;
    ldomXPointerEx not_after;
    while (true) {
        ldomNode *block = at.getFinalNode();
        if (block != current) {
            if (current && !current->isNull()) good = current;
            current = block;
        }
        ldomNode *node = at.getNode();
        const lUInt16 id = node->getNodeId();
        if (id == el_body || id == el_DocFragment || heading(id)) break;
        const css_style_ref_t style = node->getStyle();
        const css_page_break_t before = style->page_break_before, after = style->page_break_after;
        if (before == css_pb_always || before == css_pb_left || before == css_pb_right) break;
        if (after == css_pb_always || after == css_pb_left || after == css_pb_right) {
            ldomXPointerEx next = at;
            if (next.nextOuterElement()) not_after = next;
        }
        // The next anchor is the next note
        if (!node->getAttributeValue("id").empty()) break;
        if (id == el_a && !node->getAttributeValue("name").empty()) break;
        if (!at.nextElement()) break;
        if (!not_after.isNull() && at.compare(not_after) >= 0) {
            if (current && !current->isNull()) good = current;
            break;
        }
    }
    if (!good || good->isNull()) return ldomXRange();
    ldomXPointerEx end(good, 0);
    end.lastInnerNode(true);
    return ldomXRange(start, end);
}

// The text of a range or, without one, of the target's own block
inline lString32 text_of(ldomXRange &range, ldomNode *to) {
    if (!range.isNull()) return range.getRangeText('\n');
    ldomNode *block = ldomXPointerEx(to, 0).getFinalNode();
    return ldomXRange(block && !block->isNull() ? block : to, true).getRangeText('\n');
}

inline bool given(ldomXRange range, ldomNode *to, lString32 &text) {
    text = text_of(range, to);
    lString32 bare = text;
    bare.trim();
    return !bare.empty() && text.length() <= MAX_TEXT;
}

inline bool detect(LVDocView &view, ldomXPointer from, ldomNode *to, const lString32 &href, lString32 &text) {
    const int told = said(from);
    const css_style_ref_t style = to->getStyle();
    if (told == 0) return false;
    if (told == 1 && !STYLE_HAS_CR_HINT(style, FOOTNOTE_IGNORE)) return given(ldomXRange(), to, text);
    if (STYLE_HAS_CR_HINT(style, FOOTNOTE)) return given(ldomXRange(), to, text);
    if (STYLE_HAS_CR_HINT(style, FOOTNOTE_IGNORE)) return false;
    if (one_of(type_of(to), {"note", "footnote", "rearnote", "endnote"}) ||
        one_of(to->getAttributeValue("role"), {"doc-note", "doc-footnote", "doc-rearnote", "doc-endnote"}))
        return given(ldomXRange(), to, text);
    // FB2's own notes
    if (to->getNodeId() == el_section) {
        for (ldomNode *n = to->getParentNode(); n && !n->isNull(); n = n->getParentNode()) {
            if (n->getNodeId() != el_body) continue;
            if (one_of(n->getAttributeValue("name"), {"notes", "comments"})) return given(ldomXRange(), to, text);
            break;
        }
    }
    // An anchor in a file, not a file; after the link; not a chapter
    if (href.pos("_ ") < 0) return false;
    const ldomXPointerEx source(from), target(to, 0);
    if (source.compare(target) > 0) return false;
    if (in_contents(view.getToc(), ldomXPointer(to, 0).toString())) return false;

    ldomNode *block = source.getFinalNode();
    const lString32 words = shown(from);
    if (words.empty() || (block && !block->isNull() && words == block->getText())) return false;
    if (!raised(from) && !numbered(from.getNode()->getText())) return false;

    for (ldomNode *n = to; n && !n->isNull(); n = n->getParentNode())
        if (heading(n->getNodeId())) return false;
    ldomXPointerEx at = target, end = target;
    end.lastInnerNode();
    while (!at.isNull() && at.compare(end) <= 0) {
        if (heading(at.getNode()->getNodeId())) return false;
        if (!at.nextElement()) break;
    }
    return given(extended(target), to, text);
}

} // namespace footnote
