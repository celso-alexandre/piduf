//! Runs every file of tests/corpus through opening, the preview sheet and the checks before printing.
//! Each file gets a process of its own, with a limit on time and memory, so a crash or a hang is a result too.
use crate::compare::SCALE;
use crate::cups;
use crate::pdf::{Document, Doubt, OpenError, Picture};
use crate::sheet::{self, Paper, Plan, Scale, Watch};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Bugs still open: file, the kinds of step that fail, cause. Any other step failing is an error, and so is one
/// of these passing, so a line goes away with its bug. All of them are in ISSUES.md.
const KNOWN: &[(&str, &[&str], &str)] = &[
    ("box-crop-beyond", &["size", "marks", "screen", "gs", "reader", "sheet", "sheet-pdftoppm", "sheet-gs", "scale"], "Poppler drops a CropBox larger than the MediaBox instead of taking the common part"),
    ("art-layers", &["marks", "screen", "gs", "reader", "sheet", "sheet-pdftoppm", "sheet-gs"], "Poppler does not apply the print and screen states of layers"),
];

/// "sheet fit 90" is of the kind "sheet".
fn kind(step: &str) -> &str {
    step.split(' ').next().unwrap_or(step)
}

#[derive(Deserialize)]
struct Entry {
    file: String,
    group: String,
    count: usize,
    pages: Vec<Expected>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    expect: String,
    /// What the warning before printing must be about, when `expect` is "warn".
    #[serde(default)]
    why: String,
    #[serde(default)]
    slow: bool,
    /// Relies on fonts of the computer, which each program picks its own way.
    #[serde(default)]
    substitute: bool,
}

#[derive(Deserialize)]
struct Expected {
    page: usize,
    size: (f64, f64),
    marks: Vec<Mark>,
    screen: Option<Vec<Mark>>,
}

/// A point from the top left of the page as seen, the colour there, and how far off it may be.
#[derive(Deserialize, Clone)]
#[serde(untagged)]
enum Mark {
    Loose(f64, f64, String, u8),
    Plain(f64, f64, String),
}

impl Mark {
    fn looser(&self, least: u8) -> Mark {
        let (Mark::Loose(x, y, c, _) | Mark::Plain(x, y, c)) = self;
        Mark::Loose(*x, *y, c.clone(), self.parts().3.max(least))
    }

    fn parts(&self) -> (f64, f64, [u8; 3], u8) {
        let (x, y, colour, off) = match self {
            Mark::Loose(x, y, c, off) => (*x, *y, c, *off),
            Mark::Plain(x, y, c) => (*x, *y, c, 24),
        };
        let v = u32::from_str_radix(colour, 16).unwrap();
        (x, y, [v as u8, (v >> 8) as u8, (v >> 16) as u8], off)
    }
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus")
}

fn index() -> Vec<Entry> {
    serde_json::from_slice(&std::fs::read(folder().join("index.json")).unwrap()).unwrap()
}

fn a4() -> Paper {
    Paper { key: "A4".into(), width: 595.28, height: 841.89, left: 8.5, right: 8.5, top: 8.5, bottom: 8.5 }
}

/// Looks for each mark where `place` says it is, one pixel around allowed. None: outside the picture.
fn wrong_marks(p: &Picture, marks: &[Mark], place: impl Fn(f64, f64) -> Option<(f64, f64)>) -> Result<(), String> {
    let (mut wrong, mut seen) = (Vec::new(), 0);
    for mark in marks {
        let (x, y, colour, off) = mark.parts();
        let Some((px, py)) = place(x, y) else { continue };
        let near = |v: f64, most: usize| (v as usize).saturating_sub(1)..=(v as usize + 1).min(most - 1);
        seen += 1;
        let good = near(py, p.height).any(|j| near(px, p.width).any(|i| (0..3).all(|c| p.data[(j * p.width + i) * 4 + c].abs_diff(colour[c]) <= off)));
        if !good {
            let at = (py as usize).min(p.height - 1) * p.width + (px as usize).min(p.width - 1);
            let [b, g, r] = [0, 1, 2].map(|c| p.data[at * 4 + c]);
            wrong.push(format!("{x:.0},{y:.0} is {r:02x}{g:02x}{b:02x}, not {:02x}{:02x}{:02x}", colour[2], colour[1], colour[0]));
        }
    }
    if seen == 0 {
        return Err("no mark fell on the paper".into());
    }
    if wrong.is_empty() { Ok(()) } else { Err(format!("{} of {seen} marks: {}", wrong.len(), wrong[..wrong.len().min(3)].join("; "))) }
}

