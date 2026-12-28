/* SPDX-License-Identifier: AGPL-3.0-only
 * The fonts a PDF may name without holding them: URW's forms of the standard
 * fourteen, which come with MuPDF. They are part of the program and are read
 * only when a page asks for one. There is none for Bangla, Urdu, Chinese,
 * Japanese or Korean: such text shows only where the file holds its font.
 */
#include <mupdf/fitz.h>
#include <string.h>

#define FONT(name) \
	extern const unsigned char _binary_##name##_cff[]; \
	extern const unsigned int _binary_##name##_cff_size;
FONT(NimbusMonoPS_Regular)
FONT(NimbusMonoPS_Italic)
FONT(NimbusMonoPS_Bold)
FONT(NimbusMonoPS_BoldItalic)
FONT(NimbusSans_Regular)
FONT(NimbusSans_Italic)
FONT(NimbusSans_Bold)
FONT(NimbusSans_BoldItalic)
FONT(NimbusRoman_Regular)
FONT(NimbusRoman_Italic)
FONT(NimbusRoman_Bold)
FONT(NimbusRoman_BoldItalic)
FONT(StandardSymbolsPS)
FONT(Dingbats)

#define OF(name) { _binary_##name##_cff, &_binary_##name##_cff_size }
static const struct
{
	const unsigned char *data;
	const unsigned int *size;
} fonts[] = {
	OF(NimbusMonoPS_Regular), OF(NimbusMonoPS_Italic), OF(NimbusMonoPS_Bold), OF(NimbusMonoPS_BoldItalic),
	OF(NimbusSans_Regular), OF(NimbusSans_Italic), OF(NimbusSans_Bold), OF(NimbusSans_BoldItalic),
	OF(NimbusRoman_Regular), OF(NimbusRoman_Italic), OF(NimbusRoman_Bold), OF(NimbusRoman_BoldItalic),
	OF(StandardSymbolsPS), OF(Dingbats),
};

/* Whether a name holds a word, whatever its letters' case */
static int has(const char *name, const char *word)
{
	size_t n = strlen(word);
	for (; *name; name++)
		if (!fz_strncasecmp(name, word, n))
			return 1;
	return 0;
}

/* The font that stands in for `name` */
fz_font *kk_standard_font(fz_context *ctx, const char *name, int bold, int italic)
{
	int which;
	fz_font *font;
	bold = bold || has(name, "Bold");
	italic = italic || has(name, "Italic") || has(name, "Oblique");
	if (has(name, "Dingbat"))
		which = 13;
	else if (has(name, "Symbol"))
		which = 12;
	else
	{
		int family = 1;
		if (has(name, "Courier") || has(name, "Mono") || has(name, "Consol"))
			family = 0;
		else if ((has(name, "Times") || has(name, "Roman") || has(name, "Georgia") || has(name, "Garamond") ||
				has(name, "Serif")) && !has(name, "Sans"))
			family = 2;
		which = 4 * family + (bold ? 2 : 0) + (italic ? 1 : 0);
	}
	font = fz_new_font_from_memory(ctx, name, fonts[which].data, *fonts[which].size, 0, 0);
	font->flags.is_serif = which >= 8 && which < 12;
	return font;
}

static fz_font *load(fz_context *ctx, const char *name, int bold, int italic, int exact)
{
	(void)exact;
	return kk_standard_font(ctx, name, bold, italic);
}

/*
 * No Chinese, Japanese or Korean font comes with the program. A Latin one has
 * none of their signs, so such text that is not held in the file stays blank
 * instead of showing as other letters.
 */
static fz_font *load_cjk(fz_context *ctx, const char *name, int ordering, int serif)
{
	(void)ordering;
	(void)serif;
	return kk_standard_font(ctx, name, 0, 0);
}

void kk_install_fonts(fz_context *ctx)
{
	fz_install_load_system_font_funcs(ctx, load, load_cjk, NULL);
}
