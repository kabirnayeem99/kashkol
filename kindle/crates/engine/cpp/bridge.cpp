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

#include <stdexcept>
#include <strings.h>
#include <string>

extern const int gDOMVersionCurrent;

namespace {

const char FIELD = '\x1F';
const char END = '\x1E';

// Set when an exception was caught, all calls are under one lock
int32_t failed = 0;

// Counts the fonts added after the start
unsigned fonts_added = 0;

// The engine only looks for the fallback fonts again if their names change
lString8 fallback_names(lString8 names) {
    if (fonts_added % 2) names += "|";
    return names;
}

template <class T, class F> T guard(T fallback, F f) noexcept {
    try {
        return f();
    } catch (...) {
        failed = 1;
        return fallback;
    }
}

// The engine's own handler ends the program
void fatal(int, const char *text) { throw std::runtime_error(text ? text : "engine"); }

const int MIN_FONT = 8;
const int MAX_FONT = 400;

char *copy(const std::string &s) { return strdup(s.c_str()); }

std::string utf8(const lString32 &s) { return std::string(UnicodeToUtf8(s).c_str()); }

lString32 wide(const char *s) { return Utf8ToUnicode(lString8(s)); }

std::string field(const lString32 &s) {
    std::string ans = utf8(s);
    for (char &c : ans)
        if (c == FIELD || c == END) c = ' ';
    return ans;
}

bool visible(const ldomXPointer &p) {
    ldomNode *node = p.getNode();
    if (node && node->isText()) node = node->getParentNode();
    return node && node->getRendMethod() != erm_invisible;
}

// The book's language as the engine knows it, or the one to use without
lString32 main_language(const std::string &book, const lString32 &otherwise) {
    std::string tag;
    for (char c : book) {
        if (c == ',' || c == ';' || c == ' ') break;
        tag += c == '_' ? '-' : char(tolower(static_cast<unsigned char>(c)));
    }
    const std::string primary = tag.substr(0, tag.find('-'));
    if (primary == "en" || primary == "eng") return wide(tag.find("-gb") != std::string::npos ? "en-GB" : "en-US");
    if (primary == "ben") return wide("bn");
    if (primary == "urd") return wide("ur");
    if (primary.size() < 2 || primary.size() > 3 || primary == "und" || primary == "mul" || primary == "zxx")
        return otherwise;
    return wide(primary.c_str());
}

bool named_epub(const char *path) {
    const size_t n = strlen(path);
    return n >= 5 && !strcasecmp(path + n - 5, ".epub");
}

} // namespace

struct KkDoc {
    LVDocView view{-1, true};
    KkLook look{};
    lString8 font, fallback_fonts;
    lString32 language;
    unsigned fonts = fonts_added;

    static KkDoc *active;

    void activate() {
        if (active == this) return;
        active = this;
        fontMan->SetFallbackFontFaces(fallback_names(fallback_fonts));
        fontMan->SetAsPreferredFontWithBias(font, 1 + 128 * 5 + 256 * 5, true);
        TextLangMan::setMainLang(language);
        gRenderDPI = look.dpi;
        if (fonts == fonts_added) return;
        fonts = fonts_added;
        view.requestRender();
        view.Render();
    }

    ldomDocument *dom() { return view.getDocument(); }

    ldomXPointer find(const char *place) {
        ldomXPointer p = dom()->createXPointer(wide(place));
        if (p.isNull() || visible(p)) return p;
        ldomXPointerEx next(p);
        while (next.nextElement())
            if (visible(next)) return next;
        return p;
    }

    bool range(const char *start, const char *end, ldomXRange &ans) {
        ldomXPointer a = dom()->createXPointer(wide(start)), b = dom()->createXPointer(wide(end));
        if (a.isNull() || b.isNull()) return false;
        ans = ldomXRange(a, b);
        ans.sort();
        return true;
    }

    bool only_colors_differ(const KkLook &l) {
        return font == l.font && fallback_fonts == l.fallback_fonts && look.width == l.width &&
               look.height == l.height && look.margin_x == l.margin_x && look.margin_y == l.margin_y &&
               look.font_size == l.font_size && look.line_spacing == l.line_spacing &&
               look.space_width == l.space_width && look.min_space == l.min_space &&
               look.columns == l.columns && look.dpi == l.dpi && look.book_styles == l.book_styles &&
               look.book_fonts == l.book_fonts;
    }

