/* SPDX-License-Identifier: AGPL-3.0-or-later
 * Pictures and PDF pages through MuPDF. MuPDF reports errors with longjmp, so
 * every call of it stays in kk_pictures.c, and these functions return a code.
 */
#pragma once
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The page the pictures are for, large JPEGs are decoded no larger than needed */
void kk_picture_page(uint32_t width, uint32_t height);
/* 1 and the size the picture will have, 0 if it cannot or should not be shown */
int32_t kk_picture_size(const uint8_t *data, size_t length, uint32_t *width, uint32_t *height);
/* Fills width * height pairs of grey and alpha, the size as given above */
int32_t kk_picture_decode(const uint8_t *data, size_t length, uint8_t *out, uint32_t width, uint32_t height);
/* Fills width * height greys with the picture, cropped from the centre, on white */
int32_t kk_picture_cover(const uint8_t *data, size_t length, uint8_t *out, uint32_t width, uint32_t height);
/* Draws a page of a PDF, fitted and centred. Returns the number of pages, 0 on failure */
int32_t kk_pdf_draw(const char *path, int32_t page, uint8_t *out, uint32_t width, uint32_t height);

#ifdef __cplusplus
}
#endif
