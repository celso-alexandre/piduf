#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, queue_json)]
        #[qproperty(QString, printers_json)]
        type Backend = super::BackendRust;

        #[qsignal]
        fn sheet_ready(self: Pin<&mut Backend>, json: QString);
        #[qsignal]
        fn found(self: Pin<&mut Backend>, json: QString);
        #[qsignal]
        fn step(self: Pin<&mut Backend>, json: QString);
        #[qsignal]
        fn trouble(self: Pin<&mut Backend>, json: QString);
        #[qsignal]
        fn arrived(self: Pin<&mut Backend>, json: QString);
        #[qsignal]
        fn look(self: Pin<&mut Backend>, dark: bool, calm: bool);
        #[qsignal]
        fn notice(self: Pin<&mut Backend>, text: QString);
        #[qsignal]
        fn tested(self: Pin<&mut Backend>, json: QString);

        #[qinvokable]
        fn arguments(self: &Backend) -> QString;
        #[qinvokable]
        fn listen(self: Pin<&mut Backend>) -> bool;
        #[qinvokable]
        fn pick_files(self: &Backend);
        #[qinvokable]
        fn dropped(self: &Backend, key: &QString, urls: &QString);
        #[qinvokable]
        fn open_file(self: &Backend, path: &QString, password: &QString) -> QString;
        #[qinvokable]
        fn close_file(self: &Backend, key: &QString);
        #[qinvokable]
        fn search(self: Pin<&mut Backend>, key: &QString, text: &QString);
        #[qinvokable]
        fn load_printers(self: Pin<&mut Backend>);
        #[qinvokable]
        fn add_printer(self: Pin<&mut Backend>);
        #[qinvokable]
        fn build_sheet(self: Pin<&mut Backend>, request: &QString);
        #[qinvokable]
        fn finish(self: &Backend, request: &QString) -> QString;
        #[qinvokable]
        fn unfinish(self: &Backend);
        #[qinvokable]
        fn print(self: Pin<&mut Backend>, request: &QString);
        #[qinvokable]
        fn cancel_print(self: &Backend, run: i32);
        #[qinvokable]
        fn test_status(self: &Backend, setup: &QString) -> QString;
        #[qinvokable]
        fn prepare_test(self: Pin<&mut Backend>, run: i32, setup: &QString);
        #[qinvokable]
        fn find_scanners(self: Pin<&mut Backend>, run: i32);
        #[qinvokable]
        fn scan_test(self: Pin<&mut Backend>, request: &QString);
        #[qinvokable]
        fn sideways_test(self: Pin<&mut Backend>, request: &QString);
        #[qinvokable]
        fn cancel_scan(self: &Backend, run: i32);
        #[qinvokable]
        fn refresh_queue(self: Pin<&mut Backend>);
        #[qinvokable]
        fn job_action(self: Pin<&mut Backend>, job: i32, action: &QString);
    }

    impl cxx_qt::Threading for Backend {}
}

use crate::pdf::{Document, Doubt, OpenError};
use crate::pixels::{self, Ready, Spec};
use crate::sheet::{self, Checked, Halt, Note, Paper, Plan, Scale, Watch};
use crate::measure::Scan;
use crate::trial::Setup;
use crate::verified::Route;
use crate::{cups, guard, scanner, store};
use core::pin::Pin;
use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use serde::Deserialize;
use serde_json::{Value, json};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::time::Duration;

type Handle = CxxQtThread<qobject::Backend>;

static SEARCH: AtomicU64 = AtomicU64::new(0);
static REFRESHING: AtomicBool = AtomicBool::new(false);
static BUILD: AtomicU64 = AtomicU64::new(0);
/// The print the user asked to stop while it was being checked.
static STOPPED: AtomicI32 = AtomicI32::new(0);
/// The scan the user gave up on.
static UNSCANNED: AtomicI32 = AtomicI32::new(0);
static TESTS: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub struct BackendRust {
    queue_json: QString,
    printers_json: QString,
}

#[derive(Deserialize)]
struct BuildRequest {
    version: u64,
    doc: String,
    pages: String,
    paper: Paper,
    fit: bool,
    clockwise: u32,
}

#[derive(Deserialize)]
struct PrintRequest {
    run: i32,
    sheet: String,
    title: String,
    queue: String,
    ppd: String,
    paper: String,
    copies: u32,
    options: Vec<(String, String)>,
    /// Pages the user agreed to print after reading what is wrong with them.
    #[serde(default)]
    accepted: Vec<usize>,
    /// The sheet is the test page, printed with this.
    #[serde(default)]
    test: Option<Test>,
}