    void set_colors(const KkLook &l) {
        view.setBackgroundColor(l.paper);
        view.setTextColor(l.ink);
        view.propsGetCurrent()->setColor(PROP_FONT_COLOR, KASHKOL_DEFAULT_INK);
        look.paper = l.paper;
        look.ink = l.ink;
        look.invert = l.invert;
    }

    void apply(const KkLook &l) {
        CRPropRef p = LVCreatePropsContainer();
        p->setString(PROP_FONT_FACE, lString32(l.font));
        p->setString(PROP_FALLBACK_FONT_FACES, lString32(fallback_names(lString8(l.fallback_fonts)).c_str()));
        p->setInt(PROP_FONT_KERNING, 3);  // HarfBuzz, needed for all but the simplest scripts
        p->setInt(PROP_FONT_HINTING, 2);  // automatic, KOReader's default
        p->setInt(PROP_FORMAT_SPACE_WIDTH_SCALE_PERCENT, l.space_width);
        p->setInt(PROP_FORMAT_MIN_SPACE_CONDENSING_PERCENT, l.min_space);
        p->setInt(PROP_FONT_ANTIALIASING, 2);
        p->setInt(PROP_FONT_FRACTIONAL_POSITIONING, 1);
        p->setInt(PROP_FALLBACK_FONT_SIZES_ADJUSTED, 1);
        p->setInt(PROP_RENDER_DPI, l.dpi);
        p->setInt(PROP_RENDER_SCALE_FONT_WITH_DPI, 0);
        p->setInt(PROP_INTERLINE_SPACE, l.line_spacing);
        p->setInt(PROP_EMBEDDED_STYLES, l.book_styles);
        p->setInt(PROP_EMBEDDED_FONTS, l.book_fonts);
        p->setInt(PROP_PAGES_TWO_VISIBLE_AS_ONE_PAGE_NUMBER, 1);
        p->setInt(PROP_MIN_FILE_SIZE_TO_CACHE, 65536);
        for (const char *where : {"zoomin.inline", "zoomin.block", "zoomout.inline", "zoomout.block"}) {
            std::string name = std::string("crengine.image.scaling.") + where;
            p->setInt((name + ".mode").c_str(), 0);
            p->setInt((name + ".scale").c_str(), 1);
        }
        view.propsApply(p);
        view.setMinFontSize(MIN_FONT);
        view.setMaxFontSize(MAX_FONT);
        view.setFontSize(l.font_size);
        view.setPageHeaderInfo(0);
        view.setPageMargins(lvRect(l.margin_x, l.margin_y, l.margin_x, l.margin_y));
        view.setVisiblePageCount(l.columns, false);
        set_colors(l);
        view.Resize(l.width, l.height);
        fontMan->SetAsPreferredFontWithBias(lString8(l.font), 1 + 128 * 5 + 256 * 5, true);
        look = l;
        font = lString8(l.font);
        fallback_fonts = lString8(l.fallback_fonts);
        look.font = look.fallback_fonts = nullptr;
    }

    bool to_page(lvRect &r) {
        lvPoint top = r.topLeft(), bottom = r.bottomRight();
        const bool has_top = view.docToWindowPoint(top);
        const bool has_bottom = view.docToWindowPoint(bottom, true);
        if (!has_top && !has_bottom) return false;
        if (!has_top) {
            top = r.topLeft();
            if (!view.docToWindowPoint(top, false, true)) return false;
        }
        if (!has_bottom) {
            bottom = r.bottomRight();
            if (!view.docToWindowPoint(bottom, true, true)) return false;
        }
        r = lvRect(top.x, top.y, bottom.x, bottom.y);
        return r.right > r.left && r.bottom > r.top;
    }

    ldomXPointerEx character(int x, int y) {
        ldomXPointerEx p(view.getNodeByPoint(lvPoint(x, y), false, true));
        return p;
    }

