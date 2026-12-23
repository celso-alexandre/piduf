use crate::pdf::{Document, Placement, write_sheets};
use std::path::Path;

pub const MM: f64 = 72.0 / 25.4;
const TOLERANCE: f64 = 1.5;

#[derive(Clone, Debug, PartialEq)]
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
    pub rotated: bool,
    pub too_big: bool,
    pub cut: bool,
}

/// Writes the sheets exactly as the printer feeds them: portrait paper, final size.
pub fn build(doc: &Document, out: &Path, pages: &[usize], paper: &Paper, scale: Scale, turn: u32) -> Result<Vec<PageReport>, String> {
    let mut places = Vec::new();
    let mut reports = Vec::new();
    for &page in pages {
        let &(w, h) = doc.sizes.get(page).ok_or("página não existe")?;
        let turn = (turn + if w > h + 0.5 { 90 } else { 0 }) % 360;
        let rotated = turn % 180 == 90;
        let (sw, sh) = if rotated { (h, w) } else { (w, h) };
        let (mx, my) = (paper.left.max(paper.right), paper.top.max(paper.bottom));
        let fit_scale = ((paper.width - 2.0 * mx) / sw).min((paper.height - 2.0 * my) / sh);
        let k = if scale == Scale::Fit { fit_scale } else { 1.0 };
        places.push(Placement { page, scale: k, turn: turn as f64 });
        reports.push(PageReport {
            page: page + 1,
            scale: k,
            fit_scale,
            rotated,
            too_big: sw * k > paper.width + TOLERANCE || sh * k > paper.height + TOLERANCE,
            cut: false,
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
    Document::open(path, None).map_err(|e| format!("não consegui reler a folha: {e:?}"))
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

/// 0 = same sheets, 1 = nothing in common, relative to the ink on the page.
pub fn difference(a: &Document, b: &Document) -> f64 {
    if a.sizes.len() != b.sizes.len() {
        return 1.0;
    }
    let mut worst: f64 = 0.0;
    for i in 0..a.sizes.len() {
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
        if ink > 0 {
            worst = worst.max(moved as f64 / ink as f64);
        }
    }
    worst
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
mod tests {
    use super::*;
    use crate::selftest::make;
    use std::path::PathBuf;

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
    fn page_ranges() {
        assert_eq!(parse_pages("1-3, 5", 6).unwrap(), [0, 1, 2, 4]);
        assert_eq!(parse_pages("4-", 6).unwrap(), [3, 4, 5]);
        assert_eq!(parse_pages(" ", 2).unwrap(), [0, 1]);
        for bad in ["0", "7", "3-1", "a", ","] {
            assert!(parse_pages(bad, 6).is_err(), "{bad}");
        }
    }
}