#[derive(Deserialize)]
struct Test {
    id: u32,
    setup: Setup,
}

/// Something about a scan of the test page. `image` is a file, or "" to ask for one; `scanner` goes before it.
#[derive(Deserialize)]
struct ScanRequest {
    run: i32,
    test: Test,
    #[serde(default)]
    scanner: Option<String>,
    #[serde(default)]
    image: String,
}

fn notes_json(notes: &[Note]) -> Value {
    notes.iter().map(|n| json!({"pages": n.pages, "title": n.title, "text": n.text})).collect()
}

impl PrintRequest {
    fn options(&self) -> Vec<(String, String)> {
        cups::job_options(&self.paper, self.copies, &self.options)
    }

    /// How the sheet would be drawn for this printer, or why it goes as a PDF.
    fn spec(&self) -> Result<Spec, String> {
        let plan = store::plan(&self.sheet).ok_or("a folha foi fechada")?;
        let ppd = std::fs::read(&self.ppd).map_err(|e| e.to_string())?;
        pixels::plan(&String::from_utf8_lossy(&ppd), plan.paper, &self.options())
    }
}

fn sheet_path(key: &str) -> Result<PathBuf, String> {
    Ok(store::folder()?.join(format!("{key}-{}.pdf", std::process::id())))
}

fn local_path(text: &str) -> PathBuf {
    let Some(rest) = text.strip_prefix("file://") else { return PathBuf::from(text) };
    let bytes = rest.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| rest.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    PathBuf::from(String::from_utf8_lossy(&out).into_owned())
}

fn startup_files() -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    json!(std::env::args().skip(1).map(|a| cwd.join(local_path(&a)).to_string_lossy().into_owned()).collect::<Vec<_>>()).to_string()
}

fn printers() -> Result<Value, String> {
    let mut out = Vec::new();
    for q in cups::queues()? {
        let ppd = match cups::load_ppd(&q.name) {
            Ok(p) => p,
            Err(e) => {
                out.push(json!({"name": q.name, "info": q.info, "model": q.model, "device": q.device, "default": q.default, "error": e}));
                continue;
            }
        };
        let papers: Vec<Value> = ppd.papers.iter().map(|p| json!({"key": p.key, "width": p.width, "height": p.height, "left": p.left, "right": p.right, "top": p.top, "bottom": p.bottom})).collect();
        let options: serde_json::Map<String, Value> = ppd
            .options
            .iter()
            .filter(|o| ["MediaType", "ColorModel", "cupsPrintQuality", "Duplex", "InputSlot"].contains(&o.0.as_str()))
            .map(|o| (o.0.clone(), json!({"default": o.1, "choices": o.2})))
            .collect();
        out.push(json!({
            "name": q.name, "info": q.info, "model": q.model, "device": q.device, "default": q.default,
            "ppd": ppd.path, "papers": papers, "paper": ppd.default_of("PageSize"), "options": options,
        }));
    }
    Ok(json!({"list": out}))
}

fn build(r: &BuildRequest) -> Result<Value, String> {
    let doc = store::get(&r.doc).ok_or("Este PDF foi fechado.")?;
    let pages = sheet::parse_pages(&r.pages, doc.sizes.len())?;
    let paper = r.paper.clone();
    let key = format!("sheet{}", r.version);
    let out = sheet_path(&key)?;
    let reports = sheet::build(&doc, &out, &pages, &paper, if r.fit { Scale::Fit } else { Scale::Actual }, r.clockwise)?;
    store::put_as(&key, Arc::new(sheet::open(&out)?));
    let places = reports.iter().map(|p| p.place).collect();
    let notes = notes_json(&sheet::notes(&doc, pages));
    store::put_plan(&key, Plan { source: doc, paper: (paper.width, paper.height), places });
    let pages: Vec<Value> = reports.iter().map(|p| json!({"page": p.page, "scale": p.scale, "fit": p.fit_scale, "rotated": p.rotated, "tooBig": p.too_big, "cut": p.cut})).collect();
    Ok(json!({"key": key, "pages": pages, "notes": notes}))
}

