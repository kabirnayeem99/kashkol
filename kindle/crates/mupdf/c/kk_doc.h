/* SPDX-License-Identifier: AGPL-3.0-only
 * Books of fixed pages through MuPDF. One handle belongs to one thread at a
 * time. MuPDF reports errors with longjmp, which never leaves kk_doc.c.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define KK_OK 0
#define KK_DAMAGED 1
#define KK_PASSWORD 2
#define KK_TOO_LARGE 3
#define KK_STOPPED 4

typedef struct kk_doc kk_doc;
typedef struct kk_stop kk_stop;

/* The flag that stops drawing. It may be set from any thread */
kk_stop *kk_stop_new(void);
void kk_stop_set(kk_stop *stop, int32_t on);
void kk_stop_free(kk_stop *stop);

/* NULL and why in *status if the book cannot be read */
kk_doc *kk_doc_open(const char *path, int32_t *status);
void kk_doc_close(kk_doc *doc);
int32_t kk_doc_pages(const kk_doc *doc);
/* The page's left, top, right and bottom in points */
int32_t kk_doc_box(kk_doc *doc, int32_t page, float box[4], kk_stop *stop);
/* Fills width * height greys with what lies from (x, y), in points, at scale */
int32_t kk_doc_draw(kk_doc *doc, int32_t page, float scale, float x, float y,
	uint8_t *out, uint32_t width, uint32_t height, kk_stop *stop);
/* The contents as records of a depth byte, the page in four bytes, low first,
 * and the title, ended by a zero byte. Freed with kk_doc_free */
int32_t kk_doc_contents(kk_doc *doc, uint8_t **out, size_t *length);
void kk_doc_free(uint8_t *data);

#ifdef __cplusplus
}
#endif
