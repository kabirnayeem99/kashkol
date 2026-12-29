// The links on a page and what they lead to, footnotes among them.
#include "kk_doc.h"
#include "footnote.h"

#include <algorithm>
#include <string>
#include <vector>

using namespace bridge;

// The element a link in the book names, or none
ldomNode *KkDoc::target(const char *link) {
    if (link[0] != '#' || !link[1]) return nullptr;
    const lString32 name = wide(link + 1);
    ldomNode *to = dom()->getNodeById(dom()->getAttrValueIndex(name.c_str()));
    if (!to) // it may be %-encoded
        to = dom()->getNodeById(dom()->getAttrValueIndex(DecodeHTMLUrlString(name).c_str()));
    return to;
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