    bool before_middle(ldomXPointerEx &p, int x, int y) {
        lvRect box;
        int context = 0;
        if (!p.getRectEx(box, false, &context)) return true;
        lvPoint corner = box.topLeft();
        if (!view.docToWindowPoint(corner)) return true;
        if (y < corner.y) return true; // past the end of the line above
        const bool left = x < corner.x + box.width() / 2;
        return (context & RECT_CTX_IS_RTL) ? !left : left;
    }
};

KkDoc *KkDoc::active = nullptr;

void kk_init(const char *hyphenation_folder, float memory_factor) {
    guard(0, [&] {
        CRLog::setLogLevel(CRLog::LL_FATAL);
        crSetFatalErrorHandler(fatal);
        InitFontManager(lString8::empty_str);
        compressCachedData(false);
        setStorageMaxUncompressedSizeFactor(memory_factor);
        HyphMan::initDictionaries(hyphenation_folder ? wide(hyphenation_folder) : lString32::empty_str);
        // Without the pattern files the engine turns its guessing method on,
        // which breaks English words wrongly. No hyphenation is better
        TextLangMan::setHyphenationForceAlgorithmic(false);
        TextLangMan::setHyphenationSoftHyphensOnly(false);
        TextLangMan::setHyphenationEnabled(true);
        TextLangMan::setEmbeddedLangsEnabled(true);
        return 0;
    });
}

int32_t kk_cache(const char *folder, uint32_t max_bytes) {
    return guard(0, [&]() -> int32_t {
        ldomDocCache::close();
        return folder && max_bytes && ldomDocCache::init(wide(folder), max_bytes);
    });
}

int32_t kk_take_failure() {
    const int32_t ans = failed;
    failed = 0;
    if (ans) KkDoc::active = nullptr;
    return ans;
}

int32_t kk_add_font(const char *path) {
    return guard(0, [&]() -> int32_t { return fontMan->RegisterFont(lString8(path)); });
}

void kk_fonts_ready() {
    guard(0, [&] {
        fontMan->RegularizeRegisteredFontsWeights(false);
        return 0;
    });
}

char *kk_font_names() {
    return guard<char *>(nullptr, [&]() -> char * {
        lString32Collection names;
        fontMan->getFaceList(names);
        std::string ans;
        for (int i = 0; i < names.length(); i++) ans += field(names[i]) + END;
        return copy(ans);
    });
}

int32_t kk_add_font_later(const char *path) {
    return guard(0, [&]() -> int32_t {
        if (!fontMan->RegisterFont(lString8(path))) return 0;
        fontMan->RegularizeRegisteredFontsWeights(false);
        fonts_added++;
        KkDoc::active = nullptr;
        return 1;
    });
}

void kk_release_caches() {
    guard(0, [&] {
        KkDoc::active = nullptr;
        fontMan->gc();
        fontMan->clearGlyphCache();
        return 0;
    });
}

int32_t kk_latest_dom_version() { return gDOMVersionCurrent; }

void kk_free(char *text) { free(text); }

KkDoc *kk_open(const char *path, const char *css, int32_t dom_version, const char *language, const KkLook *look,
               int32_t *error) {
    KkDoc *doc = nullptr;
    *error = 1;
    try {
        doc = new KkDoc;
        doc->language = wide(language);
        KkDoc::active = doc;
        doc->view.setViewMode(DVM_PAGES, -1);
        CRPropRef p = LVCreatePropsContainer();
        p->setInt(PROP_REQUESTED_DOM_VERSION, dom_version);
        int flags = BLOCK_RENDERING_FULL_FEATURED;
        // As in KOReader: these put more elements around text, which breaks places
        // from before they were made independent of that
        if (dom_version < DOM_VERSION_WITH_NORMALIZED_XPOINTERS)
            flags &= ~(BLOCK_RENDERING_BOX_INLINE_BLOCKS | BLOCK_RENDERING_COMPLETE_INCOMPLETE_TABLES);
        p->setInt(PROP_RENDER_BLOCK_RENDERING_FLAGS, flags);
        p->setString(PROP_TEXTLANG_MAIN_LANG, doc->language);
        p->setInt(PROP_TEXTLANG_EMBEDDED_LANGS_ENABLED, 1);
        p->setInt(PROP_TEXTLANG_HYPHENATION_ENABLED, 1);
        doc->view.propsApply(p);
        doc->view.setStyleSheet(lString8(css), false);
        doc->apply(*look);
        if (doc->view.LoadDocument(path, false) && doc->dom()) {
            if (doc->view.getDocProps()->getStringDef("doc.kashkol.protected", "") == "1") {
                *error = 2;
            } else if (!named_epub(path) || doc->view.getDocFormat() == doc_format_epub) {
                // A damaged EPUB is not shown as plain text
                doc->language = main_language(utf8(doc->view.getDocProps()->getStringDef(DOC_PROP_LANGUAGE, "")),
                                              doc->language);
                CRPropRef lang = LVCreatePropsContainer();
                lang->setString(PROP_TEXTLANG_MAIN_LANG, doc->language);
                doc->view.propsApply(lang);
                doc->view.Render();
                *error = 0;
                return doc;
            }
        }
        KkDoc::active = nullptr;
        delete doc;
    } catch (...) {
        *error = 3;
        KkDoc::active = nullptr;
        // Frees what was made of it. The engine does not throw from destructors
        // on the way here, as nothing was written to a cache yet
        delete doc;
    }
    return nullptr;
}

