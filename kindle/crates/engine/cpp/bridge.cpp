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
#include "footnote.h"

#include <algorithm>
#include <fcntl.h>
#include <stdexcept>
#include <strings.h>
#include <unistd.h>
#include <string>
#include <vector>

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

// The engine keeps paths as Unicode, so a file whose name is not UTF-8 is opened
// here and read through its descriptor. The name the engine keeps of it is only
// for its cache
bool load(LVDocView &view, const char *path) {
    if (UnicodeToUtf8(wide(path)) == lString8(path)) return view.LoadDocument(path, false);
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return false;
#ifdef __linux__
    const std::string by_number = "/proc/self/fd/" + std::to_string(fd);
#else
    const std::string by_number = "/dev/fd/" + std::to_string(fd);
#endif
    LVStreamRef stream = LVOpenFileStream(by_number.c_str(), LVOM_READ);
    close(fd);
    if (stream.isNull()) return false;
    const lString32 name = wide(path);
    CRPropRef props = view.getDocProps();
    props->setString(DOC_PROP_FILE_PATH, LVExtractPath(name));
    props->setString(DOC_PROP_FILE_NAME, LVExtractFilename(name));
    props->setString(DOC_PROP_FILE_SIZE, lString32::itoa(int(stream->GetSize())));
    props->setHex(DOC_PROP_FILE_CRC32, stream->getcrc32());
    return view.LoadDocument(stream, false);
}

// Thrown out of the engine's progress calls, which it makes while it reads the
// files, lays out the text and saves the cache
struct Cancelled {};

class Watcher : public LVDocViewCallback {
    KkWatch *watch;
    bool stopped = false;

    void at(uint32_t stage, int percent) {
        // Only once: the engine may report again while it cleans up
        if (!stopped && __atomic_load_n(&watch->cancel, __ATOMIC_RELAXED)) {
            stopped = true;
            throw Cancelled();
        }
        const uint32_t now = stage * 1000 + uint32_t(percent < 0 ? 0 : percent > 100 ? 100 : percent);
        if (now > __atomic_load_n(&watch->progress, __ATOMIC_RELAXED))
            __atomic_store_n(&watch->progress, now, __ATOMIC_RELAXED);
    }

    // The engine also moves text to the cache while it reads and lays out, which
    // is not the saving at the end
    void saving(int percent) {
        const uint32_t stage = __atomic_load_n(&watch->progress, __ATOMIC_RELAXED) / 1000;
        at(stage >= 2 ? 3 : stage, stage >= 2 ? percent : 0);
    }

public:
    explicit Watcher(KkWatch *w) : watch(w) {}
    void check() { at(0, 0); }
    void OnLoadFileStart(lString32) override { at(1, 0); }
    void OnLoadFileProgress(int percent) override { at(1, percent); }
    void OnNodeStylesUpdateStart() override { at(2, 0); }
    void OnNodeStylesUpdateProgress(int) override { at(2, 0); }
    void OnFormatStart() override { at(2, 0); }
    void OnFormatProgress(int percent) override { at(2, percent); }
    void OnSaveCacheFileStart() override { saving(0); }
    void OnSaveCacheFileProgress(int percent) override { saving(percent); }
};

} // namespace

struct KkDoc {
    LVDocView view{-1, true};
    KkLook look{};
    lString8 font, fallback_fonts;
    lString32 language;
    std::string css, applied_css;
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

    bool partial() { return dom()->isPartialRerenderingEnabled(); }

    // Back to the whole book laid out in one go
    void whole() {
        if (!partial()) return;
        if (dom()->enablePartialRerendering(false)) view.requestRender();
    }

    void paint(uint8_t *pixels, int32_t dither) {
        const int width = look.width, height = look.height;
        LVGrayDrawBuf buf(width, height, 8, pixels);
        buf.setSmoothScalingImages(true);
        buf.setDitherImages(dither);
        // All is inverted at the end, so that pictures are inverted twice
        buf.setInvertImages(look.invert);
        view.Draw(buf, false);
        if (!look.invert) return;
        for (size_t i = 0, n = size_t(width) * height; i < n; i++) pixels[i] ^= 0xFF;
    }

