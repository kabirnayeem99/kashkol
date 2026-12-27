//! The cleaning against KOReader's own Lua. Runs only with `KOREADER_DIR`
//! naming a KOReader folder, and needs `luajit`.

use std::io::Write;
use std::process::{Command, Stdio};

/// Loads the three functions from KOReader's files, then answers one selection
/// per zero-terminated record.
const SCRIPT: &str = r#"
local dir = ...
local function read(path) return assert(io.open(dir .. path, "rb")):read("*a") end
local function cut(source, head)
    local from = assert(source:find("\n" .. head, 1, true))
    local _, to = source:find("\nend\n", from, true)
    return source:sub(from, to)
end
local util_lua = read("/frontend/util.lua")
util = {}
assert(loadstring(cut(util_lua, "function util.stripPunctuation")))()
assert(loadstring(cut(util_lua, "function util.cleanupSelectedText")))()
ReaderDictionary = {}
local reader = read("/frontend/apps/reader/modules/readerdictionary.lua")
local source = cut(reader, "function ReaderDictionary:cleanSelection"):gsub("\\u{(%x+)}", function(hex)
    local n = tonumber(hex, 16)
    if n < 0x800 then
        return string.format("\\%d\\%d", 192 + math.floor(n / 64), 128 + n % 64)
    end
    return string.format("\\%d\\%d\\%d", 224 + math.floor(n / 4096), 128 + math.floor(n / 64) % 64, 128 + n % 64)
end)
assert(loadstring(source))()
for text in io.read("*a"):gmatch("([^%z]*)%z") do
    local cleaned = ReaderDictionary:cleanSelection(util.cleanupSelectedText(text))
    io.write((cleaned:gsub("\n", " ")), "\0")
end
"#;

#[test]
fn cleans_as_koreader_does() {
    let Some(dir) = std::env::var_os("KOREADER_DIR") else {
        return;
    };
    // Without the few characters this crate treats further than KOReader does.
    let pieces = [
        "a", "B", "s", "l", "q", "u", "Qu", "'", "'s", "’", "“", "”", " ", "  ", "\n", "\t",
        "\u{a0}", ".", ",", "-", "‐", "—", "…", "(", ")", "!", "?", "·", "|", "↑", "ˈ", "ˌ",
        "\u{200c}", "\u{200d}", "é", "کتاب", "বই", "7",
    ];
    let mut seed = 1_u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };
    let selections: Vec<String> = (0..20_000)
        .map(|_| (0..next(9)).map(|_| pieces[next(pieces.len())]).collect())
        .collect();
    let script = std::env::temp_dir().join(format!("clean-{}.lua", std::process::id()));
    std::fs::write(&script, SCRIPT).unwrap();
    let mut child = Command::new("luajit")
        .arg(&script)
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("luajit");
    let input: String = selections.iter().map(|s| format!("{s}\0")).collect();
    let mut stdin = child.stdin.take().unwrap();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    std::fs::remove_file(script).unwrap();
    assert!(output.status.success());
    let answers: Vec<&str> = std::str::from_utf8(&output.stdout)
        .unwrap()
        .split_terminator('\0')
        .collect();
    assert_eq!(answers.len(), selections.len());
    for (selected, theirs) in selections.iter().zip(answers) {
        // KOReader can leave two spaces where it removed what stood between.
        let theirs = theirs
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let ours = kashkol_lookup::clean(selected);
        let ours = ours.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(ours, theirs, "{selected:?}");
    }
}
