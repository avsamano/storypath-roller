//! Jobs for maintaining the repository:
//!
//!     cargo run -p tools -- wiki docs WIKI_FOLDER OWNER/REPO    build the wiki's pages from docs/
//!     cargo run -p tools -- pictures                            remake the pictures in docs/images

mod html;
mod pictures;
mod wiki;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["wiki", docs, wiki, repo] => wiki::build(Path::new(docs), Path::new(wiki), repo),
        ["pictures"] => pictures::make(),
        _ => Err("Use: wiki DOCS WIKI OWNER/REPO, or pictures".into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}
