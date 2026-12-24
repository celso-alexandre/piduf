//! Remembers which printer settings passed the test page. Nothing about documents is kept here.
use crate::cups::Queue;
use crate::measure::Verdict;
use crate::sheet::Paper;
use crate::testpage;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;

/// Settings that do not move or resize a page.
const IGNORED: [&str; 4] = ["copies", "ColorModel", "print-color-mode", "InputSlot"];
const WAITING: usize = 20;

/// How a job reaches the printer: finished page images, or a PDF that CUPS draws.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Route {
    Pixels,
    Pdf,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Combination {
    pub queue: String,
    pub paper: String,
    pub borderless: bool,
    pub quality: String,
    /// The one Piduf picks for these settings. CUPS may still refuse it, so what was used is kept apart.
    pub route: Route,
    /// Fingerprints: a device address can hold a password.
    device: String,
    driver: String,
    settings: String,
}

/// The same on every run and version, unlike the standard hasher.
fn fingerprint(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{hash:016x}")
}

impl Combination {
    /// `options` are the ones sent with the job, from `cups::job_options`.
    pub fn new(queue: &Queue, ppd_source: &str, paper: &Paper, options: &[(String, String)], route: Route) -> Self {
        let mut settings: Vec<String> = options.iter().filter(|(k, _)| !IGNORED.contains(&k.as_str())).map(|(k, v)| format!("{k}={v}")).collect();
        settings.sort();
        Combination {
            queue: queue.name.clone(),
            paper: paper.key.clone(),
            borderless: [paper.left, paper.right, paper.top, paper.bottom].iter().all(|m| *m < 1.0),
            route,
            quality: options.iter().find(|(k, _)| k == "print-quality").map(|(_, v)| v.clone()).unwrap_or_default(),
            device: fingerprint(&queue.device),
            driver: fingerprint(&format!("{}\n{ppd_source}", queue.model)),
            settings: fingerprint(&settings.join("\n")),
        }
    }

    fn same_use(&self, other: &Combination) -> bool {
        (&self.queue, &self.paper, self.borderless, &self.quality) == (&other.queue, &other.paper, other.borderless, &other.quality)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Verified,
    VerifiedExceptPosition,
    Wrong,
}

#[derive(Debug, PartialEq)]
pub enum Status {
    Never,
    /// It was tested, but the printer, its driver or a setting is different now.
    Changed,
    Tested(Outcome, Route),
}

#[derive(Clone, Serialize, Deserialize)]
struct Tested {
    combination: Combination,
    outcome: Outcome,
    page: u16,
    /// The way the test page really went.
    sent: Route,
}

#[derive(Clone, Serialize, Deserialize)]
struct Waiting {
    id: u32,
    combination: Combination,
    sent: Route,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    tested: Vec<Tested>,
    /// Printed test pages waiting for their scan.
    #[serde(default)]
    waiting: Vec<Waiting>,
}

pub struct Verified {
    dir: PathBuf,
}

impl Verified {
    /// Next to the settings, the only place the sandbox keeps for good.
    pub fn open() -> Result<Self, String> {
        let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        let base = base.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).ok_or("sem pasta de usuário")?;
        Ok(Verified { dir: base.join("piduf") })
    }

    fn file(&self) -> PathBuf {
        self.dir.join("printer-tests.json")
    }

