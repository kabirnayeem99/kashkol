//! `lookup <language> <word>` asks the real Wikipedia once for each of search,
//! summary and article, a second apart.

use kashkol_wiki::{Block, Cancel, Wikipedia};
use std::time::Duration;

fn main() -> kashkol_wiki::Result<()> {
    let mut args = std::env::args().skip(1);
    let language = args.next().unwrap_or_else(|| "en".to_owned());
    let word = args.next().unwrap_or_else(|| "river".to_owned());
    let wikipedia = Wikipedia::new("0.1.0");
    let cancel = Cancel::default();

    let found = wikipedia.search(&word, &language, &cancel)?;
    println!("search: {} {} matches", found.language, found.matches.len());
    for m in &found.matches {
        println!("  {} | {}", m.title, m.description);
    }
    std::thread::sleep(Duration::from_secs(1));
    let summary = wikipedia.summary(&found.language, &found.matches[0].title, &cancel)?;
    println!(
        "summary: {}",
        summary.text.chars().take(100).collect::<String>()
    );
    std::thread::sleep(Duration::from_secs(1));
    let article = wikipedia.article(&found.language, &summary.title, &cancel)?;
    let count = |f: fn(&Block) -> bool| article.blocks.iter().filter(|b| f(b)).count();
    println!(
        "article: {} blocks, {} headings, {} items, {} tables left out",
        article.blocks.len(),
        count(|b| matches!(b, Block::Heading { .. })),
        count(|b| matches!(b, Block::Item { .. })),
        count(|b| matches!(b, Block::Table)),
    );
    for block in article.blocks.iter().take(5) {
        let text = format!("{block:?}");
        println!("  {}", text.chars().take(100).collect::<String>());
    }
    Ok(())
}
