use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, cover, output] = args.as_slice() else {
        return Err("Usage: pdf_cover IN.pdf COVER OUT.pdf".into());
    };
    let cover = std::fs::read(cover)?;
    kashkol_tools::insert_pdf_cover(Path::new(input), &cover, Path::new(output))?;
    println!("{}", kashkol_tools::pdf_page_count(Path::new(output))?);
    Ok(())
}
