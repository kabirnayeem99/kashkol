// Opening and closing a book, and making a document the engine's current one.
#include "kk_doc.h"

#include <fcntl.h>
#include <strings.h>
#include <unistd.h>
#include <string>

using namespace bridge;

namespace {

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

KkDoc *KkDoc::active = nullptr;

void KkDoc::activate() {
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

char *kk_property(KkDoc *doc, const char *name) {
    return guard<char *>(nullptr, [&]() -> char * {
        return copy(utf8(doc->view.getDocProps()->getStringDef(name, "")));
    });
}
