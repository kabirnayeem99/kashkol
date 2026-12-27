/* SPDX-License-Identifier: AGPL-3.0-or-later */
#include "kk_pictures.h"

#include <mupdf/fitz.h>
#include <mupdf/pdf.h>
#include <string.h>

/* What MuPDF keeps between uses, it is all dropped after each picture */
#define STORE (8 << 20)
/* A JPEG can be decoded at an eighth of its size, the others only in full */
#define MAX_JPEG_PIXELS 32000000
#define MAX_PIXELS 12000000
/* A progressive JPEG is held whole while it is decoded, whatever the size asked */
#define MAX_PROGRESSIVE_PIXELS 16000000
/* What a JPEG is at most decoded to */
#define MAX_DECODED 8000000
#define MAX_SIDE 30000

static uint32_t page_width = 1072, page_height = 1448;

void kk_picture_page(uint32_t width, uint32_t height)
{
	page_width = width;
	page_height = height;
}

static void quiet(void *user, const char *message)
{
	(void)user;
	(void)message;
}

static fz_context *context(void)
{
	fz_context *ctx = fz_new_context(NULL, NULL, STORE);
	if (ctx)
	{
		fz_set_warning_callback(ctx, quiet, NULL);
		fz_set_error_callback(ctx, quiet, NULL);
	}
	return ctx;
}

/* Whether a JPEG's frame header is a progressive one */
static int progressive(const uint8_t *d, size_t length)
{
	size_t i = 2;
	while (i + 4 <= length && d[i] == 0xFF)
	{
		int marker = d[i + 1];
		if (marker == 0xFF)
		{
			i++;
			continue;
		}
		if (marker >= 0xC0 && marker <= 0xCF && marker != 0xC4 && marker != 0xC8 && marker != 0xCC)
			return marker != 0xC0 && marker != 0xC1;
		if (marker == 0xDA || marker == 0xD9)
			break;
		i += 2 + (marker == 0x01 || (marker >= 0xD0 && marker <= 0xD7) ? 0 : (d[i + 2] << 8 | d[i + 3]));
	}
	return 0;
}

/* The picture's header is read, nothing is decoded. Throws if it is too large */
static fz_image *open_image(fz_context *ctx, const uint8_t *data, size_t length, int *is_jpeg)
{
	fz_buffer *buffer = NULL;
	fz_image *image = NULL;
	int64_t pixels;
	fz_var(buffer);
	fz_var(image);
	fz_try(ctx)
	{
		if (length < 12)
			fz_throw(ctx, FZ_ERROR_FORMAT, "too short");
		*is_jpeg = fz_recognize_image_format(ctx, (unsigned char *)data) == FZ_IMAGE_JPEG;
		buffer = fz_new_buffer_from_shared_data(ctx, data, length);
		image = fz_new_image_from_buffer(ctx, buffer);
		pixels = (int64_t)image->w * image->h;
		if (image->w <= 0 || image->h <= 0 || image->w > MAX_SIDE || image->h > MAX_SIDE ||
			pixels > (!*is_jpeg ? MAX_PIXELS : progressive(data, length) ? MAX_PROGRESSIVE_PIXELS : MAX_JPEG_PIXELS))
			fz_throw(ctx, FZ_ERROR_LIMIT, "picture too large");
	}
	fz_always(ctx)
		fz_drop_buffer(ctx, buffer);
	fz_catch(ctx)
	{
		fz_drop_image(ctx, image);
		fz_rethrow(ctx);
	}
	return image;
}

