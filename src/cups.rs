use crate::guard;
use crate::pdf::Document;
use crate::pixels::Ready;
use crate::sheet::{Checked, Halt, Paper, Watch, local_difference, page_difference};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

type Ptr = *mut c_void;
pub type Attrs = HashMap<String, String>;
type PasswordCb = extern "C" fn(*const c_char, Ptr, *const c_char, *const c_char, Ptr) -> *const c_char;

unsafe extern "C" {
    fn cupsUser() -> *const c_char;
    fn cupsGetPPD(name: *const c_char) -> *const c_char;
    fn cupsLastErrorString() -> *const c_char;
    fn cupsSetPasswordCB2(cb: PasswordCb, data: Ptr);
    fn cupsAddOption(name: *const c_char, value: *const c_char, n: c_int, options: *mut Ptr) -> c_int;
    fn cupsFreeOptions(n: c_int, options: Ptr);
    fn cupsPrintFile2(http: Ptr, name: *const c_char, file: *const c_char, title: *const c_char, n: c_int, options: Ptr) -> c_int;
    fn cupsDoRequest(http: Ptr, request: Ptr, resource: *const c_char) -> Ptr;
    fn httpConnect2(host: *const c_char, port: c_int, addrs: Ptr, family: c_int, encryption: c_int, blocking: c_int, msec: c_int, cancel: *mut c_int) -> Ptr;
    fn httpClose(http: Ptr);
    fn ippNewRequest(op: c_int) -> Ptr;
    fn ippAddString(ipp: Ptr, group: c_int, tag: c_int, name: *const c_char, language: *const c_char, value: *const c_char) -> Ptr;
    fn ippAddInteger(ipp: Ptr, group: c_int, tag: c_int, name: *const c_char, value: c_int) -> Ptr;
    fn ippGetStatusCode(ipp: Ptr) -> c_int;
    fn ippFirstAttribute(ipp: Ptr) -> Ptr;
    fn ippNextAttribute(ipp: Ptr) -> Ptr;
    fn ippGetName(attr: Ptr) -> *const c_char;
    fn ippAttributeString(attr: Ptr, buffer: *mut c_char, size: usize) -> usize;
    fn ippDelete(ipp: Ptr);
    fn kill(pid: c_int, signal: c_int) -> c_int;
}

const CANCEL: c_int = 0x08;
const GET_JOB: c_int = 0x09;
const GET_JOBS: c_int = 0x0a;
const GET_PRINTER: c_int = 0x0b;
const HOLD: c_int = 0x0c;
const RELEASE: c_int = 0x0d;
const GET_DEFAULT: c_int = 0x4001;
const GET_PRINTERS: c_int = 0x4002;
const MAX_DIFFERENCE: f64 = 0.12;
const SILENT: &str = "A impressora não respondeu. Veja se está ligada e conectada.";