    // Goes to the page of a place. Drawing may lay out its chapter, which moves
    // pages, and then finds the page again by the place
    bool show(const char *place, uint8_t *pixels, int32_t dither) {
        ldomXPointer p = dom()->createXPointer(wide(place));
        if (p.isNull()) return false;
        view.goToBookmark(p);
        paint(pixels, dither);
        return true;
    }

    // The element a link in the book names, or none
    ldomNode *target(const char *link) {
        if (link[0] != '#' || !link[1]) return nullptr;
        const lString32 name = wide(link + 1);
        ldomNode *to = dom()->getNodeById(dom()->getAttrValueIndex(name.c_str()));
        if (!to) // it may be %-encoded
            to = dom()->getNodeById(dom()->getAttrValueIndex(DecodeHTMLUrlString(name).c_str()));
        return to;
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
               look.margin_bottom == l.margin_bottom &&
               look.font_size == l.font_size && look.line_spacing == l.line_spacing &&
               look.space_width == l.space_width && look.min_space == l.min_space &&
               look.columns == l.columns && look.dpi == l.dpi && look.book_styles == l.book_styles &&
               look.book_fonts == l.book_fonts && look.font_weight == l.font_weight && look.align == l.align &&
               look.hyphenation == l.hyphenation && look.kerning == l.kerning &&
               look.word_expansion == l.word_expansion;
    }

