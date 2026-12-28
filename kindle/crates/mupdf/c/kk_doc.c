/* SPDX-License-Identifier: AGPL-3.0-only */
#include "kk_doc.h"

#include <mupdf/fitz.h>
#include <stdlib.h>
#include <string.h>

/* What MuPDF may hold for one book, its store included. A page that needs more
 * is not drawn: a large progressive JPEG, or a file made to fill the memory */
#define MEMORY ((size_t)96 << 20)
#define STORE ((size_t)32 << 20)
#define MAX_ENTRIES 5000
#define MAX_DEPTH 16
#define MAX_TITLE 300

struct kk_doc
{
	fz_context *ctx;
	fz_alloc_context alloc;
	size_t held;
	int refused;
	fz_document *doc;
	int32_t pages;
	/* The page drawn last, ready to be drawn again */
	fz_display_list *list;
	int32_t listed;
};

struct kk_stop
{
	fz_cookie cookie;
};

/* Each block is led by its size, so that what is held is known */
#define HEAD 16

static void *kk_malloc(void *user, size_t size)
{
	kk_doc *d = user;
	uint8_t *block;
	if (size > MEMORY || d->held + size > MEMORY)
	{
		d->refused = 1;
		return NULL;
	}
	block = malloc(size + HEAD);
	if (!block)
		return NULL;
	memcpy(block, &size, sizeof size);
	d->held += size;
	return block + HEAD;
}

static void kk_release(void *user, void *pointer)
{
	kk_doc *d = user;
	size_t size;
	if (!pointer)
		return;
	memcpy(&size, (uint8_t *)pointer - HEAD, sizeof size);
	d->held -= size;
	free((uint8_t *)pointer - HEAD);
}

static void *kk_realloc(void *user, void *pointer, size_t size)
{
	kk_doc *d = user;
	size_t old;
	uint8_t *block;
	if (!pointer)
		return kk_malloc(user, size);
	memcpy(&old, (uint8_t *)pointer - HEAD, sizeof old);
	if (size > MEMORY || (size > old && d->held + (size - old) > MEMORY))
	{
		d->refused = 1;
		return NULL;
	}
	block = realloc((uint8_t *)pointer - HEAD, size + HEAD);
	if (!block)
		return NULL;
	memcpy(block, &size, sizeof size);
	d->held = d->held - old + size;
	return block + HEAD;
}

static void quiet(void *user, const char *message)
{
	(void)user;
	(void)message;
}

kk_stop *kk_stop_new(void)
{
	return calloc(1, sizeof(kk_stop));
}

void kk_stop_set(kk_stop *stop, int32_t on)
{
	if (stop)
		*(volatile int *)&stop->cookie.abort = on;
}

void kk_stop_free(kk_stop *stop)
{
	free(stop);
}

static int stopped(const kk_stop *stop)
{
	return stop && *(const volatile int *)&stop->cookie.abort;
}

/* Why the last call failed */
static int32_t why(const kk_doc *d, const kk_stop *stop)
{
	if (stopped(stop))
		return KK_STOPPED;
	return d->refused ? KK_TOO_LARGE : KK_DAMAGED;
}

void kk_doc_close(kk_doc *d)
{
	if (!d)
		return;
	if (d->ctx)
	{
		fz_drop_display_list(d->ctx, d->list);
		fz_drop_document(d->ctx, d->doc);
		fz_drop_context(d->ctx);
	}
	free(d);
}

extern void kk_install_fonts(fz_context *ctx);
extern fz_document_handler pdf_document_handler;

kk_doc *kk_doc_open(const char *path, int32_t *status)
{
	kk_doc *d = calloc(1, sizeof *d);
	fz_context *ctx;
	*status = KK_DAMAGED;
	if (!d)
		return NULL;
	d->alloc.user = d;
	d->alloc.malloc = kk_malloc;
	d->alloc.realloc = kk_realloc;
	d->alloc.free = kk_release;
	d->listed = -1;
	d->ctx = ctx = fz_new_context(&d->alloc, NULL, STORE);
	if (!ctx)
	{
		free(d);
		return NULL;
	}
	fz_set_warning_callback(ctx, quiet, NULL);
	fz_set_error_callback(ctx, quiet, NULL);
	fz_try(ctx)
	{
		kk_install_fonts(ctx);
		fz_register_document_handler(ctx, &pdf_document_handler);
		d->doc = fz_open_document(ctx, path);
		if (fz_needs_password(ctx, d->doc))
			*status = KK_PASSWORD;
		else
		{
			d->pages = fz_count_pages(ctx, d->doc);
			if (d->pages > 0)
				*status = KK_OK;
		}
	}
	fz_catch(ctx)
	{
		fz_ignore_error(ctx);
		*status = why(d, NULL);
	}
	if (*status != KK_OK)
	{
		kk_doc_close(d);
		return NULL;
	}
	return d;
}

int32_t kk_doc_pages(const kk_doc *d)
{
	return d->pages;
}

