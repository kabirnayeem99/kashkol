// Saved layouts: saving a book's, and taking one that another process made.
#include "kk_doc.h"

#include <stdio.h>
#include <string>

using namespace bridge;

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
