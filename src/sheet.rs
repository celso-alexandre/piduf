use crate::compare::{self, Spot};
use crate::pdf::{Document, Doubt, Placement, write_sheets};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MM: f64 = 72.0 / 25.4;
const TOLERANCE: f64 = 1.5;

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct Paper {
    pub key: String,
    pub width: f64,
    pub height: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    Actual,
    Fit,
}

#[derive(Debug)]
pub struct PageReport {
    pub page: usize,
    pub scale: f64,
    pub fit_scale: f64,
    /// The sheet is read lying down, whatever the turn of the art on it.
    pub rotated: bool,
    pub too_big: bool,
    pub cut: bool,
    pub place: Placement,
}

/// Writes the sheets exactly as the printer feeds them: portrait paper, final size.
/// A landscape page is laid on its side, top to the left; `clockwise` turns the art on the sheet on top
/// of that. The user's clockwise becomes the counter clockwise of `Placement` here and nowhere else.
pub fn build(doc: &Document, out: &Path, pages: &[usize], paper: &Paper, scale: Scale, clockwise: u32) -> Result<Vec<PageReport>, String> {
    let mut places = Vec::new();
    let mut reports = Vec::new();
    for &page in pages {
        let &(w, h) = doc.sizes.get(page).ok_or("página não existe")?;
        let rotated = w > h + 0.5;
        let left = (if rotated { 90 } else { 0 } + 360 - clockwise % 360) % 360;
        let (sw, sh) = if left % 180 == 90 { (h, w) } else { (w, h) };
        let (mx, my) = (paper.left.max(paper.right), paper.top.max(paper.bottom));
        let fit_scale = ((paper.width - 2.0 * mx) / sw).min((paper.height - 2.0 * my) / sh);
        let k = if scale == Scale::Fit { fit_scale } else { 1.0 };
        let place = Placement { page, scale: k, left: left as f64 };
        places.push(place);
        reports.push(PageReport {
            page: page + 1,
            scale: k,
            fit_scale,
            rotated,
            too_big: sw * k > paper.width + TOLERANCE || sh * k > paper.height + TOLERANCE,
            cut: false,
            place,
        });
    }
    write_sheets(doc, out, paper.width, paper.height, &places)?;
    let built = open(out)?;
    for (i, report) in reports.iter_mut().enumerate() {
        report.cut = ink_outside(&built, i, paper)?;
    }
    Ok(reports)
}

pub fn open(path: &Path) -> Result<Document, String> {
    Document::open_plain(path, None).map_err(|e| format!("não consegui reler a folha: {e:?}"))
}

/// What a sheet file was built from, kept to check it before printing.
pub struct Plan {
    pub source: Arc<Document>,
    pub paper: (f64, f64),
    pub places: Vec<Placement>,
}

/// Something to read before printing: the pages, from 1, and what is wrong with them.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub kind: Doubt,
    pub pages: Vec<usize>,
    pub title: String,
    pub text: String,
}

/// What is known so far about these pages, from 0. More may turn up when they are drawn in full.
pub fn notes(doc: &Document, pages: impl IntoIterator<Item = usize>) -> Vec<Note> {
    let mut found: BTreeMap<Doubt, BTreeSet<usize>> = BTreeMap::new();
    for page in pages {
        for doubt in doc.doubts(page) {
            found.entry(doubt).or_default().insert(page + 1);
        }
    }
    let note = |(doubt, pages): (Doubt, BTreeSet<usize>)| {
        let pages: Vec<usize> = pages.into_iter().collect();
        let one = pages.len() == 1;
        let who = written(&pages);
        let say = |a: &str, b: &str| (if one { a } else { b }).to_string();
        let (title, text) = match doubt {
            Doubt::Damaged => (
                say(&format!("A página {who} está danificada"), &format!("As páginas {who} estão danificadas")),
                say("Falta uma parte dela. Veja na folha se dá para usar assim.", "Faltam partes delas. Veja nas folhas se dá para usar assim."),
            ),
            Doubt::NoSize => (
                say(&format!("A página {who} não diz o tamanho dela"), &format!("As páginas {who} não dizem o tamanho delas")),
                "O Piduf usou Carta, 216 x 279 mm. O tamanho certo pode ser outro.".to_string(),
            ),
            Doubt::Unchecked => (say(&format!("Não consegui conferir o tamanho da página {who}"), &format!("Não consegui conferir o tamanho das páginas {who}")), "Meça a primeira folha antes de usar as outras.".to_string()),
        };
        Note { kind: doubt, pages, title, text }
    };
    found.into_iter().map(note).collect()
}

