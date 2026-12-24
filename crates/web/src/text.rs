//! Escaping, encoding and the names of things

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub(crate) fn encode(text: &str) -> String {
    utf8_percent_encode(text, UNRESERVED).to_string()
}

pub(crate) fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

/// For the text and attributes of HTML and XML
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\t' | '\n' | '\r' => out.push(c),
            // XML has no place for these
            c if c < ' ' || matches!(c, '\u{FFFE}' | '\u{FFFF}') => {}
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// Year, month and day of a day counted from 1970, after Howard Hinnant
fn date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// Unix seconds as Atom wants them
pub(crate) fn timestamp(seconds: i64) -> String {
    let (y, m, d) = date(seconds.div_euclid(86_400));
    let t = seconds.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

pub(crate) fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// The name of an ISO 639 code, or the code itself
pub(crate) fn language(code: &str) -> &str {
    match code {
        "ara" | "ar" => "Arabic",
        "ben" | "bn" => "Bengali",
        "chi" | "zho" | "zh" => "Chinese",
        "dan" | "da" => "Danish",
        "dut" | "nld" | "nl" => "Dutch",
        "eng" | "en" => "English",
        "fas" | "per" | "fa" => "Persian",
        "fin" | "fi" => "Finnish",
        "fre" | "fra" | "fr" => "French",
        "ger" | "deu" | "de" => "German",
        "gre" | "ell" | "el" => "Greek",
        "grc" => "Ancient Greek",
        "guj" | "gu" => "Gujarati",
        "heb" | "he" => "Hebrew",
        "hin" | "hi" => "Hindi",
        "ind" | "id" => "Indonesian",
        "ita" | "it" => "Italian",
        "jpn" | "ja" => "Japanese",
        "kas" | "ks" => "Kashmiri",
        "kor" | "ko" => "Korean",
        "lat" | "la" => "Latin",
        "mal" | "ml" => "Malayalam",
        "mar" | "mr" => "Marathi",
        "may" | "msa" | "ms" => "Malay",
        "nor" | "no" => "Norwegian",
        "pan" | "pa" => "Punjabi",
        "pol" | "pl" => "Polish",
        "por" | "pt" => "Portuguese",
        "pus" | "ps" => "Pashto",
        "rus" | "ru" => "Russian",
        "san" | "sa" => "Sanskrit",
        "snd" | "sd" => "Sindhi",
        "spa" | "es" => "Spanish",
        "swa" | "sw" => "Swahili",
        "swe" | "sv" => "Swedish",
        "tam" | "ta" => "Tamil",
        "tel" | "te" => "Telugu",
        "tur" | "tr" => "Turkish",
        "urd" | "ur" => "Urdu",
        other => other,
    }
}

pub(crate) fn is_right_to_left(code: &str) -> bool {
    matches!(
        language(code),
        "Arabic" | "Hebrew" | "Kashmiri" | "Pashto" | "Persian" | "Sindhi" | "Urdu"
    )
}

/// What a file is called to a client. KOReader knows a format by the end of the
/// name first and by this type second.
pub(crate) fn media_type(format: &str) -> &'static str {
    match format {
        "epub" => "application/epub+zip",
        "kepub" => "application/kepub+zip",
        "pdf" => "application/pdf",
        "mobi" => "application/x-mobipocket-ebook",
        "azw" => "application/vnd.amazon.ebook",
        "azw3" => "application/x-mobi8-ebook",
        "kfx" => "application/vnd.amazon.kfx",
        "fb2" => "application/x-fictionbook+xml",
        "djvu" => "image/vnd.djvu",
        "cbz" => "application/vnd.comicbook+zip",
        "cbr" => "application/vnd.comicbook-rar",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        assert_eq!(timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(timestamp(951_827_696), "2000-02-29T12:34:56Z");
        assert_eq!(decode_base64("a2FzaGtvbDpwdw==").unwrap(), b"kashkol:pw");
        assert_eq!(decode_base64("!!"), None);
        assert_eq!(encode("اردو/a b"), "%D8%A7%D8%B1%D8%AF%D9%88%2Fa%20b");
        assert_eq!(escape("<a \"&'\u{1}>"), "&lt;a &quot;&amp;&#39;&gt;");
    }
}
