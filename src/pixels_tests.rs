use super::*;
use crate::cups;
use crate::sheet::{self, Checked, MM, Paper, Scale};
use std::cell::RefCell;
use std::ffi::c_void;
use std::os::fd::AsRawFd;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

// Built by libcups 2.4.21 for an invented printer, as `lpadmin -m everywhere` would.
const URF: &str = include_str!("../tests/ui/urf.ppd");
const BLUE: [u8; 3] = [51, 102, 153];
const RED: [u8; 3] = [255, 0, 0];
const WHITE: [u8; 3] = [255; 3];

unsafe extern "C" {
    fn cupsRasterOpen(fd: c_int, mode: c_int) -> *mut c_void;
    fn cupsRasterReadHeader2(raster: *mut c_void, header: *mut u8) -> u32;
    fn cupsRasterReadPixels(raster: *mut c_void, row: *mut u8, length: u32) -> u32;
    fn cupsRasterClose(raster: *mut c_void);
}

fn pwg() -> String {
    include_str!("../tests/ui/pwg.ppd").into()
}

/// Fewer pixels where only the logic matters.
fn low(ppd: &str) -> String {
    ppd.replace("HWResolution[360 360]", "HWResolution[120 120]")
}

/// Page images are big: each test removes its own when its thread ends.
struct Folders(Vec<PathBuf>);

impl Drop for Folders {
    fn drop(&mut self) {
        self.0.iter().for_each(|d| drop(std::fs::remove_dir_all(d)));
    }
}

thread_local!(static FOLDERS: RefCell<Folders> = const { RefCell::new(Folders(Vec::new())) });

fn dir() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("piduf-pixels-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    FOLDERS.with_borrow_mut(|f| f.0.push(d.clone()));
    d
}

fn a4() -> Paper {
    let m = 3.0 * MM;
    Paper { key: "A4".into(), width: 210.0 * MM, height: 297.0 * MM, left: m, right: m, top: m, bottom: m }
}

fn size(paper: &Paper) -> (f64, f64) {
    (paper.width, paper.height)
}

fn save(path: &Path, spec: Spec, copies: usize, out: &Path) -> Result<Ready, Halt> {
    write(&Checked::trust(path), spec, copies, out, &Watch::NOBODY, &Watch::NOBODY)
}

fn options(picks: &[(&str, &str)]) -> Vec<(String, String)> {
    let picks: Vec<_> = picks.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    cups::job_options("A4", 1, &picks)
}

/// A blue bar at the top left, a red square at the bottom right, and a black bar that moves with each page.
fn pdf(path: &Path, w: f64, h: f64, pages: usize) {
    let mut objects = vec!["<</Type/Catalog/Pages 2 0 R>>".to_string()];
    let kids: String = (0..pages).map(|i| format!("{} 0 R ", 4 + 2 * i)).collect();
    objects.push(format!("<</Type/Pages/Kids[{kids}]/Count {pages}>>"));
    objects.push("<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into());
    let picture: String = (0..64).map(|i| format!("{:02x}{:02x}{:02x}", i * 4, 255 - i * 3, (i * 37) % 256)).collect();
    for i in 0..pages {
        let body = format!(
            "0.2 0.4 0.6 rg 40 {} 100 50 re f 1 0 0 rg {} 40 20 20 re f 0 g {} {} 10 60 re f 0.5 g 60 60 40 40 re f 0 g BT /F 11 Tf 60 120 Td (Piduf {i} agjpq) Tj ET\n\
             q 150.3 7 -9 130.7 200.2 {} cm BI /W 8 /H 8 /BPC 8 /CS /RGB /F /AHx ID {picture}> EI Q",
            h - 90.0,
            w - 60.0,
            160 + 40 * i,
            h / 2.0,
            h - 200.0
        );
        objects.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 {w} {h}]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>", 5 + 2 * i));
        objects.push(format!("<</Length {}>>stream\n{body}\nendstream", body.len()));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut at = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out += &format!("{} 0 obj{o}\nendobj\n", i + 1);
    }
    let start = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for a in at {
        out += &format!("{a:010} 00000 n \n");
    }
    out += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF", objects.len() + 1);
    std::fs::write(path, out).unwrap();
}

