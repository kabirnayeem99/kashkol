// The contents of a book.
#include "kk_doc.h"

#include <string>

using namespace bridge;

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
