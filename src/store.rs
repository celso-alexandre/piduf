use crate::pdf::Document;
use std::collections::HashMap;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

static DOCS: LazyLock<Mutex<HashMap<String, Arc<Document>>>> = LazyLock::new(Mutex::default);
static NEXT: AtomicU32 = AtomicU32::new(1);

fn docs() -> MutexGuard<'static, HashMap<String, Arc<Document>>> {
    DOCS.lock().unwrap_or_else(PoisonError::into_inner)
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

pub fn clean_old() {
    let Ok(entries) = folder().and_then(|d| std::fs::read_dir(d).map_err(|e| e.to_string())) else { return };
    let limit = SystemTime::now() - Duration::from_secs(24 * 3600);
    for entry in entries.flatten() {
        if entry.path().extension().is_some_and(|e| e == "pdf") && entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < limit) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Preview sheets of this run; job sheets stay a day for the queue.
pub fn clean_mine() {
    let Ok(entries) = folder().and_then(|d| std::fs::read_dir(d).map_err(|e| e.to_string())) else { return };
    let end = format!("-{}.pdf", std::process::id());
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("sheet") && name.ends_with(&end) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