/// The way the program does it: source, sheet, page images.
fn run(ppd: &str, w: f64, h: f64, pages: usize, copies: usize, picks: &[(&str, &str)]) -> (Document, Ready) {
    let d = dir();
    pdf(&d.join("in.pdf"), w, h, pages);
    let doc = sheet::open(&d.join("in.pdf")).unwrap();
    let all: Vec<usize> = (0..pages).collect();
    sheet::build(&doc, &d.join("sheet.pdf"), &all, &a4(), Scale::Actual, 0).unwrap();
    let sheet = sheet::open(&d.join("sheet.pdf")).unwrap();
    let spec = plan(ppd, size(&a4()), &options(picks)).unwrap();
    let out = d.join(format!("sheet.{}", spec.format.extension()));
    let ready = save(&d.join("sheet.pdf"), spec, copies, &out).unwrap();
    (sheet, ready)
}

struct Page {
    head: Vec<u32>,
    names: [String; 2],
    rows: Vec<Vec<u8>>,
}

impl Page {
    /// Colour at a place given in points from the top left of the image.
    fn at(&self, dpi: f64, x: f64, y: f64) -> &[u8] {
        let row = &self.rows[(y * dpi / 72.0) as usize];
        let bpp = row.len() / self.head[29] as usize;
        &row[(x * dpi / 72.0) as usize * bpp..][..bpp]
    }
}

/// Reads with libcups, the reference for both formats. `head` counts integers from AdvanceDistance.
fn libcups(path: &Path) -> Vec<Page> {
    let file = File::open(path).unwrap();
    let mut out = Vec::new();
    unsafe {
        let raster = cupsRasterOpen(file.as_raw_fd(), 0);
        assert!(!raster.is_null());
        let mut h = vec![0u8; PWG_HEADER];
        while cupsRasterReadHeader2(raster, h.as_mut_ptr()) == 1 {
            let text = |at: usize| h[at..at + 64].iter().take_while(|b| **b != 0).map(|b| *b as char).collect::<String>();
            let head: Vec<u32> = h[256..516].chunks_exact(4).map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]])).collect();
            let mut rows = Vec::new();
            for _ in 0..head[30] {
                let mut row = vec![0; head[34] as usize];
                assert_eq!(cupsRasterReadPixels(raster, row.as_mut_ptr(), head[34]), head[34]);
                rows.push(row);
            }
            out.push(Page { head, names: [text(128), text(1732)], rows });
        }
        cupsRasterClose(raster);
    }
    out
}

fn drawn(doc: &Document, sheet: usize, spec: &Spec) -> Vec<Vec<u8>> {
    let whole = doc.band(sheet, spec.dpi.0 as f64 / 72.0, spec.dpi.1 as f64 / 72.0, spec.width, 0, spec.height).unwrap();
    whole
        .data
        .chunks_exact(spec.width * 4)
        .map(|line| {
            let mut row = vec![0; spec.width * spec.channels()];
            convert(line.chunks_exact(4), &mut row, spec.channels());
            row
        })
        .collect()
}

#[test]
fn both_formats_hold_the_drawn_pixels_exactly() {
    let p = a4();
    for (ppd, format) in [(low(URF), Format::Urf), (low(&pwg()), Format::Pwg)] {
        for colour in ["RGB", "Gray"] {
            let (doc, ready) = run(&ppd, p.width, p.height, 2, 1, &[("ColorModel", colour)]);
            assert_eq!(ready.spec.format, format);
            let pages = libcups(&ready.path);
            assert_eq!(pages.len(), 2);
            for (i, page) in pages.iter().enumerate() {
                assert!(page.rows == drawn(&doc, i, &ready.spec), "{format:?} {colour} page {i}");
            }
            assert_eq!(ready.bytes, std::fs::metadata(&ready.path).unwrap().len());
        }
    }
}