/// What the window hears about a request; it waits for this, so there is always an answer,
/// unless a newer request took its place.
fn answer_build(request: &str) -> Option<Value> {
    let parsed: Result<Value, _> = serde_json::from_str(request);
    let version = parsed.as_ref().ok().and_then(|v| v["version"].as_u64()).unwrap_or(0);
    BUILD.fetch_max(version, Ordering::SeqCst);
    let mut answer = match parsed.and_then(serde_json::from_value::<BuildRequest>) {
        Ok(r) => catch_unwind(AssertUnwindSafe(|| build(&r))).unwrap_or_else(|_| Err("Não consegui montar a folha.".into())),
        Err(e) => Err(format!("Não consegui montar a folha: {e}")),
    }
    .unwrap_or_else(|e| {
        forget_sheet(&format!("sheet{version}"));
        json!({"error": e})
    });
    if BUILD.load(Ordering::SeqCst) != version {
        forget_sheet(&format!("sheet{version}"));
        return None;
    }
    answer["version"] = json!(version);
    Some(answer)
}

/// `accepted`: pages, from 1, that may print with the faults found in them.
fn check_sheet(key: &str, accepted: &[usize], watch: &Watch) -> Result<Checked, Halt> {
    let plan = store::plan(key).ok_or_else(|| "Esta folha foi fechada.".to_string())?;
    let checked = sheet::check(&plan, &sheet_path(key)?, watch)?;
    // Only now has every page been drawn in full.
    let notes = sheet::notes(&plan.source, plan.places.iter().map(|p| p.page).filter(|p| !accepted.contains(&(p + 1))));
    if notes.is_empty() { Ok(checked) } else { Err(Halt::Doubtful(notes)) }
}

fn forget_sheet(key: &str) {
    store::drop_doc(key);
    if let Ok(path) = sheet_path(key) {
        let _ = std::fs::remove_file(path);
    }
}

fn tell(handle: &Handle, news: Value) {
    let text = QString::from(&news.to_string());
    let _ = handle.queue(move |b| b.step(text));
}

/// The sheets the window drew for this printer must be, pixel by pixel, the ones in the file.
fn as_shown(sheet: &str, name: &str, ready: &Ready) -> Result<(), String> {
    let other = (0..).map_while(|page| Some((page, ready.mark(page)?))).find(|(page, drawn)| store::shown(sheet, name, *page).is_some_and(|seen| seen != *drawn));
    other.map_or(Ok(()), |(page, _)| Err(format!("A folha {} sairia diferente da tela.", page + 1)))
}

