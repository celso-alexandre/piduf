use crate::pdf::Document;
use crate::pixels::Spec;
use crate::sheet::Plan;
use std::collections::HashMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

static DOCS: LazyLock<Mutex<HashMap<String, Arc<Document>>>> = LazyLock::new(Mutex::default);
static PLANS: LazyLock<Mutex<HashMap<String, Arc<Plan>>>> = LazyLock::new(Mutex::default);
/// How each sheet file would be drawn for its printer, under a name that changes with it.
static SPECS: LazyLock<Mutex<HashMap<String, (String, Arc<Spec>)>>> = LazyLock::new(Mutex::default);
/// What the window showed: sheet file, name of the spec and page, and the pixels as a number.
static SHOWN: LazyLock<Mutex<HashMap<(String, String, usize), u64>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicU32 = AtomicU32::new(1);

fn open<T>(m: &'static LazyLock<Mutex<T>>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn docs() -> MutexGuard<'static, HashMap<String, Arc<Document>>> {
    open(&DOCS)
}

fn plans() -> MutexGuard<'static, HashMap<String, Arc<Plan>>> {
    open(&PLANS)
}

pub fn put(prefix: &str, doc: Document) -> String {
    let key = format!("{prefix}{}", NEXT.fetch_add(1, Ordering::Relaxed));
    docs().insert(key.clone(), Arc::new(doc));
    key
}

pub fn put_as(key: &str, doc: Arc<Document>) {
    docs().insert(key.to_string(), doc);
}

pub fn get(key: &str) -> Option<Arc<Document>> {
    docs().get(key).cloned()
}

pub fn drop_doc(key: &str) {
    let gone = docs().remove(key);
    drop(gone);
    let plan = plans().remove(key);
    drop(plan);
    open(&SPECS).remove(key);
    open(&SHOWN).retain(|k, _| k.0 != key);
}

pub fn put_spec(key: &str, spec: Option<Spec>) -> String {
    let mut specs = open(&SPECS);
    let Some(spec) = spec else {
        specs.remove(key);
        return String::new();
    };
    let name = spec.name();
    specs.insert(key.to_string(), (name.clone(), Arc::new(spec)));
    name
}

pub fn spec(key: &str, name: &str) -> Option<Arc<Spec>> {
    open(&SPECS).get(key).filter(|s| s.0 == name).map(|s| s.1.clone())
}

pub fn put_shown(key: &str, name: &str, page: usize, pixels: u64) {
    open(&SHOWN).insert((key.to_string(), name.to_string(), page), pixels);
}

pub fn shown(key: &str, name: &str, page: usize) -> Option<u64> {
    open(&SHOWN).get(&(key.to_string(), name.to_string(), page)).copied()
}

pub fn put_plan(key: &str, plan: Plan) {
    plans().insert(key.to_string(), Arc::new(plan));
}

pub fn plan(key: &str) -> Option<Arc<Plan>> {
    plans().get(key).cloned()
}

/// Private folder for sheets: they are copies of the user's documents.
pub fn folder() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache"))).ok_or("sem pasta de usuário")?;
    let dir = base.join("piduf");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn job_sheet(job: i32) -> Option<PathBuf> {
    Some(folder().ok()?.join(format!("job-{job}.pdf")))
}

/// Keeps the sheet of a job for the list of prints, and its copies when they are pages of the file.
pub fn keep_job(job: i32, sheet: &Path, copies: Option<u32>) {
    let Some(kept) = job_sheet(job) else { return };
    // Not fs::copy: it sets the permissions of the copy, which the sandbox forbids.
    let copied = std::fs::File::open(sheet).and_then(|mut from| std::io::copy(&mut from, &mut std::fs::File::create(&kept)?));
    if let Err(e) = copied {
        eprintln!("piduf: {e}");
    }
    drop_doc(&format!("job{job}"));
    let note = kept.with_extension("copies");
    // An older job may have had this number.
    let _ = match copies {
        Some(n) => std::fs::write(note, n.to_string()),
        None => std::fs::remove_file(note),
    };
}

pub fn job_copies(job: i32) -> Option<u32> {
    std::fs::read_to_string(job_sheet(job)?.with_extension("copies")).ok()?.parse().ok()
}

/// A folder for one print, gone with it: page images take a lot of room.
pub struct Work(PathBuf);

impl Work {
    pub fn new() -> Result<Work, String> {
        let dir = folder()?.join(format!("work-{}-{}", NEXT.fetch_add(1, Ordering::Relaxed), std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Work(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sweep(gone: impl Fn(&str, &std::fs::Metadata) -> bool) {
    let Ok(entries) = folder().and_then(|d| std::fs::read_dir(d).map_err(|e| e.to_string())) else { return };
    for entry in entries.flatten() {
        let (name, Ok(about)) = (entry.file_name().to_string_lossy().into_owned(), entry.metadata()) else { continue };
        if gone(&name, &about) {
            let _ = if about.is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
        }
    }
}

pub fn clean_old() {
    let limit = SystemTime::now() - Duration::from_secs(24 * 3600);
    sweep(|name, about| ["sheet", "job-", "work-", "conferir-"].iter().any(|s| name.starts_with(s)) && about.modified().is_ok_and(|t| t < limit));
}

/// Preview sheets and page images of this run; job sheets stay a day for the queue.
pub fn clean_mine() {
    let end = format!("-{}", std::process::id());
    sweep(|name, _| (name.starts_with("sheet") || name.starts_with("work-")) && name.trim_end_matches(".pdf").ends_with(&end));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_a_print_stays_on_disk() {
        crate::bridge::tests::own_cache();
        let work = Work::new().unwrap();
        let place = work.path().to_path_buf();
        std::fs::write(place.join("pages.urf"), "x").unwrap();
        drop(work);
        assert!(!place.exists());

        // A print cut short by the end of the program.
        let work = std::mem::ManuallyDrop::new(Work::new().unwrap());
        std::fs::write(work.path().join("pages.pwg"), "x").unwrap();
        clean_mine();
        assert!(!work.path().exists());

        // Left by a run that crashed days ago.
        let old = [folder().unwrap().join("work-1-1"), job_sheet(77).unwrap().with_extension("copies")];
        std::fs::create_dir_all(&old[0]).unwrap();
        std::fs::write(old[0].join("pages.urf"), "x").unwrap();
        std::fs::write(&old[1], "3").unwrap();
        clean_old();
        assert!(old.iter().all(|p| p.exists()));
        let before = SystemTime::now() - Duration::from_secs(25 * 3600);
        old.iter().for_each(|p| std::fs::File::open(p).unwrap().set_modified(before).unwrap());
        clean_old();
        assert!(old.iter().all(|p| !p.exists()));
    }
}