    // What only changes how a page is drawn, not where its lines break
    void set_drawing(const KkLook &l) {
        // Both are the whole program's, and either one empties the cache of letters
        if (fontMan->GetGammaIndex() != l.gamma) fontMan->SetGammaIndex(l.gamma);
        const hinting_mode_t hinting = hinting_mode_t(l.hinting);
        if (fontMan->GetHintingMode() != hinting) fontMan->SetHintingMode(hinting);
        look.gamma = l.gamma;
        look.hinting = l.hinting;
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
        // A family that is not there is replaced by the program's own
        lString32Collection faces;
        fontMan->getFaceList(faces);
        lString8 face(l.font);
        bool there = false;
        for (int i = 0; i < faces.length(); i++) there = there || faces[i] == lString32(l.font);
        if (!there) face = lString8("Mutala");
        p->setString(PROP_FONT_FACE, lString32(face.c_str()));
        p->setInt(PROP_FONT_BASE_WEIGHT, l.font_weight);
        p->setInt(PROP_TEXTLANG_HYPHENATION_ENABLED, l.hyphenation);
        p->setString(PROP_FALLBACK_FONT_FACES, lString32(fallback_names(lString8(l.fallback_fonts)).c_str()));
        p->setInt(PROP_FONT_KERNING, l.kerning);
        p->setInt(PROP_FORMAT_MAX_ADDED_LETTER_SPACING_PERCENT, l.word_expansion);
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
        // The book's own alignment is overridden as KOReader's style tweaks do it
        std::string sheet = css;
        if (l.align == 1) sheet += "\nbody, p, li { text-align: start !important; }\n";
        if (l.align == 2)
            sheet += "\nbody, p, li { text-align: justify !important; }\npre { text-align: start !important; }\n";
        if (sheet != applied_css) {
            view.setStyleSheet(lString8(sheet.c_str()), false);
            applied_css = sheet;
        }
        view.setMinFontSize(MIN_FONT);
        view.setMaxFontSize(MAX_FONT);
        view.setFontSize(l.font_size);
        view.setPageHeaderInfo(0);
        view.setPageMargins(lvRect(l.margin_x, l.margin_y, l.margin_x, l.margin_bottom));
        view.setVisiblePageCount(l.columns, false);
        set_colors(l);
        set_drawing(l);
        view.Resize(l.width, l.height);
        fontMan->SetAsPreferredFontWithBias(face, 1 + 128 * 5 + 256 * 5, true);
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
               int32_t *error, KkWatch *watch, const uint8_t *data, size_t size) {
    KkDoc *doc = nullptr;
    Watcher watcher(watch);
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
        doc->view.propsApply(p);
        doc->css = css;
        doc->apply(*look);
        if (watch) {
            watcher.check();
            doc->view.setCallback(&watcher);
        }
        // A book given in memory is the caller's, who keeps it while it is open
        const bool loaded = data ? doc->view.LoadDocument(
                                       LVCreateMemoryStream(const_cast<uint8_t *>(data), int(size), false, LVOM_READ), false)
                                 : load(doc->view, path);
        if (loaded && doc->dom()) {
            if (doc->view.getDocProps()->getStringDef("doc.kashkol.protected", "") == "1") {
                *error = 2;
            } else if (!named_epub(path) || doc->view.getDocFormat() == doc_format_epub) {
                // A damaged EPUB is not shown as plain text
                doc->language = main_language(utf8(doc->view.getDocProps()->getStringDef(DOC_PROP_LANGUAGE, "")),
                                              doc->language);
                CRPropRef lang = LVCreatePropsContainer();
                lang->setString(PROP_TEXTLANG_MAIN_LANG, doc->language);
                doc->view.propsApply(lang);
                if (watch) watcher.check();
                doc->view.Render();
                if (watch) {
                    watcher.check();
                    doc->view.setCallback(nullptr);
                }
                *error = 0;
                return doc;
            }
        }
        doc->view.setCallback(nullptr);
        KkDoc::active = nullptr;
        delete doc;
    } catch (const Cancelled &) {
        *error = 4;
        KkDoc::active = nullptr;
        doc->view.setCallback(nullptr);
        // Nothing of it is saved by the destructor, and a saved layout that was
        // being loaded stays as it is
        if (doc->dom()) doc->dom()->setCacheFileStale(false);
        delete doc;
    } catch (...) {
        *error = 3;
        if (doc) doc->view.setCallback(nullptr);
        KkDoc::active = nullptr;
        // Frees what was made of it. The engine does not throw from destructors
        // on the way here, as nothing was written to a cache yet
        delete doc;
    }
    return nullptr;
}

int32_t kk_save(KkDoc *doc) {
    return guard<int32_t>(0, [&]() -> int32_t {
        doc->activate();
        // Or the engine only saves what took long enough to open
        doc->view.updateCache();
        return doc->dom()->hasCacheFile();
    });
}