/* Reads a page into the list, unless it is there */
static int32_t load(kk_doc *d, int32_t number, kk_stop *stop)
{
	fz_context *ctx = d->ctx;
	fz_page *page = NULL;
	fz_device *dev = NULL;
	fz_display_list *list = NULL;
	int32_t result = KK_OK;
	if (number < 0 || number >= d->pages)
		return KK_DAMAGED;
	if (d->listed == number)
		return KK_OK;
	fz_drop_display_list(ctx, d->list);
	d->list = NULL;
	d->listed = -1;
	d->refused = 0;
	fz_var(page);
	fz_var(dev);
	fz_var(list);
	fz_var(result);
	fz_try(ctx)
	{
		fz_rect box;
		page = fz_load_page(ctx, d->doc, number);
		box = fz_bound_page(ctx, page);
		if (!(box.x1 - box.x0 >= 1 && box.y1 - box.y0 >= 1 && box.x1 - box.x0 <= 100000 && box.y1 - box.y0 <= 100000))
			fz_throw(ctx, FZ_ERROR_FORMAT, "no page");
		list = fz_new_display_list(ctx, box);
		dev = fz_new_list_device(ctx, list);
		fz_run_page(ctx, page, dev, fz_identity, stop ? &stop->cookie : NULL);
		fz_close_device(ctx, dev);
		if (stopped(stop))
			result = KK_STOPPED;
		else if (d->refused)
			result = KK_TOO_LARGE;
	}
	fz_always(ctx)
	{
		fz_drop_device(ctx, dev);
		fz_drop_page(ctx, page);
	}
	fz_catch(ctx)
	{
		fz_ignore_error(ctx);
		result = why(d, stop);
	}
	if (result == KK_OK)
	{
		d->list = list;
		d->listed = number;
	}
	else
		fz_drop_display_list(ctx, list);
	return result;
}

int32_t kk_doc_box(kk_doc *d, int32_t number, float box[4], kk_stop *stop)
{
	int32_t result = load(d, number, stop);
	if (result == KK_OK)
	{
		fz_rect r = fz_bound_display_list(d->ctx, d->list);
		box[0] = r.x0;
		box[1] = r.y0;
		box[2] = r.x1;
		box[3] = r.y1;
	}
	return result;
}

int32_t kk_doc_draw(kk_doc *d, int32_t number, float scale, float x, float y,
	uint8_t *out, uint32_t width, uint32_t height, kk_stop *stop)
{
	fz_context *ctx = d->ctx;
	fz_pixmap *pix = NULL;
	fz_device *dev = NULL;
	int32_t result;
	if (width == 0 || height == 0 || width > 4000 || height > 4000 || !(scale > 0 && scale < 1000))
		return KK_DAMAGED;
	result = load(d, number, stop);
	if (result != KK_OK)
		return result;
	d->refused = 0;
	fz_var(pix);
	fz_var(dev);
	fz_var(result);
	fz_try(ctx)
	{
		fz_matrix ctm = fz_concat(fz_translate(-x, -y), fz_scale(scale, scale));
		pix = fz_new_pixmap_with_data(ctx, fz_device_gray(ctx), width, height, NULL, 0, width, out);
		fz_clear_pixmap_with_value(ctx, pix, 255);
		dev = fz_new_draw_device(ctx, fz_identity, pix);
		fz_run_display_list(ctx, d->list, dev, ctm, fz_make_rect(0, 0, width, height),
			stop ? &stop->cookie : NULL);
		fz_close_device(ctx, dev);
		if (stopped(stop))
			result = KK_STOPPED;
		else if (d->refused)
			result = KK_TOO_LARGE;
	}
	fz_always(ctx)
	{
		fz_drop_device(ctx, dev);
		fz_drop_pixmap(ctx, pix);
	}
	fz_catch(ctx)
	{
		fz_ignore_error(ctx);
		result = why(d, stop);
	}
	return result;
}

static void write_contents(kk_doc *d, fz_buffer *to, fz_outline *entry, int depth, int *count)
{
	fz_context *ctx = d->ctx;
	for (; entry && *count < MAX_ENTRIES; entry = entry->next)
	{
		int page = -1;
		if (entry->page.page >= 0)
			page = fz_page_number_from_location(ctx, d->doc, entry->page);
		else if (entry->uri)
		{
			float x, y;
			fz_location at = fz_resolve_link(ctx, d->doc, entry->uri, &x, &y);
			if (at.page >= 0)
				page = fz_page_number_from_location(ctx, d->doc, at);
		}
		if (entry->title && page >= 0 && page < d->pages)
		{
			size_t length = strnlen(entry->title, MAX_TITLE);
			int i;
			fz_append_byte(ctx, to, depth + 1);
			for (i = 0; i < 4; i++)
				fz_append_byte(ctx, to, (page >> (8 * i)) & 255);
			fz_append_data(ctx, to, entry->title, length);
			fz_append_byte(ctx, to, 0);
			++*count;
		}
		if (depth + 1 < MAX_DEPTH)
			write_contents(d, to, entry->down, depth + 1, count);
	}
}

int32_t kk_doc_contents(kk_doc *d, uint8_t **out, size_t *length)
{
	fz_context *ctx = d->ctx;
	fz_outline *outline = NULL;
	fz_buffer *buffer = NULL;
	int32_t result = KK_DAMAGED;
	int count = 0;
	*out = NULL;
	*length = 0;
	d->refused = 0;
	fz_var(outline);
	fz_var(buffer);
	fz_var(result);
	fz_try(ctx)
	{
		unsigned char *data;
		size_t size;
		outline = fz_load_outline(ctx, d->doc);
		buffer = fz_new_buffer(ctx, 256);
		write_contents(d, buffer, outline, 0, &count);
		size = fz_buffer_storage(ctx, buffer, &data);
		*out = malloc(size ? size : 1);
		if (*out)
		{
			memcpy(*out, data, size);
			*length = size;
			result = KK_OK;
		}
	}
	fz_always(ctx)
	{
		fz_drop_outline(ctx, outline);
		fz_drop_buffer(ctx, buffer);
	}
	fz_catch(ctx)
	{
		fz_ignore_error(ctx);
		result = why(d, NULL);
	}
	return result;
}

void kk_doc_free(uint8_t *data)
{
	free(data);
}