#[test]
fn high_quality_is_drawn_in_bands_without_seams() {
    let p = a4();
    let (doc, ready) = run(URF, p.width, p.height, 2, 1, &[("cupsPrintQuality", "High"), ("Duplex", "DuplexNoTumble")]);
    assert_eq!((ready.spec.width, ready.spec.height, ready.spec.dpi), (5953, 8419, (720, 720)));
    assert!(BAND_BYTES < ready.spec.width * ready.spec.height * 4 / 2);
    let pages = libcups(&ready.path);
    assert!(pages[0].rows == drawn(&doc, 0, &ready.spec));
    let back = drawn(&doc, 1, &ready.spec);
    assert!(pages[1].rows.iter().zip(back.iter().rev()).all(|(a, b)| a.chunks_exact(3).eq(b.chunks_exact(3).rev())));
}

#[test]
fn headers_say_size_resolution_colour_and_media() {
    let p = a4();
    let picks = [("ColorModel", "RGB"), ("MediaType", "PhotographicGlossy"), ("Duplex", "DuplexTumble")];
    for (ppd, names) in [(URF.to_string(), ["auto", ""]), (pwg(), ["photographic-glossy", "iso_a4_210x297mm"])] {
        let (_, ready) = run(&ppd, p.width, p.height, 1, 1, &picks);
        let page = &libcups(&ready.path)[0];
        let h = &page.head;
        assert_eq!((h[29], h[30], h[5], h[6]), (2976, 4209, 360, 360));
        // 8 bits a colour, 24 a pixel, 19 = sRGB, two-sided, short edge.
        assert_eq!((h[32], h[33], h[36], h[4], h[28]), (8, 24, 19, 1, 1));
        assert_eq!(page.names, names);
    }
    let (_, grey) = run(URF, p.width, p.height, 1, 1, &[("ColorModel", "Gray")]);
    let h = &libcups(&grey.path)[0].head;
    assert_eq!((h[32], h[33], h[36], h[4]), (8, 8, 18, 0));
}

#[test]
fn portrait_and_landscape_land_where_the_sheet_says() {
    let p = a4();
    let (_, ready) = run(URF, p.width, p.height, 1, 1, &[]);
    let page = &libcups(&ready.path)[0];
    assert_eq!((page.head[29], page.head[30]), (2976, 4209));
    // Edges of the blue bar: 40 to 140 across, 40 to 90 down.
    for (x, y, want) in [(40.5, 41.0, BLUE), (139.5, 89.0, BLUE), (39.0, 60.0, WHITE), (141.0, 60.0, WHITE), (90.0, 39.0, WHITE), (90.0, 91.0, WHITE)] {
        assert_eq!(page.at(360.0, x, y), want, "{x} {y}");
    }
    assert_eq!(page.at(360.0, p.width - 50.0, p.height - 50.0), RED);

    // Turned a quarter counter clockwise: the source's top left goes to the bottom left.
    let (_, ready) = run(URF, p.height, p.width, 1, 1, &[]);
    let page = &libcups(&ready.path)[0];
    assert_eq!((page.head[29], page.head[30]), (2976, 4209));
    assert_eq!(page.at(360.0, 65.0, p.height - 90.0), BLUE);
    assert_eq!(page.at(360.0, 90.0 + 1.0, p.height - 90.0), WHITE);
    assert_eq!(page.at(360.0, p.width - 50.0, 50.0), RED);
}