/// Where a point of the page lands on A4, worked out apart from the program: lying pages get a quarter
/// turn to the left, `clockwise` turns it back to the right, and the page sits in the middle.
fn on_paper(size: (f64, f64), scale: Scale, clockwise: u32, x: f64, y: f64) -> (f64, f64) {
    let (w, h) = size;
    let lying = w > h + 0.5;
    let quarters = (4 - clockwise / 90 % 4 + lying as u32) % 4;
    let (sw, sh) = if quarters % 2 == 1 { (h, w) } else { (w, h) };
    let k = if scale == Scale::Fit { ((595.28 - 17.0) / sw).min((841.89 - 17.0) / sh) } else { 1.0 };
    let (dx, dy) = ((x - w / 2.0) * k, (y - h / 2.0) * k);
    let (dx, dy) = match quarters {
        0 => (dx, dy),
        1 => (dy, -dx),
        2 => (-dx, -dy),
        _ => (-dy, dx),
    };
    (595.28 / 2.0 + dx, 841.89 / 2.0 + dy)
}

fn parse_ppm(data: &[u8]) -> Option<Picture> {
    let (mut at, mut head) = (0, Vec::new());
    while head.len() < 4 {
        while data.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        if data[at] == b'#' {
            at += data[at..].iter().position(|b| *b == b'\n')?;
            continue;
        }
        let end = at + data[at..].iter().position(|b| b.is_ascii_whitespace())?;
        head.push(std::str::from_utf8(&data[at..end]).ok()?);
        at = end;
    }
    let (width, height) = (head[1].parse().ok()?, head[2].parse().ok()?);
    let body = data.get(at + 1..at + 1 + width * height * 3)?;
    (head[0] == "P6").then(|| Picture { width, height, data: body.chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 255]).collect() })
}

/// The same page from another program: Poppler's other backend, or Ghostscript, which shares no code with it.
fn other(tool: &str, file: &Path, password: Option<&str>, page: usize, scale: f64) -> Result<Picture, String> {
    let (n, dpi) = ((page + 1).to_string(), format!("{:.4}", scale * 72.0));
    let mut command = Command::new(tool);
    if tool == "gs" {
        command.args(["-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-dUseCropBox", "-dPrinted=true", "-sDEVICE=ppmraw", "-dTextAlphaBits=4", "-dGraphicsAlphaBits=4"]);
        command.args([format!("-r{dpi}"), format!("-dFirstPage={n}"), format!("-dLastPage={n}"), format!("-sPDFPassword={}", password.unwrap_or(""))]);
        command.args(["-sOutputFile=%stdout", "-sstdout=%stderr"]).arg(file);
    } else {
        command.args(["-cropbox", "-r", &dpi, "-f", &n, "-l", &n, "-upw", password.unwrap_or("")]).arg(file);
    }
    let out = command.stderr(Stdio::null()).output().map_err(|e| format!("needs {tool}: {e}"))?;
    parse_ppm(&out.stdout).ok_or_else(|| format!("{tool} drew nothing"))
}