extern "C" fn no_password(_: *const c_char, _: Ptr, _: *const c_char, _: *const c_char, _: Ptr) -> *const c_char {
    std::ptr::null()
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

fn text(raw: *const c_char) -> String {
    if raw.is_null() { String::new() } else { unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned() }
}

enum Value<'a> {
    Uri(&'a str),
    Keyword(&'a str),
    Int(i32),
}

fn request(http: Ptr, resource: &str, op: c_int, attrs: &[(&str, Value)]) -> Result<Vec<Attrs>, String> {
    unsafe {
        cupsSetPasswordCB2(no_password, std::ptr::null_mut());
        let ipp = ippNewRequest(op);
        for (name, value) in attrs {
            let name = c(name);
            match value {
                Value::Uri(v) => ippAddString(ipp, 1, 0x45, name.as_ptr(), std::ptr::null(), c(v).as_ptr()),
                Value::Keyword(v) => ippAddString(ipp, 1, 0x44, name.as_ptr(), std::ptr::null(), c(v).as_ptr()),
                Value::Int(v) => ippAddInteger(ipp, 1, 0x21, name.as_ptr(), *v),
            };
        }
        ippAddString(ipp, 1, 0x42, c("requesting-user-name").as_ptr(), std::ptr::null(), cupsUser());
        let answer = cupsDoRequest(http, ipp, c(resource).as_ptr());
        if answer.is_null() {
            return Err(text(cupsLastErrorString()));
        }
        let status = ippGetStatusCode(answer);
        let mut out = vec![Attrs::new()];
        let mut attr = ippFirstAttribute(answer);
        while !attr.is_null() {
            let name = text(ippGetName(attr));
            if name.is_empty() {
                out.push(Attrs::new());
            } else {
                let size = ippAttributeString(attr, std::ptr::null_mut(), 0);
                let mut buffer = vec![0u8; size + 1];
                ippAttributeString(attr, buffer.as_mut_ptr().cast(), buffer.len());
                if let Some(last) = out.last_mut() {
                    last.insert(name, text(buffer.as_ptr().cast()));
                }
            }
            attr = ippNextAttribute(answer);
        }
        ippDelete(answer);
        // 0x0406 is "not found", which is how CUPS says there are no printers or jobs.
        if status == 0x0406 {
            return Ok(Vec::new());
        }
        if status >= 0x0400 {
            return Err(text(cupsLastErrorString()));
        }
        out.retain(|a| a.keys().any(|k| !k.starts_with("attributes-") && k != "status-message"));
        Ok(out)
    }
}

fn local(op: c_int, attrs: &[(&str, Value)]) -> Result<Vec<Attrs>, String> {
    request(std::ptr::null_mut(), "/", op, attrs)
}

fn printer_uri(name: &str) -> String {
    format!("ipp://localhost/printers/{name}")
}

pub fn me() -> String {
    text(unsafe { cupsUser() })
}

pub struct Queue {
    pub name: String,
    pub info: String,
    pub model: String,
    pub device: String,
    pub default: bool,
}

pub fn queues() -> Result<Vec<Queue>, String> {
    let default = local(GET_DEFAULT, &[]).ok().and_then(|a| a.into_iter().next()).and_then(|a| a.get("printer-name").cloned());
    let mut out: Vec<Queue> = local(GET_PRINTERS, &[])?
        .into_iter()
        .filter_map(|a| {
            let name = a.get("printer-name")?.clone();
            let get = |k: &str| a.get(k).cloned().unwrap_or_default();
            let info = Some(get("printer-info")).filter(|i| !i.is_empty()).unwrap_or_else(|| name.clone());
            let model = get("printer-make-and-model").replace(" - IPP Everywhere", "").replace(" Series", "");
            Some(Queue { default: Some(&name) == default.as_ref(), device: get("device-uri"), info, model, name })
        })
        .collect();
    out.sort_by(|a, b| a.info.cmp(&b.info));
    Ok(out)
}

#[derive(Default, Debug)]
pub struct Ppd {
    pub path: String,
    pub papers: Vec<Paper>,
    /// Option name, default, choices as (key, label).
    pub options: Vec<(String, String, Vec<(String, String)>)>,
}

impl Ppd {
    pub fn default_of(&self, key: &str) -> Option<&str> {
        self.options.iter().find(|o| o.0 == key).map(|o| o.1.as_str())
    }

    pub fn parse(source: &str) -> Ppd {
        let mut ppd = Ppd::default();
        let mut sizes: HashMap<String, (f64, f64)> = HashMap::new();
        let mut areas: Vec<(String, Vec<f64>)> = Vec::new();
        let mut open: Option<String> = None;
        let mut defaults: HashMap<String, String> = HashMap::new();
        for line in source.lines() {
            let Some(rest) = line.strip_prefix('*') else { continue };
            let (head, value) = rest.split_once(':').unwrap_or((rest, ""));
            // A translation may itself hold a colon, but never before the slash.
            let (keyword, argument) = head.split_once(' ').unwrap_or((head, ""));
            let (key, label) = argument.split_once('/').unwrap_or((argument, argument));
            let numbers = || value.trim().trim_matches('"').split_whitespace().filter_map(|n| n.parse().ok()).collect::<Vec<f64>>();
            match keyword {
                "OpenUI" | "JCLOpenUI" => {
                    let name = key.trim_start_matches('*').to_string();
                    ppd.options.push((name.clone(), String::new(), Vec::new()));
                    open = Some(name);
                }
                "CloseUI" | "JCLCloseUI" => open = None,
                "PaperDimension" => {
                    if let [w, h] = numbers()[..] {
                        sizes.insert(key.to_string(), (w, h));
                    }
                }
                "ImageableArea" => areas.push((key.to_string(), numbers())),
                _ => {
                    if let Some(name) = keyword.strip_prefix("Default") {
                        defaults.insert(name.to_string(), value.trim().to_string());
                    } else if Some(keyword) == open.as_deref()
                        && let Some(option) = ppd.options.last_mut()
                    {
                        option.2.push((key.to_string(), label.to_string()));
                    }
                }
            }
        }
        for option in &mut ppd.options {
            option.1 = defaults.get(&option.0).cloned().or_else(|| option.2.first().map(|c| c.0.clone())).unwrap_or_default();
        }
        for (key, area) in areas {
            if let (Some(&(width, height)), [x0, y0, x1, y1]) = (sizes.get(&key), &area[..]) {
                ppd.papers.push(Paper { key, width, height, left: *x0, right: width - x1, top: height - y1, bottom: *y0 });
            }
        }
        ppd
    }
}

pub fn load_ppd(name: &str) -> Result<Ppd, String> {
    let path = text(unsafe { cupsGetPPD(c(name).as_ptr()) });
    if path.is_empty() {
        return Err("A impressora não informou as opções dela.".into());
    }
    let source = std::fs::read(&path).map_err(|e| e.to_string())?;
    let ppd = Ppd { path, ..Ppd::parse(&String::from_utf8_lossy(&source)) };
    if ppd.papers.is_empty() { Err("A impressora não informou os tamanhos de papel.".into()) } else { Ok(ppd) }
}

pub fn explain(reason: &str) -> Option<String> {
    let known = [
        ("media-empty", "está sem papel"),
        ("media-needed", "está sem papel"),
        ("media-jam", "está com papel preso"),
        ("marker-supply-empty", "está sem tinta"),
        ("toner-empty", "está sem toner"),
        ("cover-open", "está com a tampa aberta"),
        ("door-open", "está com a tampa aberta"),
        ("input-tray-missing", "está sem a bandeja"),
        ("offline", "está desligada ou desconectada"),
        ("shutdown", "está desligada"),
        ("paused", "está pausada"),
    ];
    if reason.ends_with("-report") {
        return None;
    }
    known.iter().find(|(k, _)| reason.starts_with(k)).map(|(_, v)| format!("A impressora {v}."))
}

fn state_problem(a: &Attrs) -> Option<String> {
    if let Some(found) = a.get("printer-state-reasons").and_then(|r| r.split(',').find_map(explain)) {
        return Some(found);
    }
    if a.get("printer-state").is_some_and(|s| s == "stopped") {
        let message = a.get("printer-state-message").filter(|m| !m.is_empty()).cloned();
        return Some(format!("A fila está parada{}.", message.map(|m| format!(": {m}")).unwrap_or_default()));
    }
    (a.get("printer-is-accepting-jobs").is_some_and(|v| v == "false")).then(|| "A fila está recusando impressões.".to_string())
}

/// The same for the printer behind the queue. Some printers, such as the Epson L4260, take one job at a time
/// and accept no other while they print. That is no fault: the job waits its turn in the queue.
fn device_problem(a: &Attrs) -> Option<String> {
    let is = |name: &str, value: &str| a.get(name).is_some_and(|v| v == value);
    let refuses = is("printer-is-accepting-jobs", "false");
    let mut rest = a.clone();
    rest.remove("printer-is-accepting-jobs");
    state_problem(&rest).or_else(|| (refuses && !is("printer-state", "processing")).then(|| "A impressora está recusando impressões.".to_string()))
}

/// What is wrong right now, asking the queue and then the printer itself.
pub fn printer_problem(name: &str) -> Result<Option<String>, String> {
    let uri = printer_uri(name);
    let queue = local(GET_PRINTER, &[("printer-uri", Value::Uri(&uri))])?.into_iter().next().ok_or("Esta impressora não existe mais.")?;
    if let Some(problem) = state_problem(&queue) {
        return Ok(Some(problem));
    }
    if guard::active() {
        return Ok(match guard::printer(name)? {
            Some(attrs) => device_problem(&attrs),
            None => Some(SILENT.into()),
        });
    }
    let device = queue.get("device-uri").cloned().unwrap_or_default();
    let Some((scheme, rest)) = device.split_once("://").filter(|(s, _)| *s == "ipp" || *s == "ipps") else { return Ok(None) };
    let (address, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (host, port) = address.rsplit_once(':').map_or((address, 631), |(h, p)| (h, p.parse().unwrap_or(631)));
    let mut cancel = 0;
    // Encryption: 0 if requested, 3 always.
    let http = unsafe { httpConnect2(c(host).as_ptr(), port, std::ptr::null_mut(), 0, if scheme == "ipps" { 3 } else { 0 }, 1, 5000, &mut cancel) };
    if http.is_null() {
        eprintln!("piduf: {device}: {}", text(unsafe { cupsLastErrorString() }));
        return Ok(Some(SILENT.into()));
    }
    let answer = request(http, &format!("/{path}"), GET_PRINTER, &[("printer-uri", Value::Uri(&device))]);
    unsafe { httpClose(http) };
    match answer {
        Ok(list) => Ok(list.first().and_then(device_problem)),
        Err(e) => {
            eprintln!("piduf: {device}: {e}");
            Ok(Some(SILENT.into()))
        }
    }
}

/// Every setting goes on the job itself, so queue defaults never decide.
pub fn job_options(paper: &str, copies: u32, options: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = [("media", paper), ("PageSize", paper), ("print-scaling", "none"), ("orientation-requested", "3"), ("number-up", "1")]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .to_vec();
    out.push(("copies".into(), copies.to_string()));
    for (k, v) in options {
        // CUPS keeps one name per setting, so quality and sides go by their standard names.
        let (k, v) = match (k.as_str(), v.as_str()) {
            ("cupsPrintQuality", "Draft") => ("print-quality", "3"),
            ("cupsPrintQuality", "Normal") => ("print-quality", "4"),
            ("cupsPrintQuality", "High") => ("print-quality", "5"),
            ("Duplex", "None") => ("sides", "one-sided"),
            ("Duplex", "DuplexNoTumble") => ("sides", "two-sided-long-edge"),
            ("Duplex", "DuplexTumble") => ("sides", "two-sided-short-edge"),
            other => other,
        };
        out.push((k.into(), v.into()));
    }
    out
}

/// Runs CUPS' own page filter on the sheet and compares it with the preview.
pub fn rehearse(sheet: &Checked, ppd: &str, options: &[(String, String)], work: &Path, watch: &Watch) -> Result<(), Halt> {
    let failed = |e: std::io::Error| format!("Não consegui conferir a folha: {e}");
    let out = work.join("cups.pdf");
    let file = File::create(&out).map_err(failed)?;
    let filtered: Vec<(String, String)> = options.iter().filter(|(k, _)| !["copies", "sides"].contains(&k.as_str())).cloned().collect();
    let worked = if guard::active() {
        let (pages, printer) = (File::open(sheet.path()).map_err(failed)?, File::open(ppd).map_err(failed)?);
        let done = guard::rehearse(&filtered, &pages, &printer, &file, watch.stopped);
        if (watch.stopped)() {
            return Err(Halt::Cancelled);
        }
        done?
    } else {
        page_filter(sheet.path(), ppd, &filtered, file, watch)?
    };
    let (Ok(a), Ok(b), true) = (Document::open_plain(sheet.path(), None), Document::open_plain(&out, None), worked) else {
        return Err("Não consegui conferir a folha com o CUPS.".to_string().into());
    };
    same_pages(&a, &b, watch)
}

fn same_pages(sheet: &Document, filtered: &Document, watch: &Watch) -> Result<(), Halt> {
    let (wanted, got) = (sheet.sizes.len(), filtered.sizes.len());
    if wanted != got {
        return Err(format!("O CUPS mandaria {got} folhas em vez de {wanted}.").into());
    }
    for i in 0..wanted {
        watch.at(i + 1, wanted)?;
        let d = page_difference(sheet, filtered, i);
        let spot = local_difference(sheet, filtered, i).ok_or_else(|| format!("Não consegui conferir a folha {} com o CUPS.", i + 1))?;
        if d > MAX_DIFFERENCE {
            return Err(format!("O CUPS mudaria a folha {}: ela sairia diferente da tela ({:.0}%).", i + 1, d * 100.0).into());
        }
        if spot.differs() {
            return Err(Halt::at(format!("O CUPS mudaria a folha {} na área marcada: ela sairia diferente da tela.", i + 1), i, &spot, sheet.sizes[i]));
        }
    }
    Ok(())
}

fn page_filter(sheet: &Path, ppd: &str, options: &[(String, String)], out: File, watch: &Watch) -> Result<bool, Halt> {
    let mut command = Command::new("/usr/sbin/cupsfilter");
    command.args(["-p", ppd, "-i", "application/pdf", "-m", "application/vnd.cups-pdf"]).args(as_arguments(options)).arg(sheet).stdout(out);
    follow(command, watch).map(|(good, _)| good)
}

fn as_arguments(options: &[(String, String)]) -> Vec<String> {
    options.iter().flat_map(|(k, v)| ["-o".to_string(), format!("{k}={v}")]).collect()
}

/// Whether it worked, and what it wrote if `stdout` is a pipe. The output must be short.
fn follow(mut command: Command, watch: &Watch) -> Result<(bool, String), Halt> {
    let failed = |e: std::io::Error| format!("Não consegui conferir a folha: {e}");
    let mut child = command.stdin(Stdio::null()).stderr(Stdio::null()).spawn().map_err(failed)?;
    loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            let mut text = String::new();
            if let Some(mut out) = child.stdout.take() {
                out.read_to_string(&mut text).map_err(failed)?;
            }
            return Ok((status.success(), text));
        }
        if (watch.stopped)() {
            // Asked to end, not killed: it stops its own filters.
            unsafe { kill(child.id() as c_int, 15) };
            let _ = child.wait();
            return Err(Halt::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The filters this queue runs on a file of this kind, one a line.
pub fn filters(ppd: &Path, mime: &str, options: &[(String, String)], watch: &Watch) -> Result<String, Halt> {
    let (good, text) = if guard::active() {
        let printer = File::open(ppd).map_err(|e| e.to_string())?;
        guard::filters(options, &printer, mime, watch.stopped)?
    } else {
        let mut command = Command::new("/usr/sbin/cupsfilter");
        // It only wants a file that exists: nothing is run.
        command.args(["--list-filters", "-e", "-m", "printer/piduf", "-i", mime, "-p"]).arg(ppd).args(as_arguments(options)).arg(ppd).stdout(Stdio::piped());
        follow(command, watch)?
    };
    if good { Ok(text) } else { Err("o CUPS não disse o que faria com as páginas prontas".to_string().into()) }
}

pub fn wrong_settings(asked: &[(String, String)], got: &Attrs) -> Vec<String> {
    let shown = |k: &str, v: &str| match (k, v) {
        ("orientation-requested", "3") => "portrait".to_string(),
        ("print-quality", "3") => "draft".to_string(),
        ("print-quality", "4") => "normal".to_string(),
        ("print-quality", "5") => "high".to_string(),
        _ => v.to_string(),
    };
    asked
        .iter()
        .filter_map(|(k, v)| match got.get(k) {
            None => Some(format!("{k}: não apareceu na fila")),
            Some(g) if !g.eq_ignore_ascii_case(&shown(k, v)) => Some(format!("{k}: pedi {v}, ficou {g}")),
            _ => None,
        })
        .collect()
}

fn on_job(op: c_int, job: i32) -> Result<Vec<Attrs>, String> {
    local(op, &[("job-uri", Value::Uri(&format!("ipp://localhost/jobs/{job}")))])
}

pub fn cancel(job: i32) -> Result<(), String> {
    on_job(CANCEL, job).map(|_| ())
}
pub fn hold(job: i32) -> Result<(), String> {
    on_job(HOLD, job).map(|_| ())
}
pub fn release(job: i32) -> Result<(), String> {
    on_job(RELEASE, job).map(|_| ())
}
pub fn job(id: i32) -> Result<Attrs, String> {
    on_job(GET_JOB, id)?.into_iter().next().ok_or_else(|| "O trabalho sumiu da fila.".into())
}

/// What may be queued: only files that went through their checks.
pub trait Proven {
    fn file(&self) -> &Path;
}

impl Proven for Checked {
    fn file(&self) -> &Path {
        self.path()
    }
}

impl Proven for Ready {
    fn file(&self) -> &Path {
        self.path()
    }
}

/// Why a job is not in the queue. `stuck`: it is, on hold, and could not be cancelled.
#[derive(Debug)]
pub struct Refusal {
    pub text: String,
    pub stuck: bool,
}

/// Cancels a job on hold that is not what was asked for.
pub fn take_back(job: i32, text: String) -> Refusal {
    match cancel(job) {
        Ok(()) => Refusal { text, stuck: false },
        Err(e) => Refusal { text: format!("{text}\nNão consegui cancelar o trabalho {job}, que está pausado: {e}"), stuck: true },
    }
}

/// Queues the job on hold and checks what CUPS recorded. The caller releases it.
pub fn send_held(what: &dyn Proven, title: &str, queue: &str, options: &[(String, String)]) -> Result<i32, Refusal> {
    let id = unsafe {
        cupsSetPasswordCB2(no_password, std::ptr::null_mut());
        let mut raw: Ptr = std::ptr::null_mut();
        let mut n = 0;
        for (k, v) in options {
            n = cupsAddOption(c(k).as_ptr(), c(v).as_ptr(), n, &mut raw);
        }
        n = cupsAddOption(c("job-hold-until").as_ptr(), c("indefinite").as_ptr(), n, &mut raw);
        let id = cupsPrintFile2(std::ptr::null_mut(), c(queue).as_ptr(), c(&what.file().to_string_lossy()).as_ptr(), c(title).as_ptr(), n, raw);
        cupsFreeOptions(n, raw);
        id
    };
    if id == 0 {
        return Err(Refusal { text: format!("A fila recusou a impressão: {}", text(unsafe { cupsLastErrorString() })), stuck: false });
    }
    let wrong = match job(id) {
        Ok(got) => wrong_settings(options, &got),
        Err(e) => vec![e],
    };
    if wrong.is_empty() {
        return Ok(id);
    }
    Err(take_back(id, format!("A fila gravou outra configuração, então cancelei.\n{}", wrong.join("\n"))))
}

pub fn jobs(done: bool) -> Result<Vec<Attrs>, String> {
    let mut attrs = vec![
        ("printer-uri", Value::Uri("ipp://localhost/")),
        ("which-jobs", Value::Keyword(if done { "completed" } else { "not-completed" })),
        ("requested-attributes", Value::Keyword("all")),
    ];
    if done {
        attrs.push(("limit", Value::Int(12)));
    }
    local(GET_JOBS, &attrs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PPD: &str = "*OpenUI *PageSize/Media Size: PickOne\n*DefaultPageSize: A4\n*PageSize A4/A4: \"<</PageSize[595 842]>>\"\n*PageSize A4.Borderless/A4: \"x\"\n*CloseUI: *PageSize\n*OpenUI *ColorModel/Output Mode: PickOne\n*DefaultColorModel: RGB\n*ColorModel Gray/Grayscale: \"\"\n*ColorModel RGB/Color: \"\"\n*CloseUI: *ColorModel\n*ImageableArea A4/A4: \"8.5 8.5 586.8 833.4\"\n*PaperDimension A4/A4: \"595.3 841.9\"\n";

    #[test]
    fn reads_the_ppd() {
        let ppd = Ppd::parse(PPD);
        assert_eq!(ppd.papers.len(), 1);
        assert!((ppd.papers[0].right - 8.5).abs() < 0.01);
        assert_eq!(ppd.default_of("ColorModel"), Some("RGB"));
        assert_eq!(ppd.options[1].2, [("Gray".into(), "Grayscale".into()), ("RGB".into(), "Color".into())]);
    }

    #[test]
    fn filter_comparison_catches_a_small_missing_part() {
        use crate::sheet::difference;
        use crate::sheet::tests::{Busy, dir};
        let d = dir("filtered");
        let whole = Busy::default().file(&d.join("a.pdf"), 595.0, 842.0);
        let copy = Busy::default().file(&d.join("b.pdf"), 595.0, 842.0);
        let lost = Busy { code: false, ..Busy::default() }.file(&d.join("c.pdf"), 595.0, 842.0);
        assert!(same_pages(&whole, &copy, &Watch::NOBODY).is_ok());
        // The whole page ratio alone lets it through.
        assert!(difference(&whole, &lost) < MAX_DIFFERENCE);
        let Err(Halt::Wrong { text, mark: Some((0, _)) }) = same_pages(&whole, &lost, &Watch::NOBODY) else { panic!("not marked") };
        assert!(text.contains("folha 1"));
    }

    #[test]
    fn read_back_catches_changes() {
        let asked = job_options("A4", 2, &[("cupsPrintQuality".into(), "High".into())]);
        let mut got: Attrs = asked.iter().cloned().collect();
        got.insert("orientation-requested".into(), "portrait".into());
        got.insert("print-quality".into(), "high".into());
        assert!(wrong_settings(&asked, &got).is_empty());
        got.insert("print-scaling".into(), "auto".into());
        got.remove("copies");
        assert_eq!(wrong_settings(&asked, &got).len(), 2);
    }

    #[test]
    fn a_busy_printer_lets_the_job_wait_in_the_queue() {
        let state = |state: &str, accepting: &str, reasons: &str| -> Attrs {
            [("printer-state", state), ("printer-is-accepting-jobs", accepting), ("printer-state-reasons", reasons)].map(|(k, v)| (k.to_string(), v.to_string())).into()
        };
        // What the L4260 answers while it prints.
        assert_eq!(device_problem(&state("processing", "false", "none")), None);
        assert_eq!(device_problem(&state("idle", "true", "none")), None);
        assert_eq!(device_problem(&state("idle", "false", "none")).as_deref(), Some("A impressora está recusando impressões."));
        // Busy does not hide a real fault.
        assert_eq!(device_problem(&state("processing", "false", "media-empty-error")).as_deref(), Some("A impressora está sem papel."));
        assert!(device_problem(&state("stopped", "false", "none")).is_some());
        // The queue itself refusing is still a reason to stop.
        assert_eq!(state_problem(&state("processing", "false", "none")).as_deref(), Some("A fila está recusando impressões."));
    }

    #[test]
    fn explains_reasons() {
        assert_eq!(explain("media-empty-error").as_deref(), Some("A impressora está sem papel."));
        assert_eq!(explain("media-empty-report"), None);
        assert_eq!(explain("none"), None);
    }
}