#[test]
fn known_colours_survive_to_the_printer_and_the_screen() {
    let p = a4();
    let (_, ready) = run(URF, p.width, p.height, 1, 1, &[]);
    let page = &libcups(&ready.path)[0];
    let screen = ready.preview(0, 595).unwrap();
    for (x, y, want) in [(90.0, 65.0, BLUE), (p.width - 50.0, p.height - 50.0, RED), (80.0, p.height - 80.0, [128; 3]), (165.0, p.height / 2.0 - 20.0, [0; 3]), (300.0, 20.0, WHITE)] {
        assert_eq!(page.at(360.0, x, y), want);
        let at = (y as usize * screen.width + x as usize) * 4;
        assert_eq!([screen.data[at + 2], screen.data[at + 1], screen.data[at]], want);
    }
    let (_, ready) = run(URF, p.width, p.height, 1, 1, &[("ColorModel", "Gray")]);
    let page = &libcups(&ready.path)[0];
    assert_eq!(page.at(360.0, 80.0, p.height - 80.0), [128]);
    assert_eq!(page.at(360.0, 90.0, 65.0), [((153 * 29 + 102 * 150 + 51 * 77) >> 8) as u8]);
}

#[test]
fn backs_are_turned_for_the_printer_and_upright_on_screen() {
    let p = a4();
    // cupsBackSide, long edge (across, down), short edge.
    let table = [("Normal", (false, false), (false, false)), ("Rotated", (true, true), (false, false)), ("ManualTumble", (false, false), (true, true)), ("Flipped", (false, true), (true, false))];
    for (back, long, short) in table {
        let ppd = low(&pwg()).replace("*cupsBackSide: Rotated", &format!("*cupsBackSide: {back}"));
        for (duplex, flips) in [("DuplexNoTumble", long), ("DuplexTumble", short)] {
            let (doc, ready) = run(&ppd, p.width, p.height, 2, 1, &[("Duplex", duplex)]);
            let pages = libcups(&ready.path);
            assert!(pages[0].rows == drawn(&doc, 0, &ready.spec), "{back} {duplex}: front");
            let mut want = drawn(&doc, 1, &ready.spec);
            if flips.0 {
                want.iter_mut().for_each(|r| *r = r.chunks_exact(3).rev().flatten().copied().collect());
            }
            if flips.1 {
                want.reverse();
            }
            assert!(pages[1].rows == want, "{back} {duplex}: back");
            let sign = |f: bool| if f { u32::MAX } else { 1 };
            assert_eq!(pages[1].head[50..52], [sign(flips.0), sign(flips.1)]);
            // Full size preview is the drawn sheet itself, whatever the printer needs.
            let screen = ready.preview(1, usize::MAX).unwrap();
            assert_eq!((screen.width, screen.height), (992, 1403));
            let straight = drawn(&doc, 1, &ready.spec);
            assert!(screen.data.chunks_exact(4).zip(straight.iter().flat_map(|r| r.chunks_exact(3))).all(|(s, d)| [s[2], s[1], s[0]] == d), "{back} {duplex}: preview");
        }
    }
}

#[test]
fn copies_are_whole_sets_that_start_on_a_front() {
    let p = a4();
    let (doc, ready) = run(&low(URF), p.width, p.height, 3, 2, &[("Duplex", "DuplexTumble")]);
    let pages = libcups(&ready.path);
    assert_eq!((pages.len(), ready.sheets.len()), (8, 4));
    for (i, page) in pages.iter().enumerate() {
        let white = page.rows.iter().all(|r| r.iter().all(|v| *v == 255));
        assert_eq!(white, i % 4 == 3, "page {i}");
        assert!(white || page.rows == drawn(&doc, i % 4, &ready.spec), "page {i}");
    }
    assert_eq!(libcups(&run(&low(URF), p.width, p.height, 3, 2, &[]).1.path).len(), 6);

    let sent = job_options(&cups::job_options("A4", 7, &[]));
    assert!(sent.contains(&("copies".into(), "1".into())) && sent.contains(&("print-scaling".into(), "none".into())));
}