int32_t kk_adopt(const char *saved, const char *book) {
    return guard<int32_t>(0, [&]() -> int32_t {
        // The engine's name for it ends in the book's checksum and settings
        const std::string from = saved;
        unsigned crc = 0;
        int flags = 0;
        const size_t end = from.size() < 4 ? std::string::npos : from.rfind('.', from.size() - 5);
        const size_t start = end == std::string::npos || end == 0 ? std::string::npos : from.rfind('.', end - 1);
        if (start == std::string::npos || sscanf(from.c_str() + start, ".%8x.%d.cr3", &crc, &flags) != 2) return 0;
        LVStreamRef in = LVOpenFileStream(saved, LVOM_READ);
        if (in.isNull() || !ldomDocCache::enabled()) return 0;
        const lvsize_t size = in->GetSize();
        lString32 path;
        LVStreamRef out = ldomDocCache::createNew(LVExtractFilename(wide(book)), crc, flags, lUInt32(size), path);
        if (out.isNull()) return 0;
        if (LVPumpStream(out, in) != size) {
            out.Clear();
            LVDeleteFile(path);
            return 0;
        }
        return 1;
    });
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

int32_t kk_needs_book_fonts(KkDoc *doc) {
    return guard<int32_t>(0, [&]() -> int32_t {
        doc->activate();
        if (!doc->dom()->hasEmbeddedFonts()) return 0;
        // Pages from over the book: it often starts in English
        const int pages = doc->view.getPageCount();
        int letters = 0, e_kar = 0, v = 0;
        for (int i = 1; i <= 7 && letters < 20000; i++) {
            doc->view.goToPage(pages * i / 8, false, true, false);
            const lString32 text = doc->view.getPageText(false);
            for (int j = 0; j < text.length(); j++) {
                const lChar32 ch = text[j];
                if (ch <= ' ') continue;
                letters++;
                // In the Bijoy encoding these two are the commonest vowel sign
                // but one, and v is the commonest
                if (ch == 0x2020 || ch == 0x2021) e_kar++;
                if (ch == 'v') v++;
            }
        }
        return letters > 200 && e_kar * 1000 > letters * 15 && v * 100 > letters * 5;
    });
}

void kk_set_look(KkDoc *doc, const KkLook *look) {
    guard(0, [&]() -> int {
        doc->activate();
        if (!doc->partial() && doc->only_colors_differ(*look)) {
            doc->set_colors(*look);
            doc->set_drawing(*look);
            return 0;
        }
        doc->whole();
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
        doc->view.goToPage(page, false, doc->partial(), false);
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
        doc->paint(pixels, dither);
        return 0;
    });
}

int32_t kk_set_look_quick(KkDoc *doc, const KkLook *look) {
    return guard<int32_t>(0, [&]() -> int32_t {
        doc->activate();
        // Chapters are laid out from the saved copy of the book
        if (!doc->dom()->hasCacheFile()) doc->view.updateCache();
        if (!doc->partial() && !doc->dom()->enablePartialRerendering(true)) return 0;
        doc->apply(*look);
        doc->view.Render();
        return 1;
    });
}

int32_t kk_is_partial(KkDoc *doc) {
    return guard<int32_t>(0, [&]() -> int32_t { return doc->partial(); });
}

int32_t kk_draw_place(KkDoc *doc, const char *place, uint8_t *pixels, int32_t dither) {
    return guard<int32_t>(-1, [&]() -> int32_t {
        doc->activate();
        return doc->show(place, pixels, dither) ? doc->view.getCurPage() : -1;
    });
}

char *kk_turn(KkDoc *doc, const char *place, int32_t forward, uint8_t *pixels, int32_t dither) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        ldomXPointer from = doc->dom()->createXPointer(wide(place));
        if (from.isNull()) return nullptr;
        // The page's own chapter must be laid out to know where it ends
        if (doc->partial()) doc->show(place, pixels, dither);
        // A chapter laid out by the turn moves the pages, so the neighbour is
        // looked for again until nothing moves
        for (int i = 0; i < 4; i++) {
            const int to = doc->view.getBookmarkPage(from) + (forward ? 1 : -1);
            if (to < 0 || to >= doc->view.getPageCount()) return nullptr;
            const lUInt32 before = doc->dom()->getPartialRerenderingsCount();
            doc->view.goToPage(to, false, true, false);
            doc->paint(pixels, dither);
            if (before == doc->dom()->getPartialRerenderingsCount()) break;
        }
        return copy(utf8(doc->view.getBookmark().toString()));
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
            if (!doc->before_middle(b, x1, y1) && b.getChar() != 0) b.setOffset(b.getOffset() + 1);
            // The character the drag starts on is taken whichever half of it
            // was held, so that the held word stays: the end after it if the
            // drag goes back
            if (b.compare(a) <= 0 && a.getChar() != 0) a.setOffset(a.getOffset() + 1);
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

// One record a link of the page: what it leads to, the link's own place, and
// a box a line it covers
char *kk_links(KkDoc *doc) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        ldomXRangeList links;
        doc->view.getCurrentPageLinks(links);
        std::string ans;
        std::vector<ldomNode *> seen;
        for (int i = 0; i < links.length(); i++) {
            ldomNode *node = links[i]->getStart().getNode();
            while (node && (!node->isElement() || node->getNodeId() != el_a)) node = node->getParentNode();
            if (!node || std::find(seen.begin(), seen.end(), node) != seen.end()) continue;
            seen.push_back(node);
            ldomXPointer place(node, 0);
            const lString32 href = place.getHRef();
            if (href.empty()) continue;
            LVArray<lvRect> lines;
            ldomXRange(node, true).getSegmentRects(lines, true);
            std::string boxes;
            for (int n = 0; n < lines.length(); n++) {
                lvRect box = lines[n];
                if (!doc->to_page(box)) continue;
                boxes += std::to_string(box.left) + ',' + std::to_string(box.top) + ',' +
                         std::to_string(box.right) + ',' + std::to_string(box.bottom) + ';';
            }
            if (boxes.empty()) continue;
            ans += field(href) + FIELD + field(place.toString()) + FIELD + boxes + END;
        }
        return copy(ans);
    });
}