/// 1, 2, 3 and 7 as "1 a 3 e 7".
fn written(pages: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &p in pages {
        match runs.last_mut() {
            Some(last) if last.1 + 1 == p => last.1 = p,
            _ => runs.push((p, p)),
        }
    }
    let mut parts: Vec<String> = Vec::new();
    for (a, b) in runs {
        match b - a {
            0 => parts.push(a.to_string()),
            1 => parts.extend([a.to_string(), b.to_string()]),
            _ => parts.push(format!("{a} a {b}")),
        }
    }
    let last = parts.pop().unwrap_or_default();
    if parts.is_empty() { last } else { format!("{} e {last}", parts.join(", ")) }
}

/// Why nothing was printed. `mark` is the sheet, from 0, and the area that differs on it:
/// left, top, width and height as fractions of the sheet file.
#[derive(Debug, PartialEq)]
pub enum Halt {
    Cancelled,
    Wrong { text: String, mark: Option<(usize, [f64; 4])> },
    /// The user has not agreed to print these pages as they are.
    Doubtful(Vec<Note>),
}

impl From<String> for Halt {
    fn from(text: String) -> Self {
        Halt::Wrong { text, mark: None }
    }
}

impl std::fmt::Display for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Halt::Cancelled => f.write_str("cancelado"),
            Halt::Wrong { text, .. } => f.write_str(text),
            Halt::Doubtful(notes) => f.write_str(&notes.iter().map(|n| format!("{}.\n{}", n.title, n.text)).collect::<Vec<_>>().join("\n")),
        }
    }
}

impl Halt {
    pub fn at(text: String, sheet: usize, spot: &Spot, (w, h): (f64, f64)) -> Self {
        let [left, top, right, bottom] = spot.area.map(|v| v as f64 / compare::SCALE);
        Halt::Wrong { text, mark: Some((sheet, [left / w, top / h, (right - left) / w, (bottom - top) / h])) }
    }
}

/// Follows a check: hears about each page, and may stop it.
pub struct Watch<'a> {
    pub page: &'a dyn Fn(usize, usize),
    pub stopped: &'a dyn Fn() -> bool,
}

impl Watch<'_> {
    pub const NOBODY: Watch<'static> = Watch { page: &|_, _| (), stopped: &|| false };

    pub fn at(&self, page: usize, of: usize) -> Result<(), Halt> {
        (self.page)(page, of);
        if (self.stopped)() { Err(Halt::Cancelled) } else { Ok(()) }
    }
}

/// A sheet file that matches the original. Only `check` makes one, and only this can be queued.
#[derive(Debug)]
pub struct Checked(PathBuf);

