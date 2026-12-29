#include "bridge.h"

#include "crengine.h"
#include "hyphman.h"
#include "lvdocview.h"
#include "lvdocviewprops.h"
#include "lvfntman.h"
#include "lvrend.h"
#include "lvtinydom.h"
#include "textlang.h"

#include <string>

extern const int gDOMVersionCurrent;

namespace {

const char FIELD = '\x1F';
const char END = '\x1E';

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

} // namespace

struct KkDoc {
    LVDocView view{-1, true};
    KkAppearance appearance{};
    lString8 font, fallback_fonts;
    lString32 language;

    static KkDoc *active;

    void activate() {
        if (active == this) return;
        active = this;
        fontMan->SetFallbackFontFaces(fallback_fonts);
        fontMan->SetAsPreferredFontWithBias(font, 1 + 128 * 5 + 256 * 5, true);
        TextLangMan::setMainLang(language);
        gRenderDPI = appearance.dpi;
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

    bool only_colors_differ(const KkAppearance &wanted) {
        return font == wanted.font && fallback_fonts == wanted.fallback_fonts && appearance.width == wanted.width &&
               appearance.height == wanted.height && appearance.margin_x == wanted.margin_x && appearance.margin_y == wanted.margin_y &&
               appearance.font_size == wanted.font_size && appearance.line_spacing == wanted.line_spacing &&
               appearance.columns == wanted.columns && appearance.dpi == wanted.dpi && appearance.book_styles == wanted.book_styles &&
               appearance.book_fonts == wanted.book_fonts;
    }

    void set_colors(const KkAppearance &wanted) {
        view.setBackgroundColor(wanted.paper);
        view.setTextColor(wanted.ink);
        view.propsGetCurrent()->setColor(PROP_FONT_COLOR, KASHKOL_DEFAULT_INK);
        appearance.paper = wanted.paper;
        appearance.ink = wanted.ink;
        appearance.invert = wanted.invert;
    }

    void apply(const KkAppearance &wanted) {
        CRPropRef p = LVCreatePropsContainer();
        p->setString(PROP_FONT_FACE, lString32(wanted.font));
        p->setString(PROP_FALLBACK_FONT_FACES, lString32(wanted.fallback_fonts));
        p->setInt(PROP_FONT_KERNING, 3);  // HarfBuzz, needed for all but the simplest scripts
        p->setInt(PROP_FONT_HINTING, 0);  // as everywhere on the Mac
        p->setInt(PROP_FONT_ANTIALIASING, 2);
        p->setInt(PROP_FONT_FRACTIONAL_POSITIONING, 1);
        p->setInt(PROP_FALLBACK_FONT_SIZES_ADJUSTED, 1);
        p->setInt(PROP_RENDER_DPI, wanted.dpi);
        p->setInt(PROP_RENDER_SCALE_FONT_WITH_DPI, 0);
        p->setInt(PROP_INTERLINE_SPACE, wanted.line_spacing);
        p->setInt(PROP_EMBEDDED_STYLES, wanted.book_styles);
        p->setInt(PROP_EMBEDDED_FONTS, wanted.book_fonts);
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
        view.setFontSize(wanted.font_size);
        view.setPageHeaderInfo(0);
        view.setPageMargins(lvRect(wanted.margin_x, wanted.margin_y, wanted.margin_x, wanted.margin_y));
        view.setVisiblePageCount(wanted.columns, false);
        set_colors(wanted);
        view.Resize(wanted.width, wanted.height);
        fontMan->SetAsPreferredFontWithBias(lString8(wanted.font), 1 + 128 * 5 + 256 * 5, true);
        appearance = wanted;
        font = lString8(wanted.font);
        fallback_fonts = lString8(wanted.fallback_fonts);
        appearance.font = appearance.fallback_fonts = nullptr;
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

void kk_init(const char *cache_folder, const char *hyphenation_folder) {
    CRLog::setLogLevel(CRLog::LL_FATAL);
    InitFontManager(lString8::empty_str);
    compressCachedData(false);
    setStorageMaxUncompressedSizeFactor(40);
    ldomDocCache::init(wide(cache_folder), 256 * 1024 * 1024);
    HyphMan::initDictionaries(wide(hyphenation_folder));
}

int32_t kk_add_font(const char *path) { return fontMan->RegisterFont(lString8(path)); }

void kk_fonts_ready() { fontMan->RegularizeRegisteredFontsWeights(false); }

char *kk_font_names() {
    lString32Collection names;
    fontMan->getFaceList(names);
    std::string ans;
    for (int i = 0; i < names.length(); i++) ans += field(names[i]) + END;
    return copy(ans);
}

int32_t kk_latest_dom_version() { return gDOMVersionCurrent; }

void kk_free(char *text) { free(text); }

KkDoc *kk_open(const char *path, const char *css, int32_t dom_version, const char *language, const KkAppearance *appearance) {
    KkDoc *doc = new KkDoc;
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
    doc->apply(*appearance);
    if (!doc->view.LoadDocument(path, false) || !doc->dom()) {
        KkDoc::active = nullptr;
        delete doc;
        return nullptr;
    }
    doc->view.Render();
    return doc;
}

void kk_close(KkDoc *doc) {
    doc->activate();
    doc->view.close();
    KkDoc::active = nullptr;
    delete doc;
}

void kk_set_appearance(KkDoc *doc, const KkAppearance *appearance) {
    doc->activate();
    if (doc->only_colors_differ(*appearance)) {
        doc->set_colors(*appearance);
        return;
    }
    ldomXPointer place = doc->view.getBookmark();
    doc->apply(*appearance);
    doc->view.Render();
    if (!place.isNull()) doc->view.goToBookmark(place);
}

int32_t kk_page_count(KkDoc *doc) {
    doc->activate();
    return doc->view.getPageCount();
}

int32_t kk_page(KkDoc *doc) { return doc->view.getCurPage(); }

void kk_go_to_page(KkDoc *doc, int32_t page) {
    doc->activate();
    doc->view.goToPage(page, false, true, false);
}

char *kk_place(KkDoc *doc) {
    doc->activate();
    return copy(utf8(doc->view.getBookmark().toString()));
}

int32_t kk_page_of_place(KkDoc *doc, const char *place) {
    doc->activate();
    ldomXPointer p = doc->find(place);
    return p.isNull() ? -1 : doc->view.getBookmarkPage(p);
}

char *kk_property(KkDoc *doc, const char *name) {
    return copy(utf8(doc->view.getDocProps()->getStringDef(name, "")));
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
    doc->activate();
    std::string ans;
    if (LVTocItem *root = doc->view.getToc()) add_contents(root, ans);
    return copy(ans);
}

char *kk_page_text(KkDoc *doc) {
    doc->activate();
    return copy(utf8(doc->view.getPageText(false)));
}

void kk_draw(KkDoc *doc, uint8_t *pixels) {
    doc->activate();
    LVColorDrawBuf buf(doc->appearance.width, doc->appearance.height, pixels, 32);
    buf.setSmoothScalingImages(true);
    // All is inverted at the end, so that pictures are inverted twice
    buf.setInvertImages(doc->appearance.invert);
    doc->view.Draw(buf, false);
    if (!doc->appearance.invert) return;
    uint32_t *all = reinterpret_cast<uint32_t *>(pixels);
    for (size_t i = 0, n = size_t(doc->appearance.width) * doc->appearance.height; i < n; i++) all[i] ^= 0xFFFFFF;
}

char *kk_select(KkDoc *doc, int32_t x0, int32_t y0, int32_t x1, int32_t y1, int32_t whole_words) {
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
}

char *kk_text(KkDoc *doc, const char *start, const char *end) {
    doc->activate();
    ldomXRange r;
    return doc->range(start, end, r) ? copy(utf8(r.getRangeText('\n'))) : nullptr;
}

int32_t kk_boxes(KkDoc *doc, const char *start, const char *end, KkRect *boxes, int32_t max) {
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
}

char *kk_link_at(KkDoc *doc, int32_t x, int32_t y) {
    doc->activate();
    ldomXPointer p = doc->view.getNodeByPoint(lvPoint(x, y), true);
    if (p.isNull()) return nullptr;
    lString32 link = p.getHRef();
    return link.empty() ? nullptr : copy(utf8(link));
}

int32_t kk_follow(KkDoc *doc, const char *link) {
    doc->activate();
    return doc->view.goLink(wide(link), false) ? doc->view.getCurPage() : -1;
}

char *kk_search(KkDoc *doc, const char *text, int32_t max) {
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
}