/// Draws the pages for this printer and queues them on hold. `Ok(Err)` says why they have to go as a PDF.
fn send_pixels(r: &PrintRequest, sheet: &Checked, watch: &dyn Fn(&'static str) -> Box<dyn Fn(usize, usize)>, stopped: &dyn Fn() -> bool, queueing: &dyn Fn()) -> Result<Result<i32, String>, Halt> {
    let fallback = |h: Halt| match h {
        Halt::Cancelled => Err(Halt::Cancelled),
        wrong => Ok(Err(wrong.to_string())),
    };
    let spec = match r.spec() {
        Ok(s) => s,
        Err(e) => return Ok(Err(e)),
    };
    let name = spec.name();
    let options = pixels::job_options(&r.options());
    let work = store::Work::new()?;
    let out = work.path().join(format!("pages.{}", spec.format.extension()));
    let (drawing, reading) = (watch("pixels"), watch("cups"));
    let ready = match pixels::write(sheet, spec, r.copies as usize, &out, &Watch { page: &*drawing, stopped }, &Watch { page: &*reading, stopped }) {
        Ok(ready) => ready,
        Err(h) => return fallback(h),
    };
    as_shown(&r.sheet, &name, &ready)?;
    if let Err(h) = ready.rehearse(&PathBuf::from(&r.ppd), &options, &Watch { page: &|_, _| (), stopped }) {
        return fallback(h);
    }
    queueing();
    let refused = match cups::send_held(&ready, &r.title, &r.queue, &options) {
        Ok(job) => match cups::job(job).map(|a| ready.wrong_in_queue(&a)).unwrap_or_else(Some) {
            None => return Ok(Ok(job)),
            Some(wrong) => cups::take_back(job, wrong),
        },
        Err(refused) => refused,
    };
    if refused.stuck { Err(refused.text.into()) } else { Ok(Err(refused.text)) }
}

fn send_pdf(r: &PrintRequest, sheet: &Checked, watch: &Watch, queueing: &dyn Fn()) -> Result<i32, Halt> {
    let options = r.options();
    let work = store::Work::new()?;
    cups::rehearse(sheet, &r.ppd, &options, work.path(), watch)?;
    queueing();
    cups::send_held(sheet, &r.title, &r.queue, &options).map_err(|e| e.text.into())
}

fn run_print(r: &PrintRequest, handle: &Handle) -> Result<(), Halt> {
    let run = r.run;
    let tell = |step: u8, job: i32| tell(handle, json!({"run": run, "step": step, "job": job}));
    let stopped = || STOPPED.load(Ordering::SeqCst) == run;
    let follow = |pass: &'static str| -> Box<dyn Fn(usize, usize)> {
        let handle = handle.clone();
        Box::new(move |page, of| self::tell(&handle, json!({"run": run, "step": 1, "pass": pass, "page": page, "of": of})))
    };
    if let Some(problem) = cups::printer_problem(&r.queue)? {
        return Err(problem.into());
    }
    tell(1, 0);
    let sheet = check_sheet(&r.sheet, &r.accepted, &Watch { page: &*follow("original"), stopped: &stopped })?;
    let queueing = || tell(2, 0);
    let (job, repeated, route) = match send_pixels(r, &sheet, &follow, &stopped, &queueing)? {
        Ok(job) => (job, Some(r.copies), Route::Pixels),
        Err(why) => {
            eprintln!("piduf: vai em PDF: {why}");
            tell(1, 0);
            (send_pdf(r, &sheet, &Watch { page: &*follow("cups"), stopped: &stopped }, &queueing)?, None, Route::Pdf)
        }
    };
    store::keep_job(job, sheet.path(), repeated);
    if stopped() {
        cups::cancel(job).map_err(|e| format!("Não consegui cancelar o trabalho {job}, que está pausado: {e}"))?;
        return Err(Halt::Cancelled);
    }
    let test = r.test.as_ref();
    // Written down first: a page that nothing knows about could not be measured.
    if let Some(Err(e)) = test.map(|t| t.setup.printed(t.id, route)) {
        let _ = cups::cancel(job);
        return Err(e.into());
    }
    if let Err(e) = cups::release(job) {
        let _ = cups::cancel(job);
        test.inspect(|t| t.setup.not_printed(t.id));
        return Err(format!("Não consegui liberar a impressão: {e}").into());
    }
    self::tell(handle, json!({"run": run, "step": 3, "job": job, "pdf": route == Route::Pdf}));
    let mut waiting = false;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let state = cups::job(job)?;
        // Released and still pending: another job of this queue is at the printer.
        let behind = state.get("job-state").is_some_and(|s| s == "pending");
        if behind != waiting {
            waiting = behind;
            self::tell(handle, json!({"run": run, "step": 3, "job": job, "waiting": waiting}));
        }
        match state.get("job-state").map(String::as_str) {
            Some("completed") => {
                tell(4, job);
                return Ok(());
            }
            Some("canceled") => return Err("Impressão cancelada.".to_string().into()),
            Some("aborted") => return Err(format!("A impressão parou. {}", state.get("job-printer-state-message").cloned().unwrap_or_default()).into()),
            _ => {}
        }
    }
}

/// The test page, built into a sheet as any page is.
fn prepare(setup: &Setup) -> Result<Value, String> {
    let work = store::Work::new()?;
    let page = work.path().join("teste.pdf");
    let id = setup.write(&page)?;
    let doc = store::put("doc", sheet::open(&page)?);
    // Far from the numbers the print screen gives its sheets.
    let version = (1 << 40) + TESTS.fetch_add(1, Ordering::SeqCst);
    let built = build(&BuildRequest { version, doc: doc.clone(), pages: String::new(), paper: setup.paper.clone(), fit: false, clockwise: 0 });
    store::drop_doc(&doc);
    Ok(json!({"key": built?["key"], "id": id, "waiting": setup.waiting()}))
}

/// The image is only in memory, and gone when this ends.
fn scan_test(r: &ScanRequest) -> Result<Value, String> {
    let stopped = || UNSCANNED.load(Ordering::SeqCst) == r.run;
    let scan = match &r.scanner {
        Some(name) => scanner::scan(name, &stopped)?,
        None if r.image.is_empty() => scanner::pick(&stopped)?,
        None => Some(Scan::from_file(std::fs::File::open(local_path(&r.image)).map_err(|e| format!("Não consegui abrir a imagem: {e}"))?)?),
    };
    scan.filter(|_| !stopped()).map_or(Ok(json!({"state": "nothing"})), |s| r.test.setup.judge(r.test.id, &s, r.scanner.is_none()))
}