/// Largest difference between the mean colours of 3 mm squares. Thin lines and letters shaped a
/// little differently pass; a missing, moved or recoloured part does not.
fn apart(a: &Picture, b: &Picture) -> Result<(), String> {
    const SIDE: usize = 12;
    const MOST: u32 = 45;
    if a.width.abs_diff(b.width) > 2 || a.height.abs_diff(b.height) > 2 {
        return Err(format!("{} x {} pixels against {} x {}", a.width, a.height, b.width, b.height));
    }
    let (w, h) = (a.width.min(b.width), a.height.min(b.height));
    let mean = |p: &Picture, x: usize, y: usize, c: usize| {
        let sum: u32 = (y..y + SIDE).flat_map(|j| (x..x + SIDE).map(move |i| (i, j))).map(|(i, j)| p.data[(j * p.width + i) * 4 + c] as u32).sum();
        sum / (SIDE * SIDE) as u32
    };
    let mut worst = (0, 0, 0);
    for y in (0..h.saturating_sub(SIDE)).step_by(SIDE) {
        for x in (0..w.saturating_sub(SIDE)).step_by(SIDE) {
            for c in 0..3 {
                worst = worst.max((mean(a, x, y, c).abs_diff(mean(b, x, y, c)), x, y));
            }
        }
    }
    if worst.0 > MOST { Err(format!("{} levels apart at pixel {},{}", worst.0, worst.1, worst.2)) } else { Ok(()) }
}

struct Log(Vec<(String, String)>);

impl Log {
    fn note(&mut self, step: &str, result: Result<(), String>) {
        if let Err(e) = result {
            self.0.push((step.into(), e));
        }
    }
}

