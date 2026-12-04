//! Comic archives: CBZ (zip) and CBR (RAR). Pages are listed in natural order
//! ("2" before "10"), skipping `__MACOSX` and dotfiles. ComicInfo.xml supplies
//! title, series, credits, reading direction and the front cover.
//!
//! RAR archives are often solid (each file depends on the previous ones), so a
//! CBR is extracted once, in page order, to a cache folder by a background
//! thread; a page request waits only until that page is out.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::model::{Kind, PageInfo};
use crate::util::{attrs, entity, natural_key, plain_text};

pub fn is_image(name: &str) -> bool {
    let lower = name.to_lowercase();
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    !lower.contains("__macosx")
        && !base.starts_with('.')
        && [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif", ".bmp"].iter().any(|e| lower.ends_with(e))
}

/// What ComicInfo.xml says (all optional).
#[derive(Default, Debug)]
pub struct ComicInfo {
    pub title: String,
    pub series: String,
    pub number: String,
    pub summary: String,
    pub writer: String,
    pub penciller: String,
    pub year: Option<i64>,
    pub language: String,
    pub publisher: String,
    pub manga: String,
    /// Index of the FrontCover page, if marked.
    pub front_cover: Option<usize>,
}

impl ComicInfo {
    pub fn parse(xml: &str) -> Self {
        let mut info = ComicInfo::default();
        let mut reader = Reader::from_str(xml);
        let mut field: Option<String> = None;
        let mut text = String::new();
        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    field = Some(String::from_utf8_lossy(e.local_name().as_ref()).into_owned());
                    text.clear();
                    page_element(&e, &mut info);
                }
                Ok(Event::Empty(e)) => page_element(&e, &mut info),
                Ok(Event::Text(t)) => text.push_str(&t.decode().unwrap_or_default()),
                Ok(Event::GeneralRef(r)) => text.push_str(&entity(&r)),
                Ok(Event::End(_)) => {
                    let value = text.trim().to_string();
                    match field.take().as_deref() {
                        Some("Title") => info.title = value,
                        Some("Series") => info.series = value,
                        Some("Number") => info.number = value,
                        Some("Summary") => info.summary = plain_text(&value),
                        Some("Writer") => info.writer = value,
                        Some("Penciller") => info.penciller = value,
                        Some("Year") => info.year = value.parse().ok().filter(|y| *y > 0),
                        Some("LanguageISO") => info.language = value,
                        Some("Publisher") => info.publisher = value,
                        Some("Manga") => info.manga = value,
                        _ => {}
                    }
                    text.clear();
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        info
    }

    pub fn right_to_left(&self) -> bool {
        self.manga.eq_ignore_ascii_case("YesAndRightToLeft")
    }
}

fn page_element(e: &quick_xml::events::BytesStart, info: &mut ComicInfo) {
    if e.local_name().as_ref() == b"Page" {
        let a = attrs(e);
        if a.get("Type").is_some_and(|t| t == "FrontCover") && info.front_cover.is_none() {
            info.front_cover = a.get("Image").and_then(|i| i.parse().ok());
        }
    }
}

/// Library metadata read from an archive at scan time.
pub struct Scanned {
    pub pages: Vec<PageInfo>,
    pub info: Option<ComicInfo>,
    pub cover: Option<Vec<u8>>,
}

/// Lists pages, reads ComicInfo.xml and the cover page. For a CBZ, each page's
/// size comes from its image header; a CBR's sizes are left at 0 (unknown) to
/// avoid decompressing the whole archive.
pub fn scan(path: &Path, kind: Kind) -> Result<Scanned, String> {
    match kind {
        Kind::Cbz => {
            let mut zip =
                zip::ZipArchive::new(File::open(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let mut names: Vec<String> = zip.file_names().filter(|n| is_image(n)).map(String::from).collect();
            names.sort_by_key(|n| natural_key(n));
            if names.is_empty() {
                return Err("no images in archive".into());
            }
            let info = zip_text(&mut zip, "ComicInfo.xml").map(|x| ComicInfo::parse(&x));
            let mut pages = Vec::with_capacity(names.len());
            for name in &names {
                let (width, height) = zip.by_name(name).ok().and_then(header_size).unwrap_or((0, 0));
                pages.push(PageInfo { name: name.clone(), width, height });
            }
            let cover_at = info.as_ref().and_then(|i| i.front_cover).filter(|i| *i < names.len()).unwrap_or(0);
            let cover = zip.by_name(&names[cover_at]).ok().and_then(|mut f| {
                let mut body = Vec::new();
                f.read_to_end(&mut body).ok().map(|_| body)
            });
            Ok(Scanned { pages, info, cover })
        }
        Kind::Cbr => {
            let listing = unrar::Archive::new(path).open_for_listing().map_err(|e| e.to_string())?;
            let mut names: Vec<String> = Vec::new();
            let mut has_info = false;
            for h in listing.flatten() {
                let name = h.filename.to_string_lossy().into_owned();
                if h.is_file() && is_image(&name) {
                    names.push(name);
                } else if name.rsplit(['/', '\\']).next().is_some_and(|b| b.eq_ignore_ascii_case("ComicInfo.xml")) {
                    has_info = true;
                }
            }
            names.sort_by_key(|n| natural_key(n));
            if names.is_empty() {
                return Err("no images in archive".into());
            }
            // One pass in archive order: ComicInfo.xml (if any) and the first page.
            let mut info = None;
            let mut first: Option<(String, Vec<u8>)> = None;
            let wanted = names[0].clone();
            let mut archive = unrar::Archive::new(path).open_for_processing().map_err(|e| e.to_string())?;
            while let Ok(Some(header)) = archive.read_header() {
                let name = header.entry().filename.to_string_lossy().into_owned();
                let is_info = name.rsplit(['/', '\\']).next().is_some_and(|b| b.eq_ignore_ascii_case("ComicInfo.xml"));
                archive = if name == wanted || is_info {
                    match header.read() {
                        Ok((data, rest)) => {
                            if is_info {
                                info = Some(ComicInfo::parse(&String::from_utf8_lossy(&data)));
                            } else {
                                first = Some((name, data));
                            }
                            rest
                        }
                        Err(_) => break,
                    }
                } else {
                    match header.skip() {
                        Ok(rest) => rest,
                        Err(_) => break,
                    }
                };
                if first.is_some() && (info.is_some() || !has_info) {
                    break;
                }
            }
            let mut pages: Vec<PageInfo> =
                names.into_iter().map(|name| PageInfo { name, width: 0, height: 0 }).collect();
            if let Some((_, data)) = &first
                && let Ok(size) = imagesize::blob_size(data)
            {
                pages[0].width = size.width as u32;
                pages[0].height = size.height as u32;
            }
            Ok(Scanned { pages, info, cover: first.map(|(_, d)| d) })
        }
        Kind::Epub | Kind::Pdf => Err("not a comic".into()),
    }
}

fn zip_text(zip: &mut zip::ZipArchive<File>, base: &str) -> Option<String> {
    let name =
        zip.file_names().find(|n| n.rsplit('/').next().is_some_and(|b| b.eq_ignore_ascii_case(base)))?.to_string();
    let mut f = zip.by_name(&name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

/// An image's size from the first bytes of its (decompressed) data.
fn header_size(mut f: impl Read) -> Option<(u32, u32)> {
    let mut head = Vec::with_capacity(64 << 10);
    f.by_ref().take(64 << 10).read_to_end(&mut head).ok()?;
    let size = imagesize::blob_size(&head).ok()?;
    Some((size.width as u32, size.height as u32))
}

/// An open comic, for reading pages.
pub struct Comic {
    pub names: Vec<String>,
    source: Source,
}

enum Source {
    Zip(PathBuf),
    /// Extracted in page order by a background thread; `done[i]` once page i is on disk.
    Rar {
        dir: PathBuf,
        done: Arc<(Mutex<Vec<bool>>, Condvar)>,
    },
}

impl Comic {
    /// Opens a comic whose pages the library already lists. A CBR's pages are
    /// extracted to `cache` (a folder for this book).
    pub fn open(path: &Path, kind: Kind, names: Vec<String>, cache: &Path) -> Result<Self, String> {
        match kind {
            Kind::Cbz => Ok(Self { names, source: Source::Zip(path.to_path_buf()) }),
            Kind::Cbr => {
                fs::create_dir_all(cache).map_err(|e| e.to_string())?;
                // Reuse a complete earlier extraction.
                let complete = cache.join("complete");
                let already = complete.is_file();
                let done = Arc::new((Mutex::new(vec![already; names.len()]), Condvar::new()));
                if !already {
                    let (path, order, flags, out) =
                        (path.to_path_buf(), names.clone(), done.clone(), cache.to_path_buf());
                    std::thread::spawn(move || extract_rar(&path, &order, &flags, &out));
                }
                Ok(Self { names, source: Source::Rar { dir: cache.to_path_buf(), done } })
            }
            Kind::Epub | Kind::Pdf => Err("not a comic".into()),
        }
    }

    /// Page `n` (0-based): its name and bytes.
    pub fn page(&self, n: usize) -> Option<(String, Vec<u8>)> {
        let name = self.names.get(n)?.clone();
        match &self.source {
            Source::Zip(path) => {
                let mut zip = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
                let mut f = zip.by_name(&name).ok()?;
                let mut body = Vec::with_capacity(f.size() as usize);
                f.read_to_end(&mut body).ok()?;
                Some((name, body))
            }
            Source::Rar { dir, done } => {
                let (lock, cv) = &**done;
                let mut d = lock.lock().ok()?;
                while !d[n] {
                    let (next, timeout) = cv.wait_timeout(d, Duration::from_secs(60)).ok()?;
                    if timeout.timed_out() && !next[n] {
                        return None;
                    }
                    d = next;
                }
                drop(d);
                fs::read(dir.join(n.to_string())).ok().map(|b| (name, b))
            }
        }
    }
}

/// Solid RAR: one sequential pass, writing pages as they come out.
fn extract_rar(path: &Path, order: &[String], flags: &(Mutex<Vec<bool>>, Condvar), out: &Path) {
    let index: HashMap<&str, usize> = order.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
    let mut complete = false;
    if let Ok(mut archive) = unrar::Archive::new(path).open_for_processing() {
        complete = true;
        loop {
            let header = match archive.read_header() {
                Ok(Some(h)) => h,
                Ok(None) => break,
                Err(_) => {
                    complete = false;
                    break;
                }
            };
            let name = header.entry().filename.to_string_lossy().into_owned();
            archive = match index.get(name.as_str()) {
                Some(&i) => match header.read() {
                    Ok((data, rest)) => {
                        let tmp = out.join(format!("{i}.tmp"));
                        if fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, out.join(i.to_string()))).is_err() {
                            complete = false;
                        }
                        let (lock, cv) = flags;
                        if let Ok(mut d) = lock.lock() {
                            d[i] = true;
                        }
                        cv.notify_all();
                        rest
                    }
                    Err(_) => {
                        complete = false;
                        break;
                    }
                },
                None => match header.skip() {
                    Ok(rest) => rest,
                    Err(_) => {
                        complete = false;
                        break;
                    }
                },
            };
        }
    }
    if complete {
        let _ = fs::write(out.join("complete"), b"");
    }
    // Wake anyone waiting on a page that never came.
    let (lock, cv) = flags;
    if let Ok(mut d) = lock.lock() {
        d.iter_mut().for_each(|v| *v = true);
    }
    cv.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comic_info() {
        let info = ComicInfo::parse(
            r#"<ComicInfo><Title>Rise</Title><Series>Akira</Series><Number>1</Number><Manga>YesAndRightToLeft</Manga>
            <Pages><Page Image="0" Type="InnerCover"/><Page Image="2" Type="FrontCover"/></Pages></ComicInfo>"#,
        );
        assert_eq!(info.title, "Rise");
        assert_eq!(info.series, "Akira");
        assert!(info.right_to_left());
        assert_eq!(info.front_cover, Some(2));
    }

    #[test]
    fn images() {
        assert!(is_image("a/01.JPG"));
        assert!(!is_image("__MACOSX/._01.jpg"));
        assert!(!is_image("ComicInfo.xml"));
    }
}
