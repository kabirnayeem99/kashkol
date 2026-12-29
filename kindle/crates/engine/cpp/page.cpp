// The pages of a document: drawing them, turning them, and their places.
#include "kk_doc.h"

#include <string>

using namespace bridge;

namespace {

bool visible(const ldomXPointer &p) {
    ldomNode *node = p.getNode();
    if (node && node->isText()) node = node->getParentNode();
    return node && node->getRendMethod() != erm_invisible;
}

} // namespace

ldomXPointer KkDoc::find(const char *place) {
    ldomXPointer p = dom()->createXPointer(wide(place));
    if (p.isNull() || visible(p)) return p;
    ldomXPointerEx next(p);
    while (next.nextElement())
        if (visible(next)) return next;
    return p;
}

void KkDoc::paint(uint8_t *pixels, int32_t dither) {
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
bool KkDoc::show(const char *place, uint8_t *pixels, int32_t dither) {
    ldomXPointer p = dom()->createXPointer(wide(place));
    if (p.isNull()) return false;
    view.goToBookmark(p);
    paint(pixels, dither);
    return true;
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

void kk_draw(KkDoc *doc, uint8_t *pixels, int32_t dither) {
    guard(0, [&]() -> int {
        doc->activate();
        doc->paint(pixels, dither);
        return 0;
    });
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