#[test]
fn damaged_files_are_refused() {
    let p = a4();
    for ppd in [low(URF), low(&pwg())] {
        let (_, ready) = run(&ppd, p.width, p.height, 2, 1, &[]);
        let good = std::fs::read(&ready.path).unwrap();
        let bad = ready.path.with_extension("bad");
        let copy = Ready { path: bad.clone(), spec: ready.spec.clone(), copies: 1, bytes: ready.bytes, sheets: ready.sheets.clone() };
        let test = |bytes: &[u8]| {
            std::fs::write(&bad, bytes).unwrap();
            check(&copy, &Watch::NOBODY)
        };
        assert_eq!(test(&good), Ok(()));
        for cut in [0, 3, 11, 30, 500, good.len() / 3, ready.sheets[1].0 as usize, ready.sheets[1].0 as usize + 20, good.len() - 1] {
            assert!(test(&good[..cut]).is_err(), "cut at {cut}");
        }
        for at in (0..good.len()).step_by(good.len() / 60).chain([0, 4]) {
            let mut other = good.clone();
            other[at] ^= 0x15;
            // Some header bytes are free text or ignored; pixels, sizes and marks are not.
            let length = header(&ready.spec).len() as u64;
            let header = |s: &(u64, u64)| (s.0..s.0 + length).contains(&(at as u64));
            assert!(test(&other).is_err() || ready.sheets.iter().any(header) || (4..12).contains(&at), "byte {at}");
        }
        assert!(test(&[&good[..], &[0]].concat()).is_err());
        let first = ready.sheets[0].0 as usize;
        assert!(test(&[&good[..], &good[first..ready.sheets[1].0 as usize]].concat()).is_err());
        let (one, two) = (&good[first..ready.sheets[1].0 as usize], &good[ready.sheets[1].0 as usize..]);
        assert!(test(&[&good[..first], two, one].concat()).is_err(), "pages swapped");

        std::fs::write(&ready.path, &good[..good.len() / 2]).unwrap();
        assert!(ready.preview(1, 500).is_err());
    }
}

#[test]
fn unsupported_queues_fall_back_to_pdf() {
    let ok = |ppd: &str, picks: &[(&str, &str)]| plan(ppd, size(&a4()), &options(picks));
    assert!(ok(URF, &[]).is_ok());
    let without = |start: &str| URF.lines().filter(|l| !l.starts_with(start)).map(|l| format!("{l}\n")).collect::<String>();
    assert!(ok("", &[]).is_err());
    assert!(ok(&without("*cupsFilter2"), &[]).is_err());
    // Drivers that convert the images themselves, and printers that take PDF.
    for line in ["image/urf image/urf 100 some-filter", "application/vnd.cups-pdf application/pdf 10 -", "application/vnd.cups-raster image/urf 100 -"] {
        assert!(ok(&URF.replace("image/urf image/urf 100 -", line), &[]).is_err(), "{line}");
    }
    assert!(ok(&without("*cupsPrintQuality"), &[]).is_err());
    assert!(ok(&without("*ColorModel"), &[]).is_err());
    assert!(ok(&URF.replace("cupsColorSpace 19", "cupsColorSpace 1"), &[]).is_err());
    assert!(ok(&URF.replace("cupsBitsPerColor 8", "cupsBitsPerColor 16"), &[]).is_err());
    assert!(ok(&without("*cupsBackSide"), &[]).is_ok());
    assert!(ok(&without("*cupsBackSide"), &[("Duplex", "DuplexNoTumble")]).is_err());
    let mut four = options(&[]);
    four.iter_mut().filter(|o| o.0 == "number-up").for_each(|o| o.1 = "4".into());
    assert!(plan(URF, size(&a4()), &four).is_err());
    let wall = Paper { width: 3000.0, height: 4000.0, ..a4() };
    assert!(plan(URF, size(&wall), &options(&[("cupsPrintQuality", "High")])).is_err());

    // Rows CUPS would repeat to square the draft resolution are drawn instead.
    assert_eq!(ok(URF, &[("cupsPrintQuality", "Draft")]).unwrap().dpi, (360, 360));
    assert_eq!(ok(&pwg(), &[("cupsPrintQuality", "Draft")]).unwrap().dpi, (360, 180));

    let d = dir();
    pdf(&d.join("in.pdf"), 400.0, 400.0, 1);
    assert!(save(&d.join("in.pdf"), ok(URF, &[]).unwrap(), 1, &d.join("out.urf")).is_err());
    assert!(!d.join("out.urf").exists());
}

