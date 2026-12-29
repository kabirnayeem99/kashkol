use super::*;

fn style(s: &AppSettings, language: Language, book: &Appearance, dpi: u32) -> PageStyle {
    page_style(s, language, book, &PageStyle::default(), dpi)
}

#[test]
fn each_language_has_its_own_look() {
    let mut s = AppSettings::default();
    let none = Appearance::default();
    let en = style(&s, Language::of("en-GB"), &none, 300);
    assert_eq!((en.font.as_str(), en.font_size), ("Mutala", 40));
    let ur = style(&s, Language::of("urd"), &none, 300);
    assert_eq!((ur.font.as_str(), ur.font_size), ("Mutala Nastaliq", 44));
    let mut bangla = face(&s, Language::Bangla);
    bangla.size = 36;
    set_face(&mut s, Language::of("bn"), bangla);
    set_spacing(&mut s, Language::Bangla, Spacing::Loose);
    let bn = style(&s, Language::Bangla, &none, 300);
    assert_eq!((bn.font_size, bn.line_spacing), (51, 115));
    let en = style(&s, Language::English, &none, 300);
    assert_eq!((en.font_size, en.line_spacing), (40, 100));
    assert_eq!(style(&s, Language::English, &none, 150).font_size, 20);
}

#[test]
fn boldness_alignment_and_hyphenation_reach_the_engine() {
    let mut s = AppSettings::default();
    let none = Appearance::default();
    let plain = style(&s, Language::English, &none, 300);
    assert_eq!((plain.font_weight, plain.align), (400, Align::Justified));
    assert!(plain.hyphenation);
    s.boldness = 4;
    s.alignment = TextAlignment::Left;
    s.hyphenation = false;
    let changed = style(&s, Language::English, &none, 300);
    assert_eq!((changed.font_weight, changed.align), (600, Align::Left));
    assert!(!changed.hyphenation);
    let own = Appearance {
        font_weight: Some(0.5),
        alignment: Some(Alignment::Justified),
        hyphenation: Some(true),
        ..Appearance::default()
    };
    let book = style(&s, Language::English, &own, 300);
    assert_eq!((book.font_weight, book.align), (450, Align::Justified));
    assert!(book.hyphenation);
}

#[test]
fn the_fonts_old_names_mean_mutala_for_each_language_and_book() {
    for old in ["Kashkol Serif", "Literata"] {
        let mut s = AppSettings::default();
        (s.english_font, s.bangla_font, s.urdu_font) = (old.into(), old.into(), old.into());
        for language in [Language::English, Language::Bangla, Language::Urdu] {
            assert_eq!(face(&s, language).font, "Mutala", "{old}");
        }
        let book = Appearance {
            font_face: Some(old.into()),
            ..Appearance::default()
        };
        let urdu = choice(&AppSettings::default(), Language::Urdu, &book);
        assert_eq!(urdu.font, "Mutala", "{old}");
    }
}

#[test]
fn the_old_urdu_font_means_mutala_nastaliq_at_the_same_size_of_letters() {
    let mut s = AppSettings::default();
    (s.urdu_font, s.urdu_scale) = (OLD_URDU.into(), 140);
    let read = face(&s, Language::Urdu);
    assert_eq!((read.font.as_str(), read.scale), ("Mutala Nastaliq", 110));
    // What is saved back is not turned a second time.
    set_face(&mut s, Language::Urdu, read.clone());
    assert_eq!(face(&s, Language::Urdu), read);
    (s.urdu_font, s.urdu_scale) = (OLD_URDU.into(), 100);
    assert_eq!(face(&s, Language::Urdu).scale, 79);
    let book = Appearance {
        font_face: Some(OLD_URDU.into()),
        ..Appearance::default()
    };
    let chosen = choice(&AppSettings::default(), Language::Urdu, &book);
    assert_eq!(chosen.font, "Mutala Nastaliq");
}

#[test]
fn a_books_own_choices_come_before_the_settings() {
    let s = AppSettings::default();
    let book = Appearance {
        font_face: Some("A font Kashkol does not have".into()),
        font_size: Some(36.0),
        line_spacing: Some(112.0),
        side_margins: Some((10.0, 10.0)),
        ..Appearance::default()
    };
    let chosen = choice(&s, Language::English, &book);
    assert_eq!(chosen.font, "Mutala");
    assert_eq!((chosen.size, chosen.spacing, chosen.side), (36.0, 115, 40));
}