fn queue_view() -> Result<Value, String> {
    let queues = cups::queues()?;
    let info = |a: &cups::Attrs| {
        let name = a.get("job-printer-uri").and_then(|u| u.rsplit('/').next()).unwrap_or_default().to_string();
        queues.iter().find(|q| q.name == name).map_or(name, |q| q.info.clone())
    };
    let me = cups::me();
    let list = |done: bool| -> Result<Vec<Value>, String> {
        Ok(cups::jobs(done)?
            .iter()
            .filter_map(|a| {
                let id: i32 = a.get("job-id")?.parse().ok()?;
                let get = |k: &str| a.get(k).cloned().unwrap_or_default();
                let key = format!("job{id}");
                if store::get(&key).is_none()
                    && let Some(path) = store::job_sheet(id).filter(|p| p.exists())
                    && let Ok(doc) = Document::open_plain(&path, None)
                {
                    store::put_as(&key, Arc::new(doc));
                }
                let doc = store::get(&key);
                Some(json!({
                    "id": id, "title": get("job-name"), "state": get("job-state"), "printer": info(a),
                    "mine": get("job-originating-user-name") == me, "user": get("job-originating-user-name"),
                    "copies": store::job_copies(id).map_or_else(|| get("copies"), |n| n.to_string()), "printed": get("job-impressions-completed"),
                    "message": get("job-printer-state-reasons").split(',').find_map(cups::explain),
                    "sheet": doc.is_some(), "sheets": doc.map_or(0, |d| d.sizes.len()),
                }))
            })
            .collect())
    };
    let mut active = list(false)?;
    active.sort_by_key(|j| (j["state"] != "processing", j["id"].as_i64()));
    let mut done = list(true)?;
    done.sort_by_key(|j| std::cmp::Reverse(j["id"].as_i64()));
    Ok(json!({"active": active, "done": done}))
}

fn refresh(handle: &Handle) {
    let text = queue_view().unwrap_or_else(|e| json!({"active": [], "done": [], "error": e})).to_string();
    let _ = handle.queue(move |b| b.set_queue_json(QString::from(&text)));
}