/* The picture at this size, grey, with its alpha if it has one. Throws */
static fz_pixmap *grey_pixmap(fz_context *ctx, fz_image *image, int width, int height)
{
	fz_pixmap *pix = NULL, *next = NULL;
	/* MuPDF only takes a smaller decoding that is at least 2 larger than asked */
	fz_matrix ctm = fz_scale(fz_maxi(1, width - 3), fz_maxi(1, height - 3));
	int w = 0, h = 0;
	fz_var(pix);
	fz_var(next);
	fz_try(ctx)
	{
		/* MuPDF decodes a JPEG at the smallest eighth that is not below this */
		pix = fz_get_pixmap_from_image(ctx, image, NULL, &ctm, &w, &h);
		if (!pix->colorspace || pix->colorspace != fz_device_gray(ctx))
		{
			if (!pix->colorspace)
				fz_throw(ctx, FZ_ERROR_FORMAT, "a mask only");
			next = fz_convert_pixmap(ctx, pix, fz_device_gray(ctx), NULL, NULL, fz_default_color_params, 1);
			fz_drop_pixmap(ctx, pix);
			pix = next;
			next = NULL;
		}
		if (pix->w != width || pix->h != height)
		{
			next = fz_scale_pixmap(ctx, pix, 0, 0, width, height, NULL);
			if (!next)
				fz_throw(ctx, FZ_ERROR_GENERIC, "cannot scale");
			fz_drop_pixmap(ctx, pix);
			pix = next;
			next = NULL;
		}
		if (pix->w != width || pix->h != height || pix->n != 1 + pix->alpha)
			fz_throw(ctx, FZ_ERROR_GENERIC, "unexpected pixmap");
	}
	fz_catch(ctx)
	{
		fz_drop_pixmap(ctx, pix);
		fz_drop_pixmap(ctx, next);
		fz_rethrow(ctx);
	}
	return pix;
}

/* The size to show it at: a large JPEG is halved while it still covers the page */
static void reduced(int w, int h, int is_jpeg, uint32_t *width, uint32_t *height)
{
	int f = 1;
	while (is_jpeg && f < 8 &&
		(((uint32_t)(w / (2 * f)) >= page_width && (uint32_t)(h / (2 * f)) >= page_height) ||
		(int64_t)((w + f - 1) / f) * ((h + f - 1) / f) > MAX_DECODED))
		f *= 2;
	*width = (w + f - 1) / f;
	*height = (h + f - 1) / f;
}

int32_t kk_picture_size(const uint8_t *data, size_t length, uint32_t *width, uint32_t *height)
{
	fz_context *ctx = context();
	fz_image *image = NULL;
	int is_jpeg = 0;
	int32_t ok = 0;
	if (!ctx)
		return 0;
	fz_var(image);
	fz_var(ok);
	fz_try(ctx)
	{
		image = open_image(ctx, data, length, &is_jpeg);
		reduced(image->w, image->h, is_jpeg, width, height);
		ok = 1;
	}
	fz_always(ctx)
		fz_drop_image(ctx, image);
	fz_catch(ctx)
		fz_ignore_error(ctx);
	fz_drop_context(ctx);
	return ok;
}

int32_t kk_picture_decode(const uint8_t *data, size_t length, uint8_t *out, uint32_t width, uint32_t height)
{
	fz_context *ctx = context();
	fz_image *image = NULL;
	fz_pixmap *pix = NULL;
	int is_jpeg = 0;
	int32_t ok = 0;
	if (!ctx)
		return 0;
	fz_var(image);
	fz_var(pix);
	fz_var(ok);
	fz_try(ctx)
	{
		uint32_t x, y;
		image = open_image(ctx, data, length, &is_jpeg);
		pix = grey_pixmap(ctx, image, width, height);
		for (y = 0; y < height; y++)
		{
			const uint8_t *from = pix->samples + (size_t)y * pix->stride;
			uint8_t *to = out + (size_t)y * width * 2;
			for (x = 0; x < width; x++)
			{
				/* MuPDF's greys are multiplied by alpha, the engine's are not */
				unsigned a = pix->alpha ? from[1] : 255;
				unsigned g = from[0];
				if (a > 0 && a < 255)
					g = g >= a ? 255 : g * 255 / a;
				to[0] = g;
				to[1] = a;
				from += pix->n;
				to += 2;
			}
		}
		ok = 1;
	}
	fz_always(ctx)
	{
		fz_drop_pixmap(ctx, pix);
		fz_drop_image(ctx, image);
	}
	fz_catch(ctx)
		fz_ignore_error(ctx);
	fz_drop_context(ctx);
	return ok;
}