/// `full` tries every scale in every turn; without it, the turns are tried at 100% only.
fn examine(entry: &Entry, work: &Path, full: bool, log: &mut Log) {
    let file = folder().join("pdf").join(format!("{}.pdf", entry.file));
    let password = entry.password.as_deref();
    if password.is_some() {
        for wrong in [None, Some("errada")] {
            log.note("password", if matches!(Document::open(&file, wrong), Err(OpenError::Password)) { Ok(()) } else { Err(format!("opened with {wrong:?}")) });
        }
    }
    let doc = match Document::open(&file, password) {
        Ok(d) => d,
        Err(OpenError::Broken(text)) if ["error", "either"].contains(&entry.expect.as_str()) => {
            println!("@message {text}");
            let foreign = ["document", "damaged", "error", "invalid", "file"].iter().any(|w| text.to_lowercase().contains(w));
            return log.note("message", if text.trim().is_empty() || foreign { Err(format!("not a message in Portuguese: {text}")) } else { Ok(()) });
        }
        Err(e) => return log.note("open", Err(format!("{e:?}"))),
    };
    if entry.expect == "error" {
        let (sizes, out, paper) = (doc.sizes.clone(), work.join("sheet.pdf"), a4());
        let pages: Vec<usize> = (0..sizes.len()).collect();
        let printed = sheet::build(&doc, &out, &pages, &paper, Scale::Actual, 0).and_then(|r| {
            let places = r.iter().map(|r| r.place).collect();
            sheet::check(&Plan { source: std::sync::Arc::new(doc), paper: (paper.width, paper.height), places }, &out, &Watch::NOBODY).map_err(|e| e.to_string())
        });
        return log.note("refuse", Err(format!("opened with pages {sizes:?}; the check before printing says {printed:?}")));
    }
    if entry.expect == "warn" {
        let wanted = if entry.why == "size" { Doubt::NoSize } else { Doubt::Damaged };
        let doc = std::sync::Arc::new(doc);
        let (out, paper) = (work.join("sheet.pdf"), a4());
        let places = match sheet::build(&doc, &out, &[0], &paper, Scale::Actual, 0) {
            Ok(r) => r.iter().map(|r| r.place).collect(),
            Err(e) => return log.note("build", Err(e)),
        };
        let checked = sheet::check(&Plan { source: doc.clone(), paper: (paper.width, paper.height), places }, &out, &Watch::NOBODY);
        let notes: Vec<_> = sheet::notes(&doc, [0]).into_iter().map(|n| (n.kind, n.pages)).collect();
        return log.note("warn", if notes == [(wanted, vec![1])] { Ok(()) } else { Err(format!("{notes:?}; the check before printing says {checked:?}")) });
    }
    if doc.sizes.len() != entry.count {
        return log.note("count", Err(format!("{} pages, not {}", doc.sizes.len(), entry.count)));
    }
    for e in &entry.pages {
        let (w, h) = doc.sizes[e.page];
        let right = (w - e.size.0).abs() < 0.02 && (h - e.size.1).abs() < 0.02;
        log.note("size", if right { Ok(()) } else { Err(format!("page {} is {w:.2} x {h:.2}, not {:.2} x {:.2}", e.page + 1, e.size.0, e.size.1)) });
        // Large pages are drawn smaller, within what a screen would show.
        let scale = SCALE.min(1700.0 / e.size.0.max(e.size.1));
        let Some(print) = doc.raster(e.page, scale, true) else { return log.note("draw", Err("no picture".into())) };
        let fits = |p: &Picture| { let (w, h) = (p.width as f64 / e.size.0, p.height as f64 / e.size.1); move |x: f64, y: f64| Some((x * w, y * h)) };
        log.note("marks", wrong_marks(&print, &e.marks, fits(&print)));
        if let Some(screen) = doc.raster(e.page, scale, false) {
            log.note("screen", wrong_marks(&screen, e.screen.as_ref().unwrap_or(&e.marks), fits(&screen)));
        }
        if e.page > 12 || entry.substitute || entry.group == "broken" {
            continue;
        }
        match other("gs", &file, password, e.page, scale) {
            Ok(p) => {
                log.note("gs-marks", wrong_marks(&p, &e.marks, fits(&p)));
                log.note("gs", apart(&print, &p));
            }
            Err(e) => log.note("gs", Err(e)),
        }
    }

    let key = crate::store::put("doc", doc);
    let source = crate::store::get(&key).unwrap();
    for e in &entry.pages {
        for width in if full { &[900, 3000][..] } else { &[900] } {
            let shown = crate::entry::render_page(&format!("{key}/{}/", e.page), *width);
            let p = Picture { width: shown.width as usize, height: shown.height as usize, data: shown.data };
            let (sx, sy) = (p.width as f64 / e.size.0, p.height as f64 / e.size.1);
            let result = if p.data.is_empty() { Err(format!("nothing to show at {width} pixels")) } else { wrong_marks(&p, e.screen.as_ref().unwrap_or(&e.marks), |x, y| Some((x * sx, y * sy))) };
            log.note("reader", result);
        }
    }
    let long = entry.count > 12;
    let pages: Vec<usize> = if long && !full { entry.pages.iter().map(|e| e.page).collect() } else { (0..entry.count).collect() };
    let paper = a4();
    let out = work.join("sheet.pdf");
    for scale in [Scale::Actual, Scale::Fit] {
        for turn in [0, 90, 180, 270] {
            if turn > 0 && ((!full && scale == Scale::Fit) || (full && long)) {
                continue;
            }
            let step = |what: &str| format!("{what} {scale:?} {turn}").to_lowercase();
            let reports = match sheet::build(&source, &out, &pages, &paper, scale, turn) {
                Ok(r) => r,
                Err(e) => {
                    log.note(&step("build"), Err(e));
                    continue;
                }
            };
            let Ok(built) = sheet::open(&out) else { return log.note(&step("build"), Err("unreadable sheet".into())) };
            for e in &entry.pages {
                let i = pages.iter().position(|p| *p == e.page).unwrap();
                if (built.sizes[i].0 - paper.width).abs() > 0.1 || (built.sizes[i].1 - paper.height).abs() > 0.1 {
                    log.note(&step("paper"), Err(format!("{:?}", built.sizes[i])));
                }
                let Some(p) = built.raster(i, SCALE, true) else { return log.note(&step("sheet"), Err("no picture".into())) };
                let place = |x: f64, y: f64| {
                    let (x, y) = on_paper(e.size, scale, turn, x, y);
                    (x > 2.0 && y > 2.0 && x < paper.width - 2.0 && y < paper.height - 2.0).then_some((x * SCALE, y * SCALE))
                };
                // Shrunk to a tenth, the marks are two pixels wide and blend with what is around.
                let faint = reports[i].scale < 0.15;
                let marks: Vec<Mark> = e.marks.iter().map(|m| if faint { m.looser(80) } else { m.clone() }).collect();
                log.note(&step("sheet"), wrong_marks(&p, &marks, place));
                let far = [(0.0, 0.0), e.size].map(|(x, y)| on_paper(e.size, scale, turn, x, y));
                let big = far.iter().any(|(x, y)| *x < -0.8 || *y < -0.8 || *x > paper.width + 0.8 || *y > paper.height + 0.8);
                let wanted = (far[1].0 - far[0].0).hypot(far[1].1 - far[0].1) / e.size.0.hypot(e.size.1);
                if (reports[i].scale - wanted).abs() > 1e-6 {
                    log.note(&step("scale"), Err(format!("{} instead of {wanted}", reports[i].scale)));
                }
                if reports[i].too_big != big {
                    log.note(&step("too-big"), Err(format!("says {}", reports[i].too_big)));
                }
                if turn == 0 && i == 0 && scale == Scale::Actual {
                    for tool in ["pdftoppm", "gs"] {
                        match other(tool, &out, None, i, SCALE) {
                            Ok(o) => {
                                log.note(&step(&format!("sheet-{tool}")), wrong_marks(&o, &e.marks, place).and_then(|_| apart(&p, &o)));
                            }
                            Err(e) => log.note(&step(&format!("sheet-{tool}")), Err(e)),
                        }
                    }
                }
            }
            let plan = Plan { source: source.clone(), paper: (paper.width, paper.height), places: reports.iter().map(|r| r.place).collect() };
            match sheet::check(&plan, &out, &Watch::NOBODY) {
                Err(e) => log.note(&step("check"), Err(e.to_string())),
                Ok(checked) if turn == 0 && (full || scale == Scale::Actual) => {
                    let ppd = folder().join("a4.ppd");
                    log.note(&step("cups"), cups::rehearse(&checked, &ppd.to_string_lossy(), &cups::job_options("A4", 1, &[]), work, &Watch::NOBODY).map_err(|e| e.to_string()));
                }
                Ok(_) => {}
            }
        }
    }
    // Everything has been drawn by now, in every way.
    if entry.expect.is_empty() || entry.expect == "repaired" {
        let notes = sheet::notes(&source, 0..entry.count);
        log.note("alarm", if notes.is_empty() { Ok(()) } else { Err(format!("a warning for nothing: {notes:?}")) });
    }
}