impl Checked {
    #[cfg(test)]
    pub fn trust(path: &Path) -> Self {
        Checked(path.to_path_buf())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// Draws every original page straight where it belongs and compares it with the built sheet.
pub fn check(plan: &Plan, path: &Path, watch: &Watch) -> Result<Checked, Halt> {
    let sheet = open(path)?;
    if sheet.sizes.len() != plan.places.len() {
        return Err(format!("A impressão teria {} folhas em vez de {}.", sheet.sizes.len(), plan.places.len()).into());
    }
    for (i, place) in plan.places.iter().enumerate() {
        watch.at(i + 1, plan.places.len())?;
        let page = place.page + 1;
        let (w, h) = sheet.sizes[i];
        if (w - plan.paper.0).abs() > 0.5 || (h - plan.paper.1).abs() > 0.5 {
            return Err(format!("A folha da página {page} ficou com o tamanho errado.").into());
        }
        let spot = compare_page(plan, &sheet, i).ok_or_else(|| format!("Não consegui comparar a página {page} com o PDF original."))?;
        if spot.differs() {
            let mm = |v: usize| v as f64 / compare::SCALE / MM;
            eprintln!("piduf: page {page} differs {:.0} mm from the left, {:.0} mm from the top, score {:.1}", mm(spot.x), mm(spot.y), spot.score);
            return Err(Halt::at(format!("A página {page} sairia diferente do PDF original na área marcada."), i, &spot, plan.paper));
        }
    }
    Ok(Checked(path.to_path_buf()))
}

fn compare_page(plan: &Plan, sheet: &Document, i: usize) -> Option<Spot> {
    let wanted = plan.source.placed(plan.places.get(i)?, plan.paper, compare::SCALE)?;
    let built = sheet.placed(&Placement { page: i, scale: 1.0, left: 0.0 }, plan.paper, compare::SCALE)?;
    Some(compare::worst(&wanted, &built))
}

fn ink_outside(doc: &Document, page: usize, paper: &Paper) -> Result<bool, String> {
    let picture = doc.raster(page, 1.0, true).ok_or("não consegui conferir as margens")?;
    let (w, h) = (picture.width, picture.height);
    let (left, right) = (paper.left as usize, w - paper.right as usize);
    let (top, bottom) = (paper.top as usize, h - paper.bottom as usize);
    let grey = picture.grey();
    let ink = grey.iter().enumerate().filter(|&(i, &v)| {
        let (x, y) = (i % w, i / w);
        v < 245 && (x < left || x >= right || y < top || y >= bottom)
    });
    Ok(ink.count() > 8)
}

#[cfg(test)]
pub fn difference(a: &Document, b: &Document) -> f64 {
    if a.sizes.len() != b.sizes.len() {
        return 1.0;
    }
    let mut worst: f64 = 0.0;
    for i in 0..a.sizes.len() {
        worst = worst.max(page_difference(a, b, i));
    }
    worst
}

/// 0 = same sheet, 1 = nothing in common, relative to the ink on the page.
pub fn page_difference(a: &Document, b: &Document, i: usize) -> f64 {
    let ((wa, ha), (wb, hb)) = (a.sizes[i], b.sizes[i]);
    if (wa - wb).abs() > 3.0 || (ha - hb).abs() > 3.0 {
        return 1.0;
    }
    let (Some(pa), Some(pb)) = (a.raster(i, 40.0 / 72.0, true), b.raster(i, 40.0 / 72.0, true)) else { return 1.0 };
    let (ga, gb) = (pa.grey(), pb.grey());
    let (mut ink, mut moved) = (0u64, 0u64);
    for y in 0..pa.height.min(pb.height) {
        for x in 0..pa.width.min(pb.width) {
            let (va, vb) = (ga[y * pa.width + x], gb[y * pb.width + x]);
            ink += 255 - va.min(vb) as u64;
            let d = va.abs_diff(vb);
            moved += if d > 24 { d as u64 } else { 0 };
        }
    }
    if ink > 0 { moved as f64 / ink as f64 } else { 0.0 }
}

/// The part of a sheet that differs most, which may be small even if the sheet as a whole looks the same.
pub fn local_difference(a: &Document, b: &Document, i: usize) -> Option<Spot> {
    Some(compare::worst(&a.raster(i, compare::SCALE, true)?, &b.raster(i, compare::SCALE, true)?))
}

/// "1-3, 5" into zero based pages; empty means all.
pub fn parse_pages(text: &str, total: usize) -> Result<Vec<usize>, String> {
    if text.trim().is_empty() {
        return Ok((0..total).collect());
    }
    let wrong = || format!("Páginas inválidas. Este PDF tem {total}.");
    let mut out = Vec::new();
    for part in text.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let first: usize = a.trim().parse().map_err(|_| wrong())?;
        let last = if b.trim().is_empty() { total } else { b.trim().parse().map_err(|_| wrong())? };
        if first < 1 || first > last || last > total {
            return Err(wrong());
        }
        out.extend(first - 1..last);
    }
    if out.is_empty() { Err(wrong()) } else { Ok(out) }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::selftest::{make, make_with};

    pub fn a4() -> Paper {
        let m = 3.0 * MM;
        Paper { key: "A4".into(), width: 210.0 * MM, height: 297.0 * MM, left: m, right: m, top: m, bottom: m }
    }

    pub fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("folha-test-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn dark(doc: &Document, x: f64, y: f64) -> bool {
        let p = doc.raster(0, 1.0, true).unwrap();
        p.grey()[y as usize * p.width + x as usize] < 60
    }

    fn run(name: &str, w: f64, h: f64, bleed: bool, scale: Scale, turn: u32) -> (Vec<PageReport>, Document, Document) {
        let d = dir(name);
        make(&d.join("in.pdf"), w, h, bleed).unwrap();
        let doc = open(&d.join("in.pdf")).unwrap();
        let r = build(&doc, &d.join("out.pdf"), &[0], &a4(), scale, turn).unwrap();
        (r, doc, open(&d.join("out.pdf")).unwrap())
    }

    #[test]
    fn landscape_is_turned_at_full_size() {
        let p = a4();
        let (r, _, out) = run("land", p.height, p.width, false, Scale::Actual, 0);
        assert!((out.sizes[0].0 - p.width).abs() < 0.1 && (out.sizes[0].1 - p.height).abs() < 0.1);
        assert!(r[0].rotated && r[0].scale == 1.0 && !r[0].cut && !r[0].too_big);
        assert!(dark(&out, 65.0, p.height - 90.0));
    }

    #[test]
    fn portrait_is_untouched() {
        let p = a4();
        let (r, src, out) = run("port", p.width, p.height, false, Scale::Actual, 0);
        assert!(!r[0].rotated && dark(&out, 90.0, 65.0));
        assert!(difference(&src, &out) < 0.02);
    }

    /// Which corner of the sheet, read as it is shown, holds the big mark of `make`: in the sheet file
    /// and in the picture of the original it is checked against.
    fn corners(w: f64, h: f64, clockwise: u32) -> ([&'static str; 2], PageReport) {
        let (mut r, source, out) = run(&format!("corner{w:.0}-{clockwise}"), w, h, false, Scale::Fit, clockwise);
        let r = r.remove(0);
        let wanted = source.placed(&r.place, (a4().width, a4().height), 1.0).unwrap();
        let found = [out.raster(0, 1.0, true).unwrap(), wanted].map(|p| {
            let p = if r.rotated { p.turned() } else { p };
            let (grey, w, h) = (p.grey(), p.width, p.height);
            let ink = |x0: usize, y0: usize| (y0..y0 + h / 2).flat_map(|y| (x0..x0 + w / 2).map(move |x| y * w + x)).filter(|&i| grey[i] < 60).count();
            let all = [("top left", ink(0, 0)), ("top right", ink(w / 2, 0)), ("bottom right", ink(w / 2, h / 2)), ("bottom left", ink(0, h / 2))];
            all.into_iter().max_by_key(|c| c.1).unwrap().0
        });
        (found, r)
    }

    #[test]
    fn turns_go_clockwise_on_a_sheet_that_stays() {
        let p = a4();
        for (w, h) in [(p.width, p.height), (p.height, p.width)] {
            for (turn, want) in [(0, "top left"), (90, "top right"), (180, "bottom right"), (270, "bottom left"), (360, "top left")] {
                let (got, r) = corners(w, h, turn);
                assert_eq!(got, [want; 2], "{w:.0} x {h:.0} turned {turn}");
                assert_eq!(r.rotated, w > h, "the sheet moved at {turn}");
                let fit = if turn % 180 == 90 { 0.687 } else { 0.971 };
                assert!((r.fit_scale - fit).abs() < 0.002, "{turn}: {}", r.fit_scale);
            }
            assert!(run("turned", w, h, false, Scale::Actual, 90).0[0].too_big);
            assert!(!run("turned", w, h, false, Scale::Actual, 180).0[0].too_big);
        }
    }

    #[test]
    fn check_tells_each_page_and_stops_when_asked() {
        use std::cell::RefCell;
        let d = dir("watch");
        let (w, h) = (a4().width, a4().height);
        let source = Arc::new(Busy::default().file(&d.join("in.pdf"), w, h));
        let places = vec![Placement { page: 0, scale: 1.0, left: 0.0 }; 3];
        write_sheets(&source, &d.join("out.pdf"), w, h, &places).unwrap();
        let plan = Plan { source, paper: (w, h), places };
        let seen = RefCell::new(Vec::new());
        let page = |n, of| seen.borrow_mut().push((n, of));
        assert!(check(&plan, &d.join("out.pdf"), &Watch { page: &page, stopped: &|| false }).is_ok());
        assert_eq!(*seen.borrow(), [(1, 3), (2, 3), (3, 3)]);
        seen.borrow_mut().clear();
        let stopped = check(&plan, &d.join("out.pdf"), &Watch { page: &page, stopped: &|| seen.borrow().len() == 2 });
        assert_eq!(stopped.unwrap_err(), Halt::Cancelled);
        assert_eq!(seen.borrow().len(), 2);
    }

    #[test]
    fn the_marked_area_holds_what_is_missing() {
        let results = try_check("area", &Busy { code: false, ..Busy::default() }, |_| ());
        let (_, Err(Halt::Wrong { mark: Some((0, [x, y, w, h])), .. })) = &results[0] else { panic!("{:?}", results[0]) };
        // The code of `Busy` is 30 points wide, near the bottom right corner.
        let (left, top) = ((a4().width - 56.0) / a4().width, (a4().height - 54.0) / a4().height);
        assert!((x - left).abs() < 0.03 && (y - top).abs() < 0.03, "{x} {y}");
        assert!(*w > 0.03 && *w < 0.1 && *h > 0.02 && *h < 0.07, "{w} {h}");
    }

    #[test]
    fn never_shrinks_unasked() {
        let (r, _, _) = run("big", 842.0, 1191.0, false, Scale::Actual, 0);
        assert!(r[0].scale == 1.0 && r[0].too_big);
    }

    #[test]
    fn bleed_is_reported_and_fit_clears_it() {
        let p = a4();
        assert!(run("bleed", p.height, p.width, true, Scale::Actual, 0).0[0].cut);
        let fit = run("fit", p.height, p.width, true, Scale::Fit, 0).0;
        assert!(!fit[0].cut && fit[0].scale < 1.0 && fit[0].scale > 0.95);
    }

    #[test]
    fn difference_catches_upside_down_and_shrink() {
        let p = a4();
        let good = run("good", p.width, p.height, false, Scale::Actual, 0).2;
        assert!(difference(&good, &run("flip", p.width, p.height, false, Scale::Actual, 180).2) > 0.2);
        assert!(difference(&good, &run("small", p.width, p.height, false, Scale::Fit, 0).2) > 0.12);
    }

    #[test]
    fn page_lists_read_well() {
        for (pages, text) in [(vec![3], "3"), (vec![2, 5], "2 e 5"), (vec![1, 2, 3, 7], "1 a 3 e 7"), (vec![1, 2, 4], "1, 2 e 4")] {
            assert_eq!(written(&pages), text);
        }
    }

    #[test]
    fn page_ranges() {
        assert_eq!(parse_pages("1-3, 5", 6).unwrap(), [0, 1, 2, 4]);
        assert_eq!(parse_pages("4-", 6).unwrap(), [3, 4, 5]);
        assert_eq!(parse_pages(" ", 2).unwrap(), [0, 1]);
        for bad in ["0", "7", "3-1", "a", ","] {
            assert!(parse_pages(bad, 6).is_err(), "{bad}");
        }
    }

    /// A busy page: colour logo, lines of text, hairlines, see-through shapes and a QR code, on any page size.
    pub struct Busy {
        pub logo: &'static str,
        pub code: bool,
        /// Extra transform of the whole content.
        pub moved: String,
    }

    impl Default for Busy {
        fn default() -> Self {
            Busy { logo: "0.8 0.1 0.1", code: true, moved: String::new() }
        }
    }

    impl Busy {
        fn body(&self, w: f64, h: f64) -> String {
            let mut out = format!("{} cm 0.93 0.95 1 rg 12 12 {} {} re f {} rg 24 {} 30 24 re f 0 g ", if self.moved.is_empty() { "1 0 0 1 0 0" } else { &self.moved }, w - 24.0, h - 24.0, self.logo, h - 48.0);
            let mut y = h - 62.0;
            while y > 22.0 {
                let text = "Pague em qualquer banco 0123456789 ".repeat(((w - 80.0) / 170.0) as usize);
                out += &format!("BT /F 9 Tf 24 {y} Td ({text}) Tj ET 0.2 w 24 {} m {} {} l S ", y - 3.0, w - 62.0, y - 3.0);
                y -= 13.0;
            }
            out += &format!("q /Half gs 0 0.4 0.8 rg {} {} 40 30 re f /Multiply gs 1 0.8 0 rg {} {} 40 30 re f Q ", w * 0.4, h * 0.5, w * 0.4 + 15.0, h * 0.5 + 10.0);
            if self.code {
                for i in 0..625u32 {
                    if i.wrapping_mul(2654435761) >> 31 == 1 {
                        out += &format!("{} {} 1.2 1.2 re ", w - 56.0 + (i % 25) as f64 * 1.2, 24.0 + (i / 25) as f64 * 1.2);
                    }
                }
                out += "f";
            }
            out
        }

        pub fn file(&self, path: &Path, w: f64, h: f64) -> Document {
            make_with(path, w, h, &self.body(w, h)).unwrap();
            open(path).unwrap()
        }
    }

    const SHAPES: [(&str, f64, f64, Scale, u32); 11] = [
        ("normal", 210.0, 297.0, Scale::Actual, 0),
        ("landscape", 297.0, 210.0, Scale::Actual, 0),
        ("fit", 210.0, 297.0, Scale::Fit, 0),
        ("fit from A3", 420.0, 297.0, Scale::Fit, 0),
        ("half turn", 210.0, 297.0, Scale::Actual, 180),
        ("quarter turn", 210.0, 297.0, Scale::Fit, 90),
        ("three quarters", 210.0, 297.0, Scale::Fit, 270),
        ("landscape quarter turn", 297.0, 210.0, Scale::Fit, 90),
        ("landscape three quarters", 297.0, 210.0, Scale::Fit, 270),
        ("landscape half turn", 297.0, 210.0, Scale::Actual, 180),
        ("card", 90.0, 55.0, Scale::Actual, 0),
    ];

    /// Builds `right`, then checks the sheet that `wrong` would give in its place.
    fn try_check(name: &str, wrong: &Busy, spoil: impl Fn(&mut Placement)) -> Vec<(&'static str, Result<Checked, Halt>)> {
        let d = dir(name);
        let paper = a4();
        SHAPES
            .iter()
            .map(|&(label, w, h, scale, turn)| {
                let (w, h) = (w * MM, h * MM);
                let source = Arc::new(Busy::default().file(&d.join("in.pdf"), w, h));
                let place = build(&source, &d.join("out.pdf"), &[0], &paper, scale, turn).unwrap()[0].place;
                let mut placed = place;
                spoil(&mut placed);
                write_sheets(&wrong.file(&d.join("wrong.pdf"), w, h), &d.join("out.pdf"), paper.width, paper.height, &[placed]).unwrap();
                let plan = Plan { source, paper: (paper.width, paper.height), places: vec![place] };
                (label, check(&plan, &d.join("out.pdf"), &Watch::NOBODY))
            })
            .collect()
    }

    fn all_refused(results: Vec<(&str, Result<Checked, Halt>)>) {
        for (label, r) in results {
            let Err(Halt::Wrong { text, mark: Some((0, area)) }) = r else { panic!("{label}: {r:?}") };
            assert_eq!(text, "A página 1 sairia diferente do PDF original na área marcada.", "{label}");
            assert!(area[0] >= 0.0 && area[1] >= 0.0 && area[0] + area[2] <= 1.001 && area[1] + area[3] <= 1.001, "{label}: {area:?}");
        }
    }

    #[test]
    fn check_accepts_good_sheets() {
        for (label, r) in try_check("ok", &Busy::default(), |_| ()) {
            assert!(r.is_ok(), "{label}: {r:?}");
        }
    }

    #[test]
    fn check_accepts_pages_larger_than_the_paper() {
        let d = dir("larger");
        let source = Arc::new(Busy::default().file(&d.join("in.pdf"), 842.0, 1191.0));
        for turn in [0, 90, 180, 270] {
            let places = build(&source, &d.join("out.pdf"), &[0], &a4(), Scale::Actual, turn).unwrap().iter().map(|r| r.place).collect();
            check(&Plan { source: source.clone(), paper: (a4().width, a4().height), places }, &d.join("out.pdf"), &Watch::NOBODY).unwrap();
        }
    }

    #[test]
    fn check_catches_a_missing_code() {
        all_refused(try_check("code", &Busy { code: false, ..Busy::default() }, |_| ()));
    }

    #[test]
    fn check_catches_a_changed_colour() {
        all_refused(try_check("colour", &Busy { logo: "0.1 0.45 0.1", ..Busy::default() }, |_| ()));
    }

    #[test]
    fn check_catches_a_shift() {
        for moved in ["1 0 0 1 5.67 0", "1 0 0 1 0 5.67"] {
            all_refused(try_check("shift", &Busy { moved: moved.into(), ..Busy::default() }, |_| ()));
        }
    }

    #[test]
    fn check_catches_a_mirrored_page() {
        let d = dir("mirror");
        let source = Arc::new(Busy::default().file(&d.join("in.pdf"), a4().width, a4().height));
        let mirrored = Busy { moved: format!("-1 0 0 1 {} 0", a4().width), ..Busy::default() }.file(&d.join("wrong.pdf"), a4().width, a4().height);
        let places = build(&mirrored, &d.join("out.pdf"), &[0], &a4(), Scale::Actual, 0).unwrap().iter().map(|r| r.place).collect();
        assert!(check(&Plan { source, paper: (a4().width, a4().height), places }, &d.join("out.pdf"), &Watch::NOBODY).is_err());
    }

    #[test]
    fn check_catches_a_wrong_scale() {
        all_refused(try_check("scale", &Busy::default(), |p| p.scale *= 0.97));
    }

    #[test]
    fn check_catches_upside_down() {
        all_refused(try_check("upside", &Busy::default(), |p| p.left += 180.0));
    }

    #[test]
    fn check_names_the_page_and_counts_sheets() {
        let d = dir("names");
        let (w, h) = (a4().width, a4().height);
        let source = Arc::new(Busy::default().file(&d.join("in.pdf"), w, h));
        let place = Placement { page: 0, scale: 1.0, left: 0.0 };
        let plan = Plan { source, paper: (w, h), places: vec![place, place] };
        write_sheets(&plan.source, &d.join("out.pdf"), w, h, &[place]).unwrap();
        let why = || match check(&plan, &d.join("out.pdf"), &Watch::NOBODY) {
            Err(Halt::Wrong { text, .. }) => text,
            other => panic!("{other:?}"),
        };
        assert!(why().contains("1 folhas em vez de 2"));
        write_sheets(&plan.source, &d.join("out.pdf"), w + 9.0, h, &[place, place]).unwrap();
        assert!(why().contains("tamanho errado"));
    }

    /// PIDUF_LIST=<file with one path a line> cargo test --release real_files -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_files_raise_no_alarm() {
        let list = std::fs::read_to_string(std::env::var("PIDUF_LIST").unwrap()).unwrap();
        let out = dir("real").join("out.pdf");
        let paper = a4();
        let (mut scores, mut times, mut files) = (Vec::new(), Vec::new(), 0);
        for (n, file) in list.lines().enumerate() {
            let Ok(doc) = Document::open(Path::new(file), None) else { continue };
            files += 1;
            let source = Arc::new(doc);
            let pages: Vec<usize> = (0..source.sizes.len()).step_by(source.sizes.len().div_ceil(12)).collect();
            for (scale, turn) in [(Scale::Actual, 0), (Scale::Fit, 0), (Scale::Actual, 180)] {
                let places = build(&source, &out, &pages, &paper, scale, turn).unwrap().iter().map(|r| r.place).collect();
                let plan = Plan { source: source.clone(), paper: (paper.width, paper.height), places };
                let sheet = open(&out).unwrap();
                for i in 0..pages.len() {
                    let start = std::time::Instant::now();
                    let spot = compare_page(&plan, &sheet, i).unwrap();
                    times.push(start.elapsed().as_millis());
                    scores.push(spot.score);
                    if spot.score > 0.5 {
                        println!("file {n} page {} {scale:?} {turn}: {spot:?}", pages[i] + 1);
                    }
                }
            }
            for note in notes(&source, 0..source.sizes.len()) {
                println!("file {n}: {}", note.title);
            }
        }
        scores.sort_by(f64::total_cmp);
        times.sort();
        let at = |part: usize| (scores.len() - 1) * part / 100;
        println!("{files} files, {} checks", scores.len());
        for part in [50, 90, 99, 100] {
            println!("{part}%: score {:.2}, {} ms", scores[at(part)], times[at(part)]);
        }
        assert!(scores.iter().all(|s| *s <= 1.0));
    }

    /// PIDUF_PDF=<file> cargo test --release stress -- --ignored --nocapture
    #[test]
    #[ignore]
    fn stress_drawing_is_stable() {
        let source = PathBuf::from(std::env::var("PIDUF_PDF").unwrap());
        let d = dir("stress");
        let doc = open(&source).unwrap();
        build(&doc, &d.join("s.pdf"), &[0], &a4(), Scale::Actual, 0).unwrap();
        let sheet = open(&d.join("s.pdf")).unwrap();
        let hash = |p: crate::pdf::Picture| p.data.iter().fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(*b as u64));
        let scales = [0.17, 1.0, 1.5, 2.12, 2.9];
        let want: Vec<u64> = scales.iter().map(|k| hash(sheet.raster(0, *k, true).unwrap())).collect();
        std::thread::scope(|s| {
            for t in 0..6 {
                let (doc, sheet, want, d) = (&doc, &sheet, &want, &d);
                s.spawn(move || {
                    for round in 0..25 {
                        let i = (round + t) % scales.len();
                        if t == 0 {
                            build(doc, &d.join("again.pdf"), &[0], &a4(), Scale::Actual, 0).unwrap();
                            let again = open(&d.join("again.pdf")).unwrap();
                            assert_eq!(hash(again.raster(0, scales[i], true).unwrap()), want[i], "rebuilt sheet, scale {}", scales[i]);
                        } else {
                            assert_eq!(hash(sheet.raster(0, scales[i], true).unwrap()), want[i], "thread {t}, scale {}", scales[i]);
                        }
                    }
                });
            }
        });
        println!("source vs sheet: {:.4}", difference(&doc, &sheet));
    }
}