#[test]
fn cups_passes_the_right_format_and_is_caught_changing_the_wrong_one() {
    let p = a4();
    let d = dir();
    let urf = d.join("urf.ppd");
    let raster = d.join("pwg.ppd");
    std::fs::write(&urf, URF).unwrap();
    std::fs::write(&raster, pwg()).unwrap();
    let set = options(&[("ColorModel", "RGB"), ("Duplex", "DuplexNoTumble")]);
    let picks = [("Duplex", "DuplexNoTumble")];
    let (_, as_urf) = run(URF, p.width, p.height, 2, 1, &picks);
    let (_, as_pwg) = run(&pwg(), p.width, p.height, 2, 1, &picks);
    assert_eq!(as_urf.rehearse(&urf, &set, &Watch::NOBODY), Ok(()));
    assert_eq!(as_pwg.rehearse(&raster, &set, &Watch::NOBODY), Ok(()));
    let error = as_pwg.rehearse(&urf, &set, &Watch::NOBODY).unwrap_err().to_string();
    assert!(error.starts_with("o CUPS mudaria"), "{error}");
}

/// The same sheet through CUPS' own chain must give the same headers and put everything in the same place.
#[test]
fn agrees_with_what_cups_makes_from_the_pdf() {
    let p = a4();
    let d = dir();
    std::fs::write(d.join("urf.ppd"), URF).unwrap();
    for duplex in ["None", "DuplexNoTumble", "DuplexTumble"] {
        let picks = [("ColorModel", "RGB"), ("Duplex", duplex)];
        let (_, ready) = run(URF, p.width, p.height, 3, 2, &picks);
        let mut command = Command::new("/usr/sbin/cupsfilter");
        command.args(["-e", "-n", "2", "-i", "application/pdf", "-m", "printer/piduf", "-p"]).arg(d.join("urf.ppd"));
        for (k, v) in options(&picks).iter().filter(|o| o.0 != "copies") {
            command.arg("-o").arg(format!("{k}={v}"));
        }
        let result = command.arg(ready.path.with_file_name("sheet.pdf")).output().unwrap();
        assert!(result.status.success());
        assert_eq!(result.stdout[..44], std::fs::read(&ready.path).unwrap()[..44], "{duplex}: headers");
        std::fs::write(d.join("cups.urf"), &result.stdout).unwrap();
        let (ours, theirs) = (libcups(&ready.path), libcups(&d.join("cups.urf")));
        assert_eq!(ours.len(), theirs.len(), "{duplex}");
        for (i, (a, b)) in ours.iter().zip(&theirs).enumerate() {
            assert_eq!(a.head, b.head);
            // Two programs smooth edges differently, so only count pixels that are clearly another colour.
            let far = a.rows.iter().flatten().zip(b.rows.iter().flatten()).filter(|(a, b)| a.abs_diff(**b) > 128).count();
            let ink = a.rows.iter().flatten().filter(|v| **v < 200).count();
            assert!(far * 50 <= ink, "{duplex} page {i}: {far} of {ink}");
        }
    }
}

#[test]
fn the_queue_must_record_the_same_file() {
    let p = a4();
    let (_, ready) = run(URF, p.width, p.height, 1, 1, &[]);
    let size = std::fs::metadata(&ready.path).unwrap().len().div_ceil(1024).to_string();
    let mut job: Attrs = [("document-format-detected".to_string(), "image/urf".to_string()), ("job-k-octets".to_string(), size)].into();
    assert_eq!(ready.wrong_in_queue(&job), None);
    job.insert("job-k-octets".into(), "1".into());
    assert!(ready.wrong_in_queue(&job).is_some());
    job.insert("document-format-detected".into(), "application/octet-stream".into());
    assert!(ready.wrong_in_queue(&job).unwrap().starts_with("formato"));
    assert!(ready.wrong_in_queue(&Attrs::new()).is_some());
}

