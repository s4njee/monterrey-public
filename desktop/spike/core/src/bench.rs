//! Measurement helpers shared by the D0 prototypes, so both are timed the same way.

/// Watches the page: reports the first rendered page, then (when benchmarking)
/// turns pages and reports each turn's time.
pub const BENCH_SCRIPT: &str = r#"
(() => {
  const report = (what, extra = '') => fetch('monterrey://localhost/__bench/' + what + extra).catch(() => {});
  const frames = () => [...document.querySelectorAll('iframe')].filter((f) => f.style.visibility !== 'hidden');
  const frameText = () => [...document.querySelectorAll('iframe')].map((f) => { try { return f.contentDocument?.body?.innerText?.length ?? 0 } catch { return 0 } })
    .reduce((a, b) => Math.max(a, b), 0);
  // Where the book is: which chapter frame is showing and how far it's scrolled.
  const where = () => frames().map((f) => { try { return f.src + ':' + Math.round(f.contentDocument.scrollingElement.scrollLeft) + ':' + Math.round(f.contentDocument.scrollingElement.scrollTop) } catch { return '' } }).join('|');
  const comic = () => document.getElementById('page');
  const ready = () => comic() ? comic().complete && comic().naturalWidth > 0 : frameText() > 200;
  const frame = () => new Promise((r) => requestAnimationFrame(r));
  const wait = setInterval(async () => {
    if (!ready()) return;
    clearInterval(wait);
    report('first-page', '?ms=' + Math.round(performance.now()));
    await new Promise((r) => setTimeout(r, 800));
    // Past the cover and front matter (one-page files), into running text.
    for (let i = 0; i < (comic() ? 0 : 8); i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
      await new Promise((r) => setTimeout(r, 400));
    }
    const times = [];
    for (let i = 0; i < 20; i++) {
      const before = comic() ? comic().src : where();
      const t = performance.now();
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
      if (comic()) {
        while (!(comic().src !== before && comic().complete) && performance.now() - t < 3000) await frame();
      } else {
        // Changed, then steady for two frames (the turn animation has finished).
        let last = before, steady = 0;
        while (performance.now() - t < 3000) {
          await frame();
          const now = where();
          if (now !== before && now === last) { if (++steady >= 2) break } else steady = 0;
          last = now;
        }
      }
      times.push(performance.now() - t);
      await new Promise((r) => setTimeout(r, 120));
    }
    report('turns', '?ms=' + times.map((x) => x.toFixed(1)).join(','));
  }, 20);
})();
"#;

/// Resident memory of this process and all its descendants (WebKit's web and
/// network processes), in MB. Linux only, which is what the spike measures.
pub fn tree_rss_mb() -> f64 {
    let me = std::process::id();
    let mut parents = std::collections::HashMap::new();
    let mut rss = std::collections::HashMap::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        let ppid = stat.rsplit(')').next().and_then(|s| s.split_whitespace().nth(1)).and_then(|p| p.parse::<u32>().ok());
        let kb = std::fs::read_to_string(format!("/proc/{pid}/status")).ok().and_then(|s| {
            s.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        });
        if let (Some(ppid), Some(kb)) = (ppid, kb) {
            parents.insert(pid, ppid);
            rss.insert(pid, kb);
        }
    }
    let mut total = 0;
    for (&pid, &kb) in &rss {
        let mut p = pid;
        while p != 0 && p != me {
            p = *parents.get(&p).unwrap_or(&0);
        }
        if p == me {
            total += kb;
        }
    }
    total as f64 / 1024.0
}

/// Prints the JSON line for one report from BENCH_SCRIPT (`first-page?ms=…` or
/// `turns?ms=a,b,…`); exits after the turns.
pub fn report(what: &str, start: std::time::Instant) {
    let (kind, query) = what.split_once('?').unwrap_or((what, ""));
    match kind {
        "first-page" => first_page(start),
        "turns" => {
            let times: Vec<f64> = query.trim_start_matches("ms=").split(',').filter_map(|t| t.parse().ok()).collect();
            turns(&times);
        }
        _ => {}
    }
}

/// Prints time from process start to the first page, and memory.
pub fn first_page(start: std::time::Instant) {
    println!("{{\"first_page_ms\": {}, \"rss_mb\": {:.1}}}", start.elapsed().as_millis(), tree_rss_mb());
}

/// Prints page-turn times (ms) with median, p95 and memory, then exits.
pub fn turns(times: &[f64]) -> ! {
    let mut sorted = times.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p95 = sorted.get(((sorted.len() as f64) * 0.95) as usize).or(sorted.last()).copied().unwrap_or(0.0);
    println!(
        "{{\"turns_ms\": {:?}, \"turn_median_ms\": {:.1}, \"turn_p95_ms\": {:.1}, \"rss_after_turns_mb\": {:.1}}}",
        times,
        sorted.get(sorted.len() / 2).copied().unwrap_or(0.0),
        p95,
        tree_rss_mb()
    );
    std::process::exit(0);
}