#[test]
fn the_book_decides_about_its_fonts_before_the_settings() {
    let mut s = AppSettings::default();
    let fonts = |s: &AppSettings, publisher_fonts| {
        let book = Appearance {
            publisher_fonts,
            ..Appearance::default()
        };
        style(s, Language::English, &book, 167).book_fonts
    };
    assert!(fonts(&s, None));
    assert!(!fonts(&s, Some(false)));
    s.book_fonts = false;
    assert!(!fonts(&s, None));
    assert!(fonts(&s, Some(true)));
    s.book_fonts = true;
    s.ignore_publisher_style = true;
    assert!(!fonts(&s, Some(true)));
}

#[test]
fn what_another_program_left_in_a_book_does_not_change_its_pages() {
    let s = AppSettings::default();
    // KOReader writes all of these into every book it opens
    let imported = Appearance {
        kerning: Some(1.0),
        gamma: Some(30.0),
        hinting: Some(0.0),
        word_spacing: Some((95.0, 75.0)),
        word_expansion: Some(15.0),
        top_margin: Some(15.0),
        bottom_margin: Some(15.0),
        same_margins: Some(false),
        ..Appearance::default()
    };
    let plain = style(&s, Language::English, &Appearance::default(), 300);
    assert_eq!(style(&s, Language::English, &imported, 300), plain);
    assert_eq!(
        (
            plain.kerning,
            plain.gamma,
            plain.hinting,
            plain.word_expansion
        ),
        (3, 15, 2, 0)
    );
    assert_eq!((plain.margin_y, plain.margin_bottom), (60, 4));
}

#[test]
fn what_the_sheet_sets_reaches_the_engine_from_a_book_and_from_the_defaults() {
    let values = [
        Value::Size(28.5),
        Value::Weight(0.25),
        Value::Spacing(103),
        Value::Side(72),
        Value::Top(80),
        Value::Bottom(90),
        Value::SameMargins(false),
        Value::Kerning(1),
        Value::Gamma(30),
        Value::Hinting(0),
        Value::WordSpacing(0),
        Value::Expansion(1),
    ];
    let mut book = Appearance::default();
    let mut s = AppSettings::default();
    for value in values {
        value.save_to_book(&mut book);
        value.save_as_default(&mut s, Language::English);
    }
    let own = style(&AppSettings::default(), Language::English, &book, 300);
    let default = style(&s, Language::English, &Appearance::default(), 300);
    assert_eq!(own, default);
    assert_eq!(
        (own.font_size, own.font_weight, own.line_spacing),
        (41, 425, 103)
    );
    assert_eq!(
        (own.margin_x, own.margin_y, own.margin_bottom),
        (72, 80, 34)
    );
    assert_eq!((own.kerning, own.gamma, own.hinting), (1, 30, 0));
    assert_eq!(
        (own.space_width, own.min_space, own.word_expansion),
        (75, 50, 5)
    );
    // Bangla is always shaped in full and never letter spaced
    let bangla = style(&AppSettings::default(), Language::Bangla, &book, 300);
    assert_eq!((bangla.kerning, bangla.word_expansion), (3, 0));
    // A whole step of size is the older setting's again
    Value::Size(30.0).save_as_default(&mut s, Language::English);
    assert_eq!(s.english_size, 30);
    assert!(!s.english_text.contains("size="));
    let chosen = choice(&s, Language::English, &Appearance::default());
    let mut saved = AppSettings::default();
    keep_as_defaults(&mut saved, Language::English, &chosen);
    assert_eq!(
        choice(&saved, Language::English, &Appearance::default()),
        chosen
    );
}

#[test]
fn a_languages_face_is_saved_under_the_names_it_had() {
    let mut settings = AppSettings::default();
    for (size, language) in (30..).zip(Language::ALL) {
        let face = Face {
            font: "Literata".into(),
            size,
            scale: size,
        };
        set_face(&mut settings, language, face);
    }
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("settings");
    settings.save(&file).expect("saved");
    let saved = std::fs::read_to_string(file).expect("read");
    for line in [
        "reading.en.size = 30\n",
        "reading.bn.size = 31\n",
        "reading.ur.size = 32\n",
        "reading.en.scale = 30\n",
        "reading.bn.scale = 31\n",
        "reading.ur.scale = 32\n",
    ] {
        assert!(saved.contains(line), "{line} in {saved}");
    }
}
