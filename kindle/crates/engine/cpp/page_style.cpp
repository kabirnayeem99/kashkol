// How pages look: putting a style on a document, and laying it out again.
#include "kk_doc.h"

#include <string>

using namespace bridge;

namespace {

const int MIN_FONT = 8;
const int MAX_FONT = 400;

} // namespace

// Back to the whole book laid out in one go
void KkDoc::whole() {
    if (!partial()) return;
    if (dom()->enablePartialRerendering(false)) view.requestRender();
}

bool KkDoc::only_colors_differ(const KkLook &l) {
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
void KkDoc::set_drawing(const KkLook &l) {
    // Both are the whole program's, and either one empties the cache of letters
    if (fontMan->GetGammaIndex() != l.gamma) fontMan->SetGammaIndex(l.gamma);
    const hinting_mode_t hinting = hinting_mode_t(l.hinting);
    if (fontMan->GetHintingMode() != hinting) fontMan->SetHintingMode(hinting);
    look.gamma = l.gamma;
    look.hinting = l.hinting;
}

void KkDoc::set_colors(const KkLook &l) {
    view.setBackgroundColor(l.paper);
    view.setTextColor(l.ink);
    view.propsGetCurrent()->setColor(PROP_FONT_COLOR, KASHKOL_DEFAULT_INK);
    look.paper = l.paper;
    look.ink = l.ink;
    look.invert = l.invert;
}

void KkDoc::apply(const KkLook &l) {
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