/// Runs one file; started by `run` in a process of its own.
#[test]
#[ignore]
fn child() {
    let Ok(name) = std::env::var("PIDUF_CORPUS") else { return };
    let entry = index().into_iter().find(|e| e.file == name).unwrap();
    let mut log = Log(Vec::new());
    examine(&entry, &std::env::temp_dir(), std::env::var_os("PIDUF_FULL").is_some(), &mut log);
    for (step, text) in log.0 {
        println!("@fail {step}: {}", text.replace('\n', " "));
    }
    println!("@done");
}

fn spawn(entry: &Entry, full: bool) -> Vec<(String, String)> {
    let limit = Duration::from_secs(if full && (entry.slow || entry.count > 12) { 240 } else { 20 });
    let work = std::env::temp_dir().join(format!("piduf-corpus-{}-{}-{full}", std::process::id(), entry.file));
    std::fs::create_dir_all(&work).unwrap();
    let log = work.join("log");
    let mut child = Command::new("sh")
        .args(["-c", "ulimit -v 3000000; ulimit -c 0; exec \"$0\" --exact corpus::child --ignored --nocapture"])
        .arg(std::env::current_exe().unwrap())
        .env("PIDUF_CORPUS", &entry.file)
        .env("TMPDIR", &work)
        .envs(full.then_some(("PIDUF_FULL", "1")))
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::fs::File::create(work.join("err")).unwrap())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let ended = loop {
        match child.try_wait().unwrap() {
            Some(status) => break Some(status),
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    let text = String::from_utf8_lossy(&std::fs::read(&log).unwrap()).into_owned();
    let errors = String::from_utf8_lossy(&std::fs::read(work.join("err")).unwrap()).into_owned();
    let _ = std::fs::remove_dir_all(&work);
    let mut out: Vec<(String, String)> = text.lines().filter_map(|l| l.split_once("@fail ")?.1.split_once(": ")).map(|(a, b)| (a.into(), b.into())).collect();
    match ended {
        None => out.push(("time".into(), format!("still running after {} s", limit.as_secs()))),
        Some(s) if !text.contains("@done") => out.push(("crash".into(), format!("{s}: {}", errors.lines().rev().take(3).collect::<Vec<_>>().join(" | ")))),
        _ => {}
    }
    let message = text.lines().find_map(|l| l.split_once("@message ")).map_or("", |m| m.1);
    println!("{:>6} ms  {:<26} {message}", start.elapsed().as_millis(), entry.file);
    out
}

/// Every file in full: every scale in every turn. The long ones also page by page, in every turn at 100%.
fn run() {
    let only = std::env::var("PIDUF_ONLY").ok();
    let entries: Vec<Entry> = index().into_iter().filter(|e| only.as_ref().is_none_or(|o| e.file.contains(o.as_str()))).collect();
    let long = |e: &Entry| e.slow || e.count > 12;
    // The longest first, so that none is left for the end.
    let mut work: Vec<(&Entry, bool)> = entries.iter().map(|e| (e, true)).chain(entries.iter().filter(|e| e.count > 12).map(|e| (e, false))).collect();
    work.sort_by_key(|w| !long(w.0));
    let (next, failures) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some((entry, full)) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let found = spawn(entry, *full);
                    failures.lock().unwrap().extend(found.into_iter().map(|(step, text)| (entry.file.clone(), step, text)));
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    let mut wrong = Vec::new();
    for (file, step, text) in &failures {
        match KNOWN.iter().find(|k| k.0 == file && k.1.contains(&kind(step))) {
            Some(k) => println!("known: {file} [{step}] {text} ({})", k.2),
            None => wrong.push(format!("{file} [{step}] {text}")),
        }
    }
    for k in KNOWN.iter().filter(|k| entries.iter().any(|e| e.file == k.0)) {
        for step in k.1.iter().filter(|s| !failures.iter().any(|(file, step, _)| k.0 == file && kind(step) == **s)) {
            wrong.push(format!("{} [{step}] passes now: remove it from KNOWN", k.0));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// PIDUF_ONLY=<part of a name> picks files.
#[test]
fn corpus() {
    run();
}

#[test]
fn corpus_is_complete() {
    let mut listed: Vec<String> = index().iter().map(|e| format!("{}.pdf", e.file)).collect();
    let (mut found, mut bytes) = (Vec::new(), 0);
    for file in std::fs::read_dir(folder().join("pdf")).unwrap().flatten() {
        found.push(file.file_name().into_string().unwrap());
        bytes += file.metadata().unwrap().len();
    }
    listed.sort();
    found.sort();
    assert_eq!(listed, found);
    assert!(bytes < 3_000_000);
    assert!(KNOWN.iter().all(|k| listed.contains(&format!("{}.pdf", k.0))));
    assert!(index().iter().all(|e| (e.group == "broken") != e.expect.is_empty()));
}