    /// A damaged file counts as nothing tested.
    fn read(&self) -> Book {
        std::fs::read(self.file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Book) -> T) -> Result<T, String> {
        let failed = |e: std::io::Error| format!("Não consegui guardar o resultado do teste: {e}");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir).map_err(failed)?;
        let private = |name: &str| File::options().create(true).write(true).truncate(true).mode(0o600).open(self.dir.join(name));
        let lock = private("printer-tests.lock").map_err(failed)?;
        lock.lock().map_err(failed)?;
        let mut book = self.read();
        let out = edit(&mut book);
        let text = serde_json::to_vec_pretty(&book).map_err(|e| e.to_string())?;
        let mut new = private("printer-tests.new").map_err(failed)?;
        new.write_all(&text).and_then(|()| new.sync_all()).map_err(failed)?;
        std::fs::rename(self.dir.join("printer-tests.new"), self.file()).map_err(failed)?;
        Ok(out)
    }

    pub fn status(&self, wanted: &Combination) -> Status {
        let book = self.read();
        let current: Vec<_> = book.tested.iter().filter(|t| t.combination.same_use(wanted)).collect();
        match current.iter().find(|t| t.combination == *wanted && t.page == testpage::VERSION) {
            Some(t) => Status::Tested(t.outcome, t.sent),
            None if current.is_empty() => Status::Never,
            None => Status::Changed,
        }
    }

    /// Call when a test page goes to the printer. An older page with the same settings no longer counts.
    pub fn printed(&self, id: u32, combination: &Combination, sent: Route) -> Result<(), String> {
        self.change(|book| {
            book.waiting.retain(|w| w.id != id && w.combination != *combination);
            book.waiting.push(Waiting { id, combination: combination.clone(), sent });
            let extra = book.waiting.len().saturating_sub(WAITING);
            book.waiting.drain(..extra);
        })
    }

    pub fn not_printed(&self, id: u32) -> Result<(), String> {
        self.change(|book| book.waiting.retain(|w| w.id != id))
    }

    /// The test page already printed with these settings.
    pub fn waiting(&self, combination: &Combination) -> Option<u32> {
        self.read().waiting.iter().find(|w| w.combination == *combination).map(|w| w.id)
    }

    /// `now` is the combination as it is at this moment: the printer may have changed since the page was printed.
    /// A scan that shows only part of the sheet leaves the test open.
    pub fn finish(&self, id: u32, now: &Combination, verdict: &Verdict) -> Result<Status, String> {
        let outcome = match verdict {
            Verdict::Verified => Outcome::Verified,
            Verdict::VerifiedExceptPosition => Outcome::VerifiedExceptPosition,
            Verdict::Wrong(_) => Outcome::Wrong,
            Verdict::Incomplete(_) => return Ok(self.status(now)),
        };
        let known = self.change(|book| {
            let known = book.waiting.iter().find(|w| w.id == id && w.combination == *now).map(|w| w.sent);
            if let Some(sent) = known {
                book.tested.retain(|t| {
                    let c = &t.combination;
                    c != now && (c.queue != now.queue || (&c.device, &c.driver) == (&now.device, &now.driver))
                });
                book.tested.push(Tested { combination: now.clone(), outcome, page: testpage::VERSION, sent });
            }
            known
        })?;
        known.map(|sent| Status::Tested(outcome, sent)).ok_or_else(|| "A impressora ou os ajustes mudaram depois que esta folha saiu. Imprima outra folha de teste.".into())
    }
}

