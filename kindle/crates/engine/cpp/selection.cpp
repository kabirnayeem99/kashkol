// Selections: the words held on a page, their text and the boxes around them.
#include "kk_doc.h"

#include <string>

using namespace bridge;

bool KkDoc::range(const char *start, const char *end, ldomXRange &ans) {
    ldomXPointer a = dom()->createXPointer(wide(start)), b = dom()->createXPointer(wide(end));
    if (a.isNull() || b.isNull()) return false;
    ans = ldomXRange(a, b);
    ans.sort();
    return true;
}

bool KkDoc::to_page(lvRect &r) {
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

ldomXPointerEx KkDoc::character(int x, int y) {
    ldomXPointerEx p(view.getNodeByPoint(lvPoint(x, y), false, true));
    return p;
}

bool KkDoc::before_middle(ldomXPointerEx &p, int x, int y) {
    lvRect box;
    int context = 0;
    if (!p.getRectEx(box, false, &context)) return true;
    lvPoint corner = box.topLeft();
    if (!view.docToWindowPoint(corner)) return true;
    if (y < corner.y) return true; // past the end of the line above
    const bool left = x < corner.x + box.width() / 2;
    return (context & RECT_CTX_IS_RTL) ? !left : left;
}

char *kk_page_text(KkDoc *doc) {
    return guard<char *>(nullptr, [&]() -> char * {
        doc->activate();
        return copy(utf8(doc->view.getPageText(false)));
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