// What a link leads to: kind, the page and the place there, and the note's text
char *kk_follow(KkDoc *doc, const char *source, const char *href) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        ldomDocument *dom = doc->dom();
        ldomXPointer from = dom->createXPointer(wide(source));
        const bool likely = !from.isNull() && footnote::from_note_mark(from.getNode());
        auto record = [&](const char *kind, int page, const std::string &place, const std::string &text) {
            return copy(std::string(kind) + FIELD + std::to_string(page) + FIELD + place + FIELD + text + END);
        };
        ldomNode *to = doc->target(href);
        if (!to) return record(likely ? "missing-note" : "missing", -1, "", "");
        ldomXPointer place(to, 0);
        const int page = doc->view.getBookmarkPage(place);
        lString32 text;
        if (!from.isNull() && footnote::detect(doc->view, from, to, wide(href), text)) {
            std::string out = utf8(text);
            for (char &c : out)
                if (c == FIELD || c == END) c = ' ';
            return record("note", page, field(place.toString()), out);
        }
        return record("jump", page, field(place.toString()), "");
    });
}

char *kk_search(KkDoc *doc, const char *text, int32_t max, int32_t from, int32_t to) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        std::string ans;
        ldomXRangeList found;
        doc->view.checkRender();
        LVRendPageList *pages = doc->view.getPageList();
        const int count = pages->length();
        if (!*text || from >= count || from >= to) return copy(ans);
        // A part of the book is searched by the height its pages take. What
        // lies at the edge of another part is left to that part.
        const bool part = from > 0 || to < count;
        const int top = from > 0 ? (*pages)[from]->start : -1;
        const int bottom = to < count ? std::max(1, (*pages)[to]->start - 1) : -1;
        const int spare = part ? 64 : 0;
        if (!doc->dom()->findText(wide(text), true, false, top, bottom, found, max + spare, -1)) return copy(ans);
        const int CONTEXT_WORDS = 6;
        for (int i = 0, kept = 0; i < found.length() && kept < max; i++) {
            ldomXPointerEx start = found[i]->getStart(), end = found[i]->getEnd();
            const int page = doc->view.getBookmarkPage(start);
            if (part && (page < from || page >= to)) continue;
            kept++;
            ldomXPointerEx before = start, after = end;
            for (int n = 0; n < CONTEXT_WORDS && before.prevVisibleWordStart(true); n++) {}
            for (int n = 0; n < CONTEXT_WORDS && after.nextVisibleWordEnd(true); n++) {}
            ans += std::to_string(page) + FIELD + field(start.toString()) + FIELD +
                   field(end.toString()) + FIELD + field(ldomXRange(before, start).getRangeText(' ')) + FIELD +
                   field(found[i]->getRangeText(' ')) + FIELD + field(ldomXRange(end, after).getRangeText(' ')) + END;
        }
        return copy(ans);
    });
}