void kk_close(KkDoc *doc) {
    guard(0, [&]() -> int {
        doc->activate();
        doc->view.updateCache();
        doc->view.close();
        KkDoc::active = nullptr;
        delete doc;
        return 0;
    });
}

void kk_set_look(KkDoc *doc, const KkLook *look) {
    guard(0, [&]() -> int {
        doc->activate();
        if (doc->only_colors_differ(*look)) {
            doc->set_colors(*look);
            return 0;
        }
        doc->apply(*look);
        doc->view.Render();
        return 0;
    });
}

int32_t kk_page_count(KkDoc *doc) {
    return guard<int32_t>(0, [&]() -> int32_t {
        doc->activate();
        return doc->view.getPageCount();
    });
}

int32_t kk_page(KkDoc *doc) {
    return guard<int32_t>(0, [&]() -> int32_t {
        return doc->view.getCurPage();
    });
}

void kk_go_to_page(KkDoc *doc, int32_t page) {
    guard(0, [&]() -> int {
        doc->activate();
        doc->view.goToPage(page, false, true, false);
        return 0;
    });
}

char *kk_place(KkDoc *doc) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        return copy(utf8(doc->view.getBookmark().toString()));
    });
}

int32_t kk_page_of_place(KkDoc *doc, const char *place) {
    return guard<int32_t>(-1, [&]() -> int32_t {
        doc->activate();
        ldomXPointer p = doc->find(place);
        return p.isNull() ? -1 : doc->view.getBookmarkPage(p);
    });
}

char *kk_property(KkDoc *doc, const char *name) {
    return guard<char *>(nullptr, [&]() -> char * {
        return copy(utf8(doc->view.getDocProps()->getStringDef(name, "")));
    });
}

static void add_contents(LVTocItem *parent, std::string &ans) {
    for (int i = 0; i < parent->getChildCount(); i++) {
        LVTocItem *item = parent->getChild(i);
        ans += std::to_string(item->getLevel()) + FIELD + std::to_string(item->getPage()) + FIELD +
               field(item->getName()) + FIELD + field(item->getPath()) + END;
        add_contents(item, ans);
    }
}

char *kk_contents(KkDoc *doc) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        std::string ans;
        if (LVTocItem *root = doc->view.getToc()) add_contents(root, ans);
        return copy(ans);
    });
}

char *kk_page_text(KkDoc *doc) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        return copy(utf8(doc->view.getPageText(false)));
    });
}

void kk_draw(KkDoc *doc, uint8_t *pixels, int32_t dither) {
    guard(0, [&]() -> int {
        doc->activate();
        const int width = doc->look.width, height = doc->look.height;
        LVGrayDrawBuf buf(width, height, 8, pixels);
        buf.setSmoothScalingImages(true);
        buf.setDitherImages(dither);
        // All is inverted at the end, so that pictures are inverted twice
        buf.setInvertImages(doc->look.invert);
        doc->view.Draw(buf, false);
        if (!doc->look.invert) return 0;
        for (size_t i = 0, n = size_t(width) * height; i < n; i++) pixels[i] ^= 0xFF;
        return 0;
    });
}