/// Printed on the page, so that one test is never taken for another.
pub fn new_id() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cups::job_options;
    use crate::measure::{Problem, Side};
    use std::os::unix::fs::PermissionsExt;

    fn book(name: &str) -> Verified {
        let dir = std::env::temp_dir().join(format!("piduf-verified-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Verified { dir }
    }

    fn with(device: &str, driver: &str, paper: &str, margin: f64, picks: &[(&str, &str)], copies: u32) -> Combination {
        let queue = Queue { name: "office".into(), info: "Office".into(), model: "Maker".into(), device: device.into(), default: true };
        let paper = Paper { key: paper.into(), width: 595.0, height: 842.0, left: margin, right: margin, top: margin, bottom: margin };
        let picks: Vec<_> = picks.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Combination::new(&queue, driver, &paper, &job_options(&paper.key, copies, &picks), Route::Pixels)
    }

    fn usual() -> Combination {
        with("ipp://printer.example/ipp/secret", "ppd", "A4", 8.5, &[("cupsPrintQuality", "High"), ("MediaType", "Plain")], 1)
    }

    const PASS: Status = Status::Tested(Outcome::Verified, Route::Pixels);

    fn start(b: &Verified, c: &Combination) -> u32 {
        let id = new_id();
        b.printed(id, c, Route::Pixels).unwrap();
        id
    }

    fn pass(b: &Verified, c: &Combination) {
        let id = start(b, c);
        assert_eq!(b.finish(id, c, &Verdict::Verified).unwrap(), PASS);
    }

    #[test]
    fn remembers_until_something_changes() {
        let b = book("change");
        let c = usual();
        assert_eq!(b.status(&c), Status::Never);
        pass(&b, &c);
        assert_eq!(b.status(&c), PASS);
        let high = [("cupsPrintQuality", "High"), ("MediaType", "Plain")];
        let device = "ipp://printer.example/ipp/secret";
        assert_eq!(b.status(&with("usb://other", "ppd", "A4", 8.5, &high, 1)), Status::Changed);
        assert_eq!(b.status(&with(device, "new ppd", "A4", 8.5, &high, 1)), Status::Changed);
        assert_eq!(b.status(&with(device, "ppd", "A4", 8.5, &[high[0], ("MediaType", "Photo")], 1)), Status::Changed);
        assert_eq!(b.status(&with(device, "ppd", "A5", 8.5, &high, 1)), Status::Never);
        assert_eq!(b.status(&with(device, "ppd", "A4", 0.0, &high, 1)), Status::Never);
        assert_eq!(b.status(&with(device, "ppd", "A4", 8.5, &[("cupsPrintQuality", "Draft"), high[1]], 1)), Status::Never);
        assert_eq!(b.status(&with(device, "ppd", "A4", 8.5, &[high[0], high[1], ("ColorModel", "Gray")], 7)), PASS);
    }

    #[test]
    fn a_new_device_forgets_the_old_one() {
        let b = book("device");
        pass(&b, &usual());
        let new = with("usb://other", "ppd", "A5", 8.5, &[], 1);
        pass(&b, &new);
        assert_eq!(b.status(&usual()), Status::Never);
        assert_eq!(b.status(&new), PASS);
    }

    #[test]
    fn a_later_failure_replaces_a_pass_and_a_partial_scan_does_not_count() {
        let b = book("fail");
        let c = usual();
        let id = start(&b, &c);
        assert_eq!(b.finish(id, &c, &Verdict::Incomplete(vec![Side::Top])).unwrap(), Status::Never);
        pass(&b, &c);
        let id = start(&b, &c);
        b.finish(id, &c, &Verdict::Wrong(vec![Problem::Mirrored])).unwrap();
        assert_eq!(b.status(&c), Status::Tested(Outcome::Wrong, Route::Pixels));
        let id = start(&b, &c);
        b.finish(id, &c, &Verdict::VerifiedExceptPosition).unwrap();
        assert_eq!(b.status(&c), Status::Tested(Outcome::VerifiedExceptPosition, Route::Pixels));
    }

    #[test]
    fn only_a_page_printed_with_these_settings_counts() {
        let b = book("page");
        let (c, other) = (usual(), with("usb://other", "ppd", "A4", 8.5, &[], 1));
        let id = start(&b, &other);
        assert!(b.finish(id, &c, &Verdict::Verified).is_err());
        assert!(b.finish(id.wrapping_add(1), &other, &Verdict::Verified).is_err());
        assert_eq!(b.status(&c), Status::Never);
        assert_eq!((b.waiting(&other), b.waiting(&c)), (Some(id), None));
    }

    #[test]
    fn file_is_private_and_survives_damage() {
        let b = book("file");
        pass(&b, &usual());
        for i in 0..WAITING + 5 {
            start(&b, &with("usb://other", "ppd", &format!("Paper{i}"), 8.5, &[], 1));
        }
        assert_eq!(b.read().waiting.len(), WAITING);
        let text = std::fs::read_to_string(b.file()).unwrap();
        assert!(!text.contains("secret") && !text.contains("printer.example"));
        assert_eq!(std::fs::metadata(b.file()).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::write(b.file(), &text[..text.len() / 2]).unwrap();
        assert_eq!(b.status(&usual()), Status::Never);
        pass(&b, &usual());
        assert_eq!(b.status(&usual()), PASS);
        let old = std::fs::read_to_string(b.file()).unwrap().replace("\"page\": 1", "\"page\": 0");
        std::fs::write(b.file(), old).unwrap();
        assert_eq!(b.status(&usual()), Status::Changed);
    }

    #[test]
    fn a_result_belongs_to_the_way_the_page_went() {
        let b = book("route");
        let pixels = usual();
        let queue = Queue { name: "office".into(), info: "Office".into(), model: "Maker".into(), device: "ipp://printer.example/ipp/secret".into(), default: true };
        let paper = Paper { key: "A4".into(), width: 595.0, height: 842.0, left: 8.5, right: 8.5, top: 8.5, bottom: 8.5 };
        let same = |route| Combination::new(&queue, "ppd", &paper, &job_options("A4", 1, &[("cupsPrintQuality".into(), "High".into()), ("MediaType".into(), "Plain".into())]), route);
        assert_eq!(same(Route::Pixels), pixels);
        let pdf = same(Route::Pdf);
        pass(&b, &pixels);
        assert_eq!(b.status(&pdf), Status::Changed);
        // Planned as page images, but CUPS would not take them.
        let id = new_id();
        b.printed(id, &pixels, Route::Pdf).unwrap();
        assert_eq!(b.finish(id, &pixels, &Verdict::Verified).unwrap(), Status::Tested(Outcome::Verified, Route::Pdf));
        assert_eq!(b.status(&pixels), Status::Tested(Outcome::Verified, Route::Pdf));
    }

    #[test]
    fn only_the_last_page_printed_counts() {
        let b = book("last");
        let c = usual();
        let old = start(&b, &c);
        let new = start(&b, &c);
        assert!(b.finish(old, &c, &Verdict::Verified).is_err());
        assert_eq!(b.waiting(&c), Some(new));
        b.not_printed(new).unwrap();
        assert!(b.finish(new, &c, &Verdict::Verified).is_err() && b.waiting(&c).is_none());
    }
}
