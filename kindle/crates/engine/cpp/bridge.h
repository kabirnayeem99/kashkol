// A small C interface to CREngine, for src/engine.rs. Only to be called by one
// thread at a time, the engine has global state. Text is UTF-8. Returned text
// is freed with kk_free. Lists are text too: 0x1E ends an entry, 0x1F stands
// between its fields.
#pragma once
#include <stddef.h>
#include <stdint.h>

extern "C" {

struct KkDoc;

struct KkLook {
    const char *font;
    const char *fallback_fonts; // separated by |
    int32_t width, height;
    int32_t margin_x, margin_y, margin_bottom;
    int32_t font_size;
    int32_t line_spacing; // percent
    int32_t space_width;  // percent of the font's space
    int32_t min_space;    // percent of that, how far a space may be squeezed
    int32_t columns;      // 1 or 2
    int32_t dpi;          // 96 for one pixel per CSS pixel
    int32_t book_styles, book_fonts;
    /// CSS weight of normal text, 400
    int32_t font_weight;
    /// 0 as the book has it, 1 left (right in right to left text), 2 justified
    int32_t align;
    int32_t hyphenation;
    uint32_t paper, ink; // 0xRRGGBB
    int32_t invert;      // colours of the book are inverted, pictures stay
    int32_t kerning, gamma, hinting, word_expansion;
};

struct KkRect {
    int32_t left, top, right, bottom;
};

// No C++ exception leaves these functions. After one that failed, kk_take_failure
// returns 1, and the document used is not to be touched again

/// hyphenation_folder may be null. memory_factor scales the buffers for the book's structure
void kk_init(const char *hyphenation_folder, float memory_factor);
/// A null folder turns the cache off. Returns 1 if the cache is on
int32_t kk_cache(const char *folder, uint32_t max_bytes);
/// 1 if the engine failed since the last call
int32_t kk_take_failure(void);
int32_t kk_add_font(const char *path);
/// For a font that is needed only after books were opened
int32_t kk_add_font_later(const char *path);
/// After all fonts were added
void kk_fonts_ready();
char *kk_font_names();
/// Empties what is kept for all books, when none is open
void kk_release_caches();
int32_t kk_latest_dom_version();
void kk_free(char *text);

/// Null if the file cannot be read as a book. The look must be right already,
/// so that a book kept in the cache is recognized
/// error: 1 not a book that can be read, 2 protected by DRM, 3 the engine failed
/// Shared with another thread, which reads progress and sets cancel without the
/// engine's lock. Progress is stage * 1000 + percent and only grows: 1 reading,
/// 2 layout, 3 saving
struct KkWatch {
    uint32_t progress;
    uint32_t cancel;
};

KkDoc *kk_open(const char *path, const char *css, int32_t dom_version, const char *language, const KkLook *look,
               int32_t *error, KkWatch *watch, const uint8_t *data, size_t size);
void kk_close(KkDoc *doc);
/// Saves the layout now, 1 if it is saved
int32_t kk_save(KkDoc *doc);
/// Takes a saved layout made by another process, into the cache of this one.
/// The book is the file it was made from. 1 if it was taken
int32_t kk_adopt(const char *saved, const char *book);
/// Whether the book's text can only be read with its own fonts: Bangla typed in
/// a legacy encoding, which is Latin letters to all other fonts
int32_t kk_needs_book_fonts(KkDoc *doc);
/// Lays the book out again if necessary
void kk_set_look(KkDoc *doc, const KkLook *look);

/// Takes a new look and lays out only what is drawn from then on, 0 if the
/// book cannot do that and nothing was changed
int32_t kk_set_look_quick(KkDoc *doc, const KkLook *look);
int32_t kk_is_partial(KkDoc *doc);
/// Draws the page holding the place and returns its number, -1 if the place is
/// not in the book
int32_t kk_draw_place(KkDoc *doc, const char *place, uint8_t *pixels, int32_t dither);
/// Draws the page after or before the one holding the place, and returns where
/// that page starts; null at the first or last page of the book
char *kk_turn(KkDoc *doc, const char *place, int32_t forward, uint8_t *pixels, int32_t dither);

int32_t kk_page_count(KkDoc *doc);
int32_t kk_page(KkDoc *doc);
void kk_go_to_page(KkDoc *doc, int32_t page);
char *kk_place(KkDoc *doc);
/// -1 if the place is not in the book
int32_t kk_page_of_place(KkDoc *doc, const char *place);
char *kk_property(KkDoc *doc, const char *name);
/// depth, page, title, place
char *kk_contents(KkDoc *doc);
char *kk_page_text(KkDoc *doc);

/// One byte of grey for each pixel, width * height bytes, rows from the top
void kk_draw(KkDoc *doc, uint8_t *pixels, int32_t dither);

/// Selects from one point to another: start, end, text. If both are the same
/// point, or whole_words is set, whole words
char *kk_select(KkDoc *doc, int32_t x0, int32_t y0, int32_t x1, int32_t y1, int32_t whole_words);
/// The text between two places, null if they are not in the book
char *kk_text(KkDoc *doc, const char *start, const char *end);
/// Where the text between two places is on the current page. Returns how many
/// there are, and writes no more than max
int32_t kk_boxes(KkDoc *doc, const char *start, const char *end, KkRect *boxes, int32_t max);
/// The links of the page shown, each: target, own place, boxes "l,t,r,b;"
char *kk_links(KkDoc *doc);
/// What following a link leads to: kind, page, place, note text
char *kk_follow(KkDoc *doc, const char *source, const char *href);
/// page, start, end, text before, match, text after, of the matches on the
/// pages from `from` up to but without `to`
char *kk_search(KkDoc *doc, const char *text, int32_t max, int32_t from, int32_t to);
}