int32_t kk_picture_cover(const uint8_t *data, size_t length, uint8_t *out, uint32_t width, uint32_t height)
{
	fz_context *ctx = context();
	fz_image *image = NULL;
	fz_pixmap *pix = NULL;
	int is_jpeg = 0;
	int32_t ok = 0;
	if (!ctx)
		return 0;
	fz_var(image);
	fz_var(pix);
	fz_var(ok);
	fz_try(ctx)
	{
		int sw, sh;
		uint32_t x, y, left, top;
		float scale;
		if (width == 0 || height == 0 || width > 4000 || height > 4000)
			fz_throw(ctx, FZ_ERROR_ARGUMENT, "size");
		image = open_image(ctx, data, length, &is_jpeg);
		scale = fz_max((float)width / image->w, (float)height / image->h);
		sw = fz_maxi((int)width, (int)(image->w * scale + 0.5f));
		sh = fz_maxi((int)height, (int)(image->h * scale + 0.5f));
		if ((int64_t)sw * sh > MAX_DECODED)
			fz_throw(ctx, FZ_ERROR_LIMIT, "too narrow");
		pix = grey_pixmap(ctx, image, sw, sh);
		left = (sw - width) / 2;
		top = (sh - height) / 2;
		for (y = 0; y < height; y++)
		{
			const uint8_t *from = pix->samples + (size_t)(y + top) * pix->stride + (size_t)left * pix->n;
			for (x = 0; x < width; x++, from += pix->n)
				out[(size_t)y * width + x] = pix->alpha ? fz_mini(255, from[0] + 255 - from[1]) : from[0];
		}
		ok = 1;
	}
	fz_always(ctx)
	{
		fz_drop_pixmap(ctx, pix);
		fz_drop_image(ctx, image);
	}
	fz_catch(ctx)
		fz_ignore_error(ctx);
	fz_drop_context(ctx);
	return ok;
}

int32_t kk_pdf_draw(const char *path, int32_t number, uint8_t *out, uint32_t width, uint32_t height)
{
	fz_context *ctx = context();
	fz_document *doc = NULL;
	fz_page *page = NULL;
	fz_pixmap *pix = NULL;
	int32_t pages = 0;
	if (!ctx)
		return 0;
	fz_var(doc);
	fz_var(page);
	fz_var(pix);
	fz_var(pages);
	fz_try(ctx)
	{
		fz_rect box;
		float scale;
		int y, w, h, left, top;
		{
			extern fz_document_handler pdf_document_handler;
			fz_register_document_handler(ctx, &pdf_document_handler);
		}
		doc = fz_open_document(ctx, path);
		if (fz_needs_password(ctx, doc))
			fz_throw(ctx, FZ_ERROR_FORMAT, "protected");
		page = fz_load_page(ctx, doc, number);
		box = fz_bound_page(ctx, page);
		if (box.x1 - box.x0 < 1 || box.y1 - box.y0 < 1)
			fz_throw(ctx, FZ_ERROR_FORMAT, "empty page");
		scale = fz_min(width / (box.x1 - box.x0), height / (box.y1 - box.y0));
		pix = fz_new_pixmap_from_page(ctx, page, fz_scale(scale, scale), fz_device_gray(ctx), 0);
		w = fz_mini(pix->w, width);
		h = fz_mini(pix->h, height);
		left = (width - w) / 2;
		top = (height - h) / 2;
		memset(out, 255, (size_t)width * height);
		for (y = 0; y < h; y++)
			memcpy(out + (size_t)(y + top) * width + left, pix->samples + (size_t)y * pix->stride, w);
		pages = fz_count_pages(ctx, doc);
	}
	fz_always(ctx)
	{
		fz_drop_pixmap(ctx, pix);
		fz_drop_page(ctx, page);
		fz_drop_document(ctx, doc);
	}
	fz_catch(ctx)
		fz_ignore_error(ctx);
	fz_drop_context(ctx);
	return pages;
}