/// What each part of a print takes: PIDUF_PDF=<file> PIDUF_PAGES=<how many> ./dev test --release -- pixels_cost --ignored --nocapture
#[test]
#[ignore]
fn pixels_cost() {
    use crate::sheet::Plan;
    let d = dir();
    let var = |k: &str| std::env::var(k).unwrap();
    let source = std::sync::Arc::new(sheet::open(Path::new(&var("PIDUF_PDF"))).unwrap());
    let pages: Vec<usize> = (0..var("PIDUF_PAGES").parse().unwrap()).collect();
    let quality = std::env::var("PIDUF_QUALITY").unwrap_or("Normal".into());
    std::fs::write(d.join("q.ppd"), URF).unwrap();
    let time = std::cell::Cell::new(std::time::Instant::now());
    let lap = |what: &str| println!("{what}: {:.2} s", time.replace(std::time::Instant::now()).elapsed().as_secs_f64());
    let places = sheet::build(&source, &d.join("s.pdf"), &pages, &a4(), Scale::Fit, 0).unwrap().iter().map(|r| r.place).collect();
    lap("build the sheet");
    let checked = sheet::check(&Plan { source, paper: size(&a4()), places }, &d.join("s.pdf"), &Watch::NOBODY).unwrap();
    lap("compare with the original");
    let picks = options(&[("cupsPrintQuality", &quality)]);
    let spec = plan(URF, size(&a4()), &picks).unwrap();
    let doc = sheet::open(&d.join("s.pdf")).unwrap();
    page(&doc, &spec, 0, 1200, &|| false).unwrap();
    lap("one page for the screen");
    match draw(LIMITS, &doc, spec, 1, &d.join("s.urf"), &Watch::NOBODY) {
        Err(e) => lap(&format!("no page images: {e}")),
        Ok(ready) => {
            lap("draw");
            check(&ready, &Watch::NOBODY).unwrap();
            lap("read back");
            ready.rehearse(&d.join("q.ppd"), &picks, &Watch::NOBODY).unwrap();
            lap("ask CUPS");
            println!("{} MB", ready.bytes >> 20);
        }
    }
    cups::rehearse(&checked, &d.join("q.ppd").to_string_lossy(), &picks, &d, &Watch::NOBODY).unwrap();
    lap("the PDF path: CUPS' page filter and its comparison");
    println!("{}", std::fs::read_to_string("/proc/self/status").unwrap().lines().find(|l| l.starts_with("VmHWM")).unwrap());
}

#[test]
fn the_window_shows_the_pixels_of_the_file() {
    let p = a4();
    for (ppd, picks) in [(low(URF), vec![]), (low(&pwg()), vec![("Duplex", "DuplexNoTumble")]), (low(URF), vec![("ColorModel", "Gray")])] {
        let (sheet, ready) = run(&ppd, p.width, p.height, 2, 1, &picks);
        for i in 0..2 {
            let (shown, mark) = page(&sheet, &ready.spec, i, 700, &|| false).unwrap();
            assert_eq!(Some(mark), ready.mark(i));
            assert!(shown.data == ready.preview(i, 700).unwrap().data);
        }
        let (_, front) = page(&sheet, &ready.spec, 0, 700, &|| false).unwrap();
        assert_ne!(Some(front), ready.mark(1));
        assert_eq!(page(&sheet, &ready.spec, 0, 700, &|| true).err(), Some(Halt::Cancelled));
    }
    let spec = plan(URF, size(&p), &options(&[])).unwrap();
    assert_ne!(spec.name(), plan(URF, size(&p), &options(&[("cupsPrintQuality", "High")])).unwrap().name());
}

