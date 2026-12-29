// The engine as a whole: starting it, its fonts, its cache and its failures.
#include "kk_doc.h"

#include <stdexcept>
#include <stdlib.h>
#include <string>

using namespace bridge;

extern const int gDOMVersionCurrent;

int32_t bridge::failed = 0;
unsigned bridge::fonts_added = 0;

namespace {

// The engine's own handler ends the program
void fatal(int, const char *text) { throw std::runtime_error(text ? text : "engine"); }

} // namespace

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