char *kk_select(KkDoc *doc, int32_t x0, int32_t y0, int32_t x1, int32_t y1, int32_t whole_words) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        ldomXPointerEx a = doc->character(x0, y0), b = doc->character(x1, y1);
        if (a.isNull() || b.isNull()) return nullptr;
        const bool one_word = x0 == x1 && y0 == y1;
        if (one_word) {
            if (!a.isVisibleWordChar()) return nullptr;
            whole_words = 1;
        } else {
            if (!doc->before_middle(a, x0, y0) && a.getChar() != 0) a.setOffset(a.getOffset() + 1);
            if (!doc->before_middle(b, x1, y1) && b.getChar() != 0) b.setOffset(b.getOffset() + 1);
        }
        ldomXRange r(a, b);
        r.sort();
        if (whole_words) {
            ldomXPointerEx &start = r.getStart(), &end = r.getEnd();
            if (start.isVisibleWordChar() && !start.isVisibleWordStart()) start.prevVisibleWordStart(true);
            if (one_word || (end.isVisibleWordChar() && !end.isVisibleWordStart())) end.nextVisibleWordEnd(true);
        }
        if (r.isNull()) return nullptr;
        return copy(field(r.getStart().toString()) + FIELD + field(r.getEnd().toString()) + FIELD +
                    field(r.getRangeText('\n')) + END);
    });
}

char *kk_text(KkDoc *doc, const char *start, const char *end) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        ldomXRange r;
        return doc->range(start, end, r) ? copy(utf8(r.getRangeText('\n'))) : nullptr;
    });
}

int32_t kk_boxes(KkDoc *doc, const char *start, const char *end, KkRect *boxes, int32_t max) {
    return guard<int32_t>(0, [&]() -> int32_t {
        doc->activate();
        ldomXRange r;
        if (!doc->range(start, end, r)) return 0;
        LVArray<lvRect> lines;
        r.getSegmentRects(lines);
        int count = 0;
        for (int i = 0; i < lines.length(); i++) {
            lvRect box = lines[i];
            if (!doc->to_page(box)) continue;
            if (count < max) boxes[count] = {box.left, box.top, box.right, box.bottom};
            count++;
        }
        return count;
    });
}

char *kk_link_at(KkDoc *doc, int32_t x, int32_t y) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        ldomXPointer p = doc->view.getNodeByPoint(lvPoint(x, y), true);
        if (p.isNull()) return nullptr;
        lString32 link = p.getHRef();
        return link.empty() ? nullptr : copy(utf8(link));
    });
}

int32_t kk_page_of_link(KkDoc *doc, const char *link) {
    return guard<int32_t>(-1, [&]() -> int32_t {
        doc->activate();
        if (link[0] != '#' || !link[1]) return -1;
        ldomDocument *dom = doc->dom();
        const lString32 name = wide(link + 1);
        ldomNode *to = dom->getNodeById(dom->getAttrValueIndex(name.c_str()));
        if (!to) // it may be %-encoded
            to = dom->getNodeById(dom->getAttrValueIndex(DecodeHTMLUrlString(name).c_str()));
        if (!to) return -1;
        ldomXPointer place(to, 0);
        return doc->view.getBookmarkPage(place);
    });
}

char *kk_search(KkDoc *doc, const char *text, int32_t max) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        std::string ans;
        ldomXRangeList found;
        if (!*text || !doc->dom()->findText(wide(text), true, false, -1, -1, found, max, -1)) return copy(ans);
        const int CONTEXT_WORDS = 6;
        for (int i = 0; i < found.length(); i++) {
            ldomXPointerEx start = found[i]->getStart(), end = found[i]->getEnd();
            ldomXPointerEx before = start, after = end;
            for (int n = 0; n < CONTEXT_WORDS && before.prevVisibleWordStart(true); n++) {}
            for (int n = 0; n < CONTEXT_WORDS && after.nextVisibleWordEnd(true); n++) {}
            ans += std::to_string(doc->view.getBookmarkPage(start)) + FIELD + field(start.toString()) + FIELD +
                   field(end.toString()) + FIELD + field(ldomXRange(before, start).getRangeText(' ')) + FIELD +
                   field(found[i]->getRangeText(' ')) + FIELD + field(ldomXRange(end, after).getRangeText(' ')) + END;
        }
        return copy(ans);
    });
}