impl qobject::Backend {
    /// Does something about the test out of the window's way, and tells how it went.
    fn about_test(self: Pin<&mut Self>, run: i32, work: impl FnOnce() -> Result<Value, String> + Send + 'static) {
        let handle = self.qt_thread();
        std::thread::spawn(move || {
            let done = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("Algo deu errado no Piduf.".into()));
            let mut news = done.unwrap_or_else(|e| json!({"state": "failed", "text": e}));
            news["run"] = json!(run);
            let _ = handle.queue(move |b| b.tested(QString::from(&news.to_string())));
        });
    }

    fn arguments(&self) -> QString {
        QString::from(&startup_files())
    }

    /// With the launcher around the program, files come from it. False: the program runs alone.
    fn listen(self: Pin<&mut Self>) -> bool {
        let handle = self.qt_thread();
        guard::listen(move |event| {
            let _ = match event["event"].as_str() {
                Some("files") => {
                    let list: Vec<Value> = [&event["paths"], &event["missing"]].iter().filter_map(|l| l.as_array()).flatten().cloned().collect();
                    let text = QString::from(&json!(list).to_string());
                    handle.queue(move |b| b.arrived(text))
                }
                Some("look") => {
                    let (dark, calm) = (event["dark"] == json!(true), event["calm"] == json!(true));
                    handle.queue(move |b| b.look(dark, calm))
                }
                Some("notice") => {
                    let text = QString::from(event["text"].as_str().unwrap_or_default());
                    handle.queue(move |b| b.notice(text))
                }
                _ => return,
            };
        });
        guard::active()
    }

    fn pick_files(&self) {
        guard::tell(&json!({"do": "pick"}));
    }

    fn dropped(&self, key: &QString, urls: &QString) {
        let urls: Value = serde_json::from_str(&urls.to_string()).unwrap_or_default();
        guard::tell(&json!({"do": "drop", "key": key.to_string(), "urls": urls}));
    }

    fn open_file(&self, path: &QString, password: &QString) -> QString {
        let path = local_path(&path.to_string());
        let password = password.to_string();
        let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let answer = match Document::open(&path, (!password.is_empty()).then_some(password.as_str())) {
            Ok(doc) => {
                guard::forget(&path.to_string_lossy());
                let sizes = doc.sizes.clone();
                let no_size = sheet::notes(&doc, 0..sizes.len()).into_iter().find(|n| n.kind == Doubt::NoSize).map(|n| n.title);
                json!({"key": store::put("doc", doc), "title": title, "path": path, "sizes": sizes, "unsized": no_size})
            }
            Err(OpenError::Password) => json!({"password": true, "title": title, "path": path}),
            Err(OpenError::Broken(e)) => json!({"error": e, "title": title, "path": path}),
        };
        QString::from(&answer.to_string())
    }

    fn close_file(&self, key: &QString) {
        let key = key.to_string();
        if key.starts_with("sheet") { forget_sheet(&key) } else { store::drop_doc(&key) }
    }

    fn search(self: Pin<&mut Self>, key: &QString, text: &QString) {
        let (handle, key, text) = (self.qt_thread(), key.to_string(), text.to_string());
        let turn = SEARCH.fetch_add(1, Ordering::SeqCst) + 1;
        std::thread::spawn(move || {
            let Some(doc) = store::get(&key).filter(|_| !text.trim().is_empty()) else { return };
            let mut hits = Vec::new();
            for page in 0..doc.sizes.len() {
                if SEARCH.load(Ordering::SeqCst) != turn {
                    return;
                }
                hits.extend(doc.find(page, text.trim()).into_iter().map(|b| json!({"page": page, "box": b})));
            }
            let answer = json!({"key": key, "text": text, "hits": hits}).to_string();
            let _ = handle.queue(move |b| b.found(QString::from(&answer)));
        });
    }

    fn load_printers(self: Pin<&mut Self>) {
        let handle = self.qt_thread();
        std::thread::spawn(move || {
            let text = printers().unwrap_or_else(|e| json!({"list": [], "error": e})).to_string();
            let _ = handle.queue(move |b| b.set_printers_json(QString::from(&text)));
        });
    }

    fn add_printer(self: Pin<&mut Self>) {
        if guard::active() {
            return guard::tell(&json!({"do": "settings"}));
        }
        let tools: [(&str, &[&str]); 2] = [("systemsettings", &["kcm_printer_manager"]), ("system-config-printer", &[])];
        let opened = tools.iter().find_map(|(tool, args)| std::process::Command::new(tool).args(*args).spawn().ok());
        match opened {
            Some(mut child) => drop(std::thread::spawn(move || child.wait())),
            None => self.notice(QString::from("Não achei as configurações de impressora deste computador.")),
        }
    }

    fn build_sheet(self: Pin<&mut Self>, request: &QString) {
        let (handle, request) = (self.qt_thread(), request.to_string());
        std::thread::spawn(move || {
            let Some(answer) = answer_build(&request) else { return };
            let text = answer.to_string();
            let _ = handle.queue(move |b| b.sheet_ready(QString::from(&text)));
        });
    }

    /// The name under which the window can ask for the sheets as this printer gets them, or "".
    fn finish(&self, request: &QString) -> QString {
        let Ok(r) = serde_json::from_str::<PrintRequest>(&request.to_string()) else { return QString::default() };
        QString::from(&store::put_spec(&r.sheet, r.spec().ok()))
    }

    /// The window moved on: a page being drawn for it is no longer wanted.
    fn unfinish(&self) {
        crate::entry::WANTED.fetch_add(1, Ordering::SeqCst);
    }

    fn print(self: Pin<&mut Self>, request: &QString) {
        let (handle, request) = (self.qt_thread(), request.to_string());
        std::thread::spawn(move || {
            let run = serde_json::from_str::<Value>(&request).map_or(Value::Null, |v| v["run"].clone());
            let result = match serde_json::from_str::<PrintRequest>(&request) {
                Ok(r) => catch_unwind(AssertUnwindSafe(|| run_print(&r, &handle))).unwrap_or_else(|_| Err("A conferência falhou.".to_string().into())),
                Err(e) => Err(e.to_string().into()),
            };
            let news = match result {
                Ok(()) => None,
                Err(Halt::Cancelled) => Some(json!({"run": run, "cancelled": true})),
                Err(Halt::Doubtful(notes)) => Some(json!({"run": run, "text": "", "notes": notes_json(&notes)})),
                Err(Halt::Wrong { text, mark }) => Some(json!({"run": run, "text": text, "at": mark.map(|m| m.0), "area": mark.map(|m| m.1)})),
            };
            if let Some(text) = news.map(|n| n.to_string()) {
                let _ = handle.queue(move |b| b.trouble(QString::from(&text)));
            }
            refresh(&handle);
        });
    }

    fn cancel_print(&self, run: i32) {
        STOPPED.store(run, Ordering::SeqCst);
    }

    /// What is known about the printer with these settings.
    fn test_status(&self, setup: &QString) -> QString {
        let status = serde_json::from_str::<Setup>(&setup.to_string()).map_err(|e| e.to_string()).and_then(|s| s.status());
        QString::from(&status.unwrap_or_else(|e| json!({"state": "never", "error": e})).to_string())
    }

    fn prepare_test(self: Pin<&mut Self>, run: i32, setup: &QString) {
        let setup = setup.to_string();
        self.about_test(run, move || prepare(&serde_json::from_str(&setup).map_err(|e| e.to_string())?));
    }

    fn find_scanners(self: Pin<&mut Self>, run: i32) {
        self.about_test(run, move || Ok(json!({"scanners": scanner::devices(&|| UNSCANNED.load(Ordering::SeqCst) == run)?})));
    }

    fn scan_test(self: Pin<&mut Self>, request: &QString) {
        let Ok(r) = serde_json::from_str::<ScanRequest>(&request.to_string()) else { return };
        self.about_test(r.run, move || scan_test(&r));
    }

    fn sideways_test(self: Pin<&mut Self>, request: &QString) {
        let Ok(r) = serde_json::from_str::<ScanRequest>(&request.to_string()) else { return };
        self.about_test(r.run, move || r.test.setup.sideways(r.test.id));
    }

    fn cancel_scan(&self, run: i32) {
        UNSCANNED.store(run, Ordering::SeqCst);
    }

    fn refresh_queue(self: Pin<&mut Self>) {
        if REFRESHING.swap(true, Ordering::SeqCst) {
            return;
        }
        let handle = self.qt_thread();
        std::thread::spawn(move || {
            refresh(&handle);
            REFRESHING.store(false, Ordering::SeqCst);
        });
    }

    fn job_action(self: Pin<&mut Self>, job: i32, action: &QString) {
        let (handle, action) = (self.qt_thread(), action.to_string());
        std::thread::spawn(move || {
            let result = match action.as_str() {
                "cancel" => cups::cancel(job),
                "hold" => cups::hold(job),
                _ => cups::release(job),
            };
            if let Err(e) = result {
                let _ = handle.queue(move |b| b.notice(QString::from(&format!("A fila não aceitou: {e}"))));
            }
            refresh(&handle);
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::path::Path;

    pub fn own_cache() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        // SAFETY: every test that reads the cache folder comes through here first.
        ONCE.call_once(|| unsafe {
            std::env::set_var("XDG_CACHE_HOME", crate::sheet::tests::dir("cache"));
            std::env::set_var("XDG_CONFIG_HOME", crate::sheet::tests::dir("config"));
        });
    }

    #[test]
    fn every_build_request_gets_an_answer() {
        own_cache();
        let file = crate::sheet::tests::dir("answer").join("in.pdf");
        crate::selftest::make(&file, 595.0, 842.0, false).unwrap();
        let doc = store::put("doc", sheet::open(&file).unwrap());
        let ask = |version: u64, right: f64| json!({"version": version, "doc": doc, "pages": "", "fit": false, "clockwise": 0, "paper": {"key": "A4", "width": 595.0, "height": 842.0, "left": 9.0, "right": right, "top": 9.0, "bottom": 9.0}});
        let good = answer_build(&ask(101, 9.0).to_string()).unwrap();
        assert!(good["key"] == "sheet101" && good["error"].is_null());
        // A margin wider than the paper makes the drawing code panic.
        let broken = answer_build(&ask(102, 9000.0).to_string()).unwrap();
        assert!(broken["version"] == 102 && broken["error"].is_string(), "{broken}");
        let mut incomplete = ask(103, 9.0);
        incomplete["paper"] = Value::Null;
        let answer = answer_build(&incomplete.to_string()).unwrap();
        assert!(answer["version"] == 103 && answer["error"].is_string(), "{answer}");
        assert!(answer_build(&ask(101, 9.0).to_string()).is_none(), "a newer request took its place");
    }

    #[test]
    fn a_damaged_sheet_is_never_queued() {
        use crate::sheet::tests::{Busy, dir};
        let d = dir("bridge");
        own_cache();
        let (w, h) = (595.0, 842.0);
        let doc = store::put("doc", Busy::default().file(&d.join("in.pdf"), w, h));
        let paper = Paper { key: "A4".into(), width: w, height: h, left: 9.0, right: 9.0, top: 9.0, bottom: 9.0 };
        build(&BuildRequest { version: 1, doc: doc.clone(), pages: String::new(), paper, fit: false, clockwise: 0 }).unwrap();
        // The original stays available to the check after its tab is closed.
        store::drop_doc(&doc);
        assert!(check_sheet("sheet1", &[], &Watch::NOBODY).is_ok());
        Busy { code: false, ..Busy::default() }.file(&sheet_path("sheet1").unwrap(), w, h);
        let Err(Halt::Wrong { text, mark: Some(_) }) = check_sheet("sheet1", &[], &Watch::NOBODY) else { panic!("not marked") };
        assert_eq!(text, "A página 1 sairia diferente do PDF original na área marcada.");
        forget_sheet("sheet1");
        assert!(check_sheet("sheet1", &[], &Watch::NOBODY).is_err());
    }

    #[test]
    fn a_damaged_page_prints_only_if_the_user_agreed() {
        own_cache();
        let file = crate::sheet::tests::dir("doubt").join("in.pdf");
        crate::selftest::make_with(&file, 595.0, 842.0, "0 g 40 40 100 50 re f /Carimbo Do").unwrap();
        let doc = store::put("doc", Document::open(&file, None).unwrap());
        let paper = Paper { key: "A4".into(), width: 595.0, height: 842.0, left: 9.0, right: 9.0, top: 9.0, bottom: 9.0 };
        let built = build(&BuildRequest { version: 950, doc, pages: String::new(), paper, fit: false, clockwise: 0 }).unwrap();
        assert_eq!(built["notes"][0]["pages"], json!([1]));
        assert_eq!(built["notes"][0]["title"], "A página 1 está danificada");
        let Err(Halt::Doubtful(notes)) = check_sheet("sheet950", &[], &Watch::NOBODY) else { panic!("no warning") };
        assert_eq!(notes[0].pages, [1]);
        assert!(check_sheet("sheet950", &[1], &Watch::NOBODY).is_ok());
        forget_sheet("sheet950");
    }

    #[test]
    fn pixels_other_than_the_shown_ones_stop_the_print() {
        use crate::sheet::tests::{Busy, dir};
        own_cache();
        let d = dir("shown");
        let (w, h) = (595.0, 842.0);
        let file = d.join("in.pdf");
        let page = Busy::default().file(&file, w, h);
        let other = Busy { code: false, ..Busy::default() }.file(&d.join("other.pdf"), w, h);
        let ppd = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ui/urf.ppd")).unwrap();
        let spec = pixels::plan(&ppd, (w, h), &cups::job_options("A4", 1, &[])).unwrap();
        let page = Arc::new(page);
        store::put_as("sheet900", page.clone());
        store::put_plan("sheet900", Plan { source: page, paper: (w, h), places: Vec::new() });
        let name = store::put_spec("sheet900", Some(spec.clone()));
        let ready = pixels::write(&Checked::trust(&file), spec.clone(), 1, &d.join("out.urf"), &Watch::NOBODY, &Watch::NOBODY).unwrap();
        assert!(as_shown("sheet900", &name, &ready).is_ok(), "nothing was shown yet");
        assert!(!crate::entry::render_page(&format!("sheet900/0/p/{name}"), 700).data.is_empty());
        assert!(store::shown("sheet900", &name, 0).is_some() && as_shown("sheet900", &name, &ready).is_ok());
        store::put_shown("sheet900", &name, 0, pixels::page(&other, &spec, 0, 700, &|| false).unwrap().1);
        assert_eq!(as_shown("sheet900", &name, &ready).unwrap_err(), "A folha 1 sairia diferente da tela.");
        let ppd = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ui/urf.ppd").to_string();
        let request = PrintRequest { run: 1, sheet: "sheet900".into(), title: String::new(), queue: "nowhere".into(), ppd, paper: "A4".into(), copies: 1, options: Vec::new(), accepted: Vec::new(), test: None };
        let sent = send_pixels(&request, &Checked::trust(&file), &|_| Box::new(|_, _| ()), &|| false, &|| panic!("it went on to the queue"));
        assert_eq!(sent.unwrap_err().to_string(), "A folha 1 sairia diferente da tela.");
        forget_sheet("sheet900");
        assert!(store::shown("sheet900", &name, 0).is_none() && store::spec("sheet900", &name).is_none());
    }

    #[test]
    fn file_urls_become_paths() {
        assert_eq!(local_path("file:///a/porta%20%C3%B3culos.pdf"), Path::new("/a/porta óculos.pdf"));
        assert_eq!(local_path("/a/100%.pdf"), Path::new("/a/100%.pdf"));
    }
}
