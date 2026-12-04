//! Times a library scan: `cargo run --release -p monterrey-core --example scan -- <folder>`
use monterrey_core::Store;

fn main() {
    let folder = std::env::args().nth(1).expect("usage: scan <folder>");
    let tmp = std::env::temp_dir().join(format!("monterrey-scan-{}", std::process::id()));
    let store = Store::open(tmp.join("data"), tmp.join("cache"));
    let t = std::time::Instant::now();
    let r = store.add_folder(std::path::Path::new(&folder)).expect("scan");
    let first = t.elapsed();
    let t = std::time::Instant::now();
    let again = store.scan_folder(&std::path::Path::new(&folder).canonicalize().unwrap());
    println!(
        "{} books in {:.2?} ({} failed); rescan of unchanged files: {:.2?} ({} books)",
        r.added,
        first,
        r.failed.len(),
        t.elapsed(),
        again.updated
    );
    if std::env::var_os("SCAN_DETAIL").is_some() {
        let mut slow: Vec<(std::time::Duration, String)> = store
            .books()
            .iter()
            .map(|b| {
                let t = std::time::Instant::now();
                let _ = store.add_file(&b.path, b.folder.as_deref());
                (t.elapsed(), b.path.display().to_string())
            })
            .collect();
        slow.sort();
        for (d, p) in slow.iter().rev().take(5) {
            println!("  {d:.2?} {p}");
        }
    }
    for (p, e) in &r.failed {
        println!("  failed: {}: {e}", p.display());
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
