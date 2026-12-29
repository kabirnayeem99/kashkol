//! Makes the JavaScript that browsers need from the TypeScript in `scripts/`,
//! at every build. It is never saved in the repository. The types are checked
//! by `./check.sh typescript`; here they are only taken out.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};

/// The oldest JavaScript the pages must run with, as in `scripts/tsconfig.json`.
const TARGET: &str = "es2020";
const SCRIPTS: [&str; 2] = ["app", "reader"];

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    let made = PathBuf::from(env::var("OUT_DIR")?);
    for name in SCRIPTS {
        let script = format!("scripts/{name}.ts");
        println!("cargo:rerun-if-changed={script}");
        fs::write(
            made.join(format!("{name}.js")),
            javascript(Path::new(&script))?,
        )?;
    }
    Ok(())
}

fn javascript(script: &Path) -> Result<String, Box<dyn Error>> {
    let source = fs::read_to_string(script)?;
    let allocator = Allocator::default();
    // A script of the page, not a module
    let kind = SourceType::from_path(script)?.with_script(true);
    let parsed = Parser::new(&allocator, &source, kind).parse();
    if let Some(problem) = parsed.diagnostics.first() {
        return Err(format!("{}: {problem}", script.display()).into());
    }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new()
        .build(&program)
        .semantic
        .into_scoping();
    let options = TransformOptions::from_target(TARGET)?;
    let done =
        Transformer::new(&allocator, script, &options).build_with_scoping(scoping, &mut program);
    if let Some(problem) = done.diagnostics.first() {
        return Err(format!("{}: {problem}", script.display()).into());
    }
    Ok(Codegen::new().build(&program).code)
}