#[test]
fn a_long_job_tells_its_pages_stops_when_asked_and_leaves_nothing() {
    let p = a4();
    let (_, ready) = run(&low(URF), p.width, p.height, 3, 1, &[]);
    let from = ready.path.with_file_name("sheet.pdf");
    let out = ready.path.with_file_name("again.urf");
    let (drawn, read) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
    let go = |stop: usize| {
        drawn.borrow_mut().clear();
        read.borrow_mut().clear();
        let stopped = || drawn.borrow().len() + read.borrow().len() >= stop;
        let (draws, reads) = (|n, of| drawn.borrow_mut().push((n, of)), |n, of| read.borrow_mut().push((n, of)));
        write(&Checked::trust(&from), ready.spec.clone(), 2, &out, &Watch { page: &draws, stopped: &stopped }, &Watch { page: &reads, stopped: &stopped })
    };
    assert!(go(99).is_ok());
    assert_eq!(*drawn.borrow(), [(1, 3), (2, 3), (3, 3)]);
    assert_eq!(*read.borrow(), [(1, 6), (2, 6), (3, 6), (4, 6), (5, 6), (6, 6)]);
    for stop in [2, 5] {
        assert_eq!(go(stop).err(), Some(Halt::Cancelled));
        assert!(!out.exists());
    }
}

/// Draws `pages` pages for a low resolution printer under these limits: the result, and how many pages it began.
fn limited(pages: usize, copies: usize, bytes: u64, page_time: Duration) -> (Result<u64, String>, usize) {
    let p = a4();
    let d = dir();
    pdf(&d.join("in.pdf"), p.width, p.height, pages);
    let spec = plan(&low(URF), size(&p), &options(&[("ColorModel", "Gray")])).unwrap();
    let (begun, start) = (std::cell::Cell::new(0), Instant::now());
    // A clock that only moves with each page.
    let now = || start + page_time * begun.get() as u32;
    let page = |n: usize, _: usize| begun.set(n);
    let out = d.join("out.urf");
    let limits = Limits { bytes, time: LIMITS.time, now: &now };
    let result = write_within(limits, &Checked::trust(&d.join("in.pdf")), spec, copies, &out, &Watch { page: &page, stopped: &|| false }, &Watch::NOBODY);
    assert_eq!(out.exists(), result.is_ok(), "a file of a refused job stayed");
    (result.map(|r| r.bytes).map_err(|h| h.to_string()), begun.get())
}

const TOO_BIG: &str = "impressão grande demais para mandar pronta";

#[test]
fn a_job_over_two_gigabytes_goes_as_a_pdf() {
    assert_eq!(LIMITS.bytes, 2 * 1024 * 1024 * 1024);
    let none = Duration::ZERO;
    let (whole, _) = limited(4, 3, LIMITS.bytes, none);
    // The start of the file is not counted.
    let whole = whole.unwrap() - start(Format::Urf).len() as u64;
    assert!(limited(4, 3, whole, none).0.is_ok(), "exactly at the limit");
    assert_eq!(limited(4, 3, whole - 1, none).0.unwrap_err(), TOO_BIG);
    // One copy fits where three do not.
    assert!(limited(4, 1, whole / 3, none).0.is_ok());
    // A long job stops as soon as it is clear where it goes, and not for being a little over.
    let sheet = whole / 12;
    let (result, begun) = limited(40, 1, sheet * 20, none);
    assert_eq!((result.unwrap_err().as_str(), begun), (TOO_BIG, 10));
    assert!(limited(14, 1, sheet * 20, none).0.is_ok());
}

#[test]
fn a_job_over_fifteen_minutes_goes_as_a_pdf() {
    assert_eq!(LIMITS.time, Duration::from_secs(900));
    let minutes = |m: u64| Duration::from_secs(60 * m);
    let run = |pages: usize, each: Duration| {
        let (result, begun) = limited(pages, 1, LIMITS.bytes, each);
        (result.err(), begun)
    };
    assert_eq!(run(12, Duration::from_secs(75)), (None, 12));
    // 12 pages of 80 seconds are 16 minutes, known after the tenth.
    assert_eq!(run(12, Duration::from_secs(80)), (Some(TOO_BIG.into()), 10));
    // Short jobs of heavy pages are not told in advance, but do not go on past the limit.
    assert_eq!(run(5, minutes(8)), (Some(TOO_BIG.into()), 2));
    // The last page is already drawn: nothing is gained by starting again.
    assert_eq!(run(2, minutes(8)), (None, 2));
}
