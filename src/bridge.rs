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
        fn trouble(self: Pin<&mut Backend>, text: QString);
        #[qsignal]
        fn notice(self: Pin<&mut Backend>, text: QString);

        #[qinvokable]
        fn arguments(self: &Backend) -> QString;
        #[qinvokable]
        fn open_file(self: &Backend, path: &QString, password: &QString) -> QString;
        #[qinvokable]
        fn close_file(self: &Backend, key: &QString);
        #[qinvokable]
        fn search(self: Pin<&mut Backend>, key: &QString, text: &QString);
        #[qinvokable]
        fn load_printers(self: Pin<&mut Backend>);
        #[qinvokable]
        fn build_sheet(self: Pin<&mut Backend>, request: &QString);
        #[qinvokable]
        fn print(self: Pin<&mut Backend>, request: &QString);
        #[qinvokable]
        fn refresh_queue(self: Pin<&mut Backend>);
        #[qinvokable]
        fn job_action(self: Pin<&mut Backend>, job: i32, action: &QString);
    }

    impl cxx_qt::Threading for Backend {}
}

use crate::pdf::{Document, OpenError};
use crate::sheet::{self, Paper, Scale};
use crate::{cups, store};
use core::pin::Pin;
use cxx_qt::{CxxQtThread, Threading};
use cxx_qt_lib::QString;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

type Handle = CxxQtThread<qobject::Backend>;

static SEARCH: AtomicU64 = AtomicU64::new(0);
static REFRESHING: AtomicBool = AtomicBool::new(false);
static BUILD: AtomicU64 = AtomicU64::new(0);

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
    paper: PaperSpec,
    fit: bool,
    turn: u32,
}

#[derive(Deserialize)]
struct PaperSpec {
    key: String,
    width: f64,
    height: f64,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

#[derive(Deserialize)]
struct PrintRequest {
    sheet: String,
    title: String,
    queue: String,
    ppd: String,
    paper: String,
    copies: u32,
    options: Vec<(String, String)>,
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

pub fn startup_files() -> String {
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
    let p = &r.paper;
    let paper = Paper { key: p.key.clone(), width: p.width, height: p.height, left: p.left, right: p.right, top: p.top, bottom: p.bottom };
    let key = format!("sheet{}", r.version);
    let out = sheet_path(&key)?;
    let reports = sheet::build(&doc, &out, &pages, &paper, if r.fit { Scale::Fit } else { Scale::Actual }, r.turn)?;
    store::put_as(&key, Arc::new(sheet::open(&out)?));
    let pages: Vec<Value> = reports.iter().map(|p| json!({"page": p.page, "scale": p.scale, "fit": p.fit_scale, "rotated": p.rotated, "tooBig": p.too_big, "cut": p.cut})).collect();
    Ok(json!({"key": key, "pages": pages}))
}

fn forget_sheet(key: &str) {
    store::drop_doc(key);
    if let Ok(path) = sheet_path(key) {
        let _ = std::fs::remove_file(path);
    }
}

fn tell(handle: &Handle, step: u8, job: i32) {
    let text = QString::from(&json!({"step": step, "job": job}).to_string());
    let _ = handle.queue(move |b| b.step(text));
}

fn run_print(r: &PrintRequest, handle: &Handle) -> Result<(), String> {
    let sheet = sheet_path(&r.sheet)?;
    if let Some(problem) = cups::printer_problem(&r.queue)? {
        return Err(problem);
    }
    tell(handle, 1, 0);
    let options = cups::job_options(&r.paper, r.copies, &r.options);
    let work = store::folder()?.join(format!("work-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let same = cups::rehearse(&sheet, &r.ppd, &options, &work);
    let _ = std::fs::remove_dir_all(&work);
    same?;
    tell(handle, 2, 0);
    let job = cups::send_held(&sheet, &r.title, &r.queue, &options)?;
    if let Some(copy) = store::job_sheet(job) {
        let _ = std::fs::copy(&sheet, copy);
    }
    if let Err(e) = cups::release(job) {
        let _ = cups::cancel(job);
        return Err(format!("Não consegui liberar a impressão: {e}"));
    }
    tell(handle, 3, job);
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let state = cups::job(job)?;
        match state.get("job-state").map(String::as_str) {
            Some("completed") => {
                tell(handle, 4, job);
                return Ok(());
            }
            Some("canceled") => return Err("Impressão cancelada.".into()),
            Some("aborted") => return Err(format!("A impressão parou. {}", state.get("job-printer-state-message").cloned().unwrap_or_default())),
            _ => {}
        }
    }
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
                    && let Ok(doc) = Document::open(&path, None)
                {
                    store::put_as(&key, Arc::new(doc));
                }
                let doc = store::get(&key);
                Some(json!({
                    "id": id, "title": get("job-name"), "state": get("job-state"), "printer": info(a),
                    "mine": get("job-originating-user-name") == me, "user": get("job-originating-user-name"),
                    "copies": get("copies"), "printed": get("job-impressions-completed"),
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
    fn arguments(&self) -> QString {
        QString::from(&startup_files())
    }

    fn open_file(&self, path: &QString, password: &QString) -> QString {
        let path = local_path(&path.to_string());
        let password = password.to_string();
        let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let answer = match Document::open(&path, (!password.is_empty()).then_some(password.as_str())) {
            Ok(doc) => {
                let sizes = doc.sizes.clone();
                json!({"key": store::put("doc", doc), "title": title, "path": path, "sizes": sizes})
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

    fn build_sheet(self: Pin<&mut Self>, request: &QString) {
        let (handle, request) = (self.qt_thread(), request.to_string());
        std::thread::spawn(move || {
            let Ok(r) = serde_json::from_str::<BuildRequest>(&request) else { return };
            BUILD.fetch_max(r.version, Ordering::SeqCst);
            let mut answer = build(&r).unwrap_or_else(|e| json!({"error": e}));
            if BUILD.load(Ordering::SeqCst) != r.version {
                return forget_sheet(&format!("sheet{}", r.version));
            }
            answer["version"] = json!(r.version);
            let text = answer.to_string();
            let _ = handle.queue(move |b| b.sheet_ready(QString::from(&text)));
        });
    }

    fn print(self: Pin<&mut Self>, request: &QString) {
        let (handle, request) = (self.qt_thread(), request.to_string());
        std::thread::spawn(move || {
            let result = serde_json::from_str::<PrintRequest>(&request).map_err(|e| e.to_string()).and_then(|r| run_print(&r, &handle));
            if let Err(e) = result {
                let _ = handle.queue(move |b| b.trouble(QString::from(&e)));
            }
            refresh(&handle);
        });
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
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn file_urls_become_paths() {
        assert_eq!(local_path("file:///a/porta%20%C3%B3culos.pdf"), Path::new("/a/porta óculos.pdf"));
        assert_eq!(local_path("/a/100%.pdf"), Path::new("/a/100%.pdf"));
    }
}
