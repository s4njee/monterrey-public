//! Prints each EPUB's manifest summary as JSON lines, for comparing with the
//! server's output: `cargo run -p spike-core --example dump -- <files or folders>`.
use std::path::PathBuf;

fn main() {
    let paths: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let lib = spike_core::Library::scan(&paths, None, std::env::temp_dir());
    for book in lib.books.iter().filter(|b| b.kind == spike_core::Kind::Epub) {
        match spike_core::Epub::open(&book.path) {
            Ok(e) => {
                let ro: Vec<&str> = e.manifest["readingOrder"].as_array().unwrap().iter().map(|l| l["href"].as_str().unwrap()).collect();
                println!("{}", serde_json::json!({
                    "path": book.path, "title": e.manifest["metadata"]["title"],
                    "readingOrder": ro, "total": e.positions["total"],
                    "toc": e.manifest["toc"].as_array().map(|t| t.len()),
                }));
            }
            Err(err) => println!("{}", serde_json::json!({"path": book.path, "error": err})),
        }
    }
}
