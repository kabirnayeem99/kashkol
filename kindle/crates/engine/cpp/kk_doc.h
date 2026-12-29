// What the files of the bridge share: the document and the handling of text.
// Private to them; bridge.h is the interface.
#pragma once
#include "bridge.h"

#include "crengine.h"
#include "hyphman.h"
#include "lvdocview.h"
#include "lvdocviewprops.h"
#include "lvfntman.h"
#include "lvmemman.h"
#include "lvrend.h"
#include "lvtinydom.h"
#include "textlang.h"
#include "fb2def.h"

#include <string.h>
#include <string>

namespace bridge {

const char FIELD = '\x1F';
const char END = '\x1E';

// Set when an exception was caught, all calls are under one lock
extern int32_t failed;

// Counts the fonts added after the start
extern unsigned fonts_added;

// The engine only looks for the fallback fonts again if their names change
inline lString8 fallback_names(lString8 names) {
    if (fonts_added % 2) names += "|";
    return names;
}

template <class T, class F> inline T guard(T fallback, F f) noexcept {
    try {
        return f();
    } catch (...) {
        failed = 1;
        return fallback;
    }
}

inline char *copy(const std::string &s) { return strdup(s.c_str()); }

inline std::string utf8(const lString32 &s) { return std::string(UnicodeToUtf8(s).c_str()); }

inline lString32 wide(const char *s) { return Utf8ToUnicode(lString8(s)); }

inline std::string field(const lString32 &s) {
    std::string ans = utf8(s);
    for (char &c : ans)
        if (c == FIELD || c == END) c = ' ';
    return ans;
}

} // namespace bridge

struct KkDoc {
    LVDocView view{-1, true};
    KkLook look{};
    lString8 font, fallback_fonts;
    lString32 language;
    std::string css, applied_css;
    unsigned fonts = bridge::fonts_added;

    static KkDoc *active;

    void activate();
    ldomDocument *dom() { return view.getDocument(); }
    ldomXPointer find(const char *place);
    bool partial() { return dom()->isPartialRerenderingEnabled(); }
    // Back to the whole book laid out in one go
    void whole();
    void paint(uint8_t *pixels, int32_t dither);
    // Goes to the page of a place. Drawing may lay out its chapter, which moves
    // pages, and then finds the page again by the place
    bool show(const char *place, uint8_t *pixels, int32_t dither);
    // The element a link in the book names, or none
    ldomNode *target(const char *link);
    bool range(const char *start, const char *end, ldomXRange &ans);
    bool only_colors_differ(const KkLook &l);
    // What only changes how a page is drawn, not where its lines break
    void set_drawing(const KkLook &l);
    void set_colors(const KkLook &l);
    void apply(const KkLook &l);
    bool to_page(lvRect &r);
    ldomXPointerEx character(int x, int y);
    bool before_middle(ldomXPointerEx &p, int x, int y);
};
