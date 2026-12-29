// Book search.
#include "kk_doc.h"

#include <algorithm>
#include <string>

using namespace bridge;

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
