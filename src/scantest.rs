//! The tests of the printer test, on simulated prints and scans.
use crate::measure::{Expected, Loss, Measurement, Problem, SCANNER_ERROR, Scan, Side, Unmeasured, Verdict, check, measure};
use crate::pdf::Document;
use crate::testpage::{self, Layout};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

const ID: u32 = 0x5e1f_00a7;
const A4: (f64, f64) = (210.0, 297.0);
const PHOTO: (f64, f64) = (101.6, 152.4);

struct Random(u64);

impl Random {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn bell(&mut self) -> f64 {
        ((0..4).map(|_| self.unit()).sum::<f64>() - 2.0) * 1.732
    }
}

struct Art {
    w: usize,
    h: usize,
    /// Dots per millimetre.
    k: f64,
    grey: Vec<u8>,
}

fn folder() -> PathBuf {
    let d = std::env::temp_dir().join(format!("piduf-scantest-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn art_of(path: &Path) -> Art {
    let doc = Document::open(path, None).unwrap();
    assert_eq!(doc.sizes.len(), 1);
    let p = doc.raster(0, 300.0 / 72.0, true).unwrap();
    Art { w: p.width, h: p.height, k: 300.0 / 25.4, grey: p.grey() }
}

fn page((w, h): (f64, f64), id: u32) -> Arc<Art> {
    type Pages = HashMap<(u64, u64, u32), Arc<Art>>;
    static PAGES: LazyLock<Mutex<Pages>> = LazyLock::new(Mutex::default);
    let mut pages = PAGES.lock().unwrap();
    let make = || {
        let path = folder().join(format!("page-{w}-{h}-{id}.pdf"));
        testpage::write(&path, &Layout::new(w, h).unwrap(), id, "A4 sem bordas, qualidade alta").unwrap();
        Arc::new(art_of(&path))
    };
    pages.entry((w.to_bits(), h.to_bits(), id)).or_insert_with(make).clone()
}

/// What the printer does, then what the scanner does.
#[derive(Clone, Debug)]
struct Sim {
    size: (f64, f64),
    paper: (f64, f64),
    scale: (f64, f64),
    shift: (f64, f64),
    /// Print on paper, clockwise degrees.
    turn: f64,
    mirror: bool,
    margin: f64,
    glass: (f64, f64),
    dpi: f64,
    /// Paper on glass, clockwise degrees, and the space left at the corner.
    placed: f64,
    corner: (f64, f64),
    stretch: (f64, f64),
    white: f64,
    ink: f64,
    lid: f64,
    shadow: f64,
    slope: f64,
    noise: f64,
    blur: usize,
    dust: usize,
    seed: u64,
}

impl Sim {
    fn new(size: (f64, f64)) -> Sim {
        Sim {
            size,
            paper: size,
            scale: (1.0, 1.0),
            shift: (0.0, 0.0),
            turn: 0.0,
            mirror: false,
            margin: 3.0,
            glass: (215.9, 297.0),
            dpi: 200.0,
            placed: 0.6,
            corner: (3.0, 3.0),
            stretch: (0.0, 0.0),
            white: 232.0,
            ink: 45.0,
            lid: 246.0,
            shadow: 25.0,
            slope: 6.0,
            noise: 3.0,
            blur: 1,
            dust: 15,
            seed: 1,
        }
    }

    /// From paper, measured from its centre, to the page, measured from its centre.
    fn to_page(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (x, y) = (x - self.shift.0, y - self.shift.1);
        let (u, v) = (x * c + y * s, y * c - x * s);
        (if self.mirror { -u } else { u } / self.scale.0, v / self.scale.1)
    }

    fn to_paper(&self, (u, v): (f64, f64)) -> (f64, f64) {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (u, v) = (if self.mirror { -u } else { u } * self.scale.0, v * self.scale.1);
        (u * c - v * s + self.shift.0, u * s + v * c + self.shift.1)
    }

    fn printed(&self, (x, y): (f64, f64)) -> bool {
        x.abs() < self.paper.0 / 2.0 - self.margin && y.abs() < self.paper.1 / 2.0 - self.margin
    }

    fn scan(&self, art: &Art) -> Scan {
        let mut random = Random(self.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let k = self.dpi / 25.4;
        let (w, h) = ((self.glass.0 * k) as usize, (self.glass.1 * k) as usize);
        let (s, c) = self.placed.to_radians().sin_cos();
        let (hw, hh) = (self.paper.0 / 2.0, self.paper.1 / 2.0);
        let lying = (self.placed / 90.0).round() as i64 % 2 != 0;
        let centre = if lying { (self.corner.0 + hh, self.corner.1 + hw) } else { (self.corner.0 + hw, self.corner.1 + hh) };
        let mut out = vec![0f32; w * h];
        for (i, value) in out.iter_mut().enumerate() {
            let (gx, gy) = (((i % w) as f64 + 0.5) / k * (1.0 + self.stretch.0), ((i / w) as f64 + 0.5) / k * (1.0 + self.stretch.1));
            let (dx, dy) = (gx - centre.0, gy - centre.1);
            let p = (dx * c + dy * s, dy * c - dx * s);
            let beyond = (p.0.abs() - hw).max(p.1.abs() - hh);
            *value = if beyond > 0.0 {
                self.lid - self.shadow * (1.0 - beyond / 0.7).max(0.0)
            } else {
                let ink = if self.printed(p) { self.ink_at(art, self.to_page(p)) } else { 0.0 };
                self.white - (self.white - self.ink) * ink
            } as f32;
        }
        for _ in 0..self.dust {
            let (x, y, r) = (random.unit() * w as f64, random.unit() * h as f64, random.between(0.05, 0.35) * k);
            let (long, lean) = (if random.unit() < 0.2 { random.between(2.0, 8.0) * k } else { 0.0 }, random.between(0.0, 3.14));
            let shade = random.between(20.0, 235.0) as f32;
            let mut t = 0.0;
            while t <= long {
                let (cx, cy) = (x + t * lean.cos(), y + t * lean.sin());
                let r = if long > 0.0 { 0.06 * k } else { r };
                for j in (cy - r).max(0.0) as usize..((cy + r) as usize + 1).min(h) {
                    for i in (cx - r).max(0.0) as usize..((cx + r) as usize + 1).min(w) {
                        out[j * w + i] = shade;
                    }
                }
                t += 1.0;
            }
        }
        for _ in 0..self.blur {
            for step in [1, w] {
                let before = out.clone();
                for i in w..w * h - w {
                    out[i] = before[i] * 0.5 + (before[i - step] + before[i + step]) * 0.25;
                }
            }
        }
        let grey = out.iter().enumerate().map(|(i, v)| {
            let light = self.slope * ((i % w) as f64 / w as f64 + (i / w) as f64 / h as f64 - 1.0);
            (*v as f64 + light + self.noise * random.bell()).clamp(0.0, 255.0) as u8
        });
        Scan { width: w, height: h, grey: grey.collect(), dpi: self.dpi }
    }

    fn ink_at(&self, art: &Art, (u, v): (f64, f64)) -> f64 {
        let (x, y) = ((u + self.size.0 / 2.0) * art.k - 0.5, (v + self.size.1 / 2.0) * art.k - 0.5);
        if x < 0.0 || y < 0.0 || x >= (art.w - 1) as f64 || y >= (art.h - 1) as f64 {
            return 0.0;
        }
        let (i, fx, fy) = (y as usize * art.w + x as usize, x.fract(), y.fract());
        let g = |i: usize| 255.0 - art.grey[i] as f64;
        ((g(i) * (1.0 - fx) + g(i + 1) * fx) * (1.0 - fy) + (g(i + art.w) * (1.0 - fx) + g(i + art.w + 1) * fx) * fy) / 255.0
    }

    fn expected(&self) -> Expected {
        Expected { id: ID, layout: Layout::new(self.size.0, self.size.1).unwrap(), margins: [self.margin; 4] }
    }

    fn measured(&self) -> Result<Measurement, Unmeasured> {
        measure(&self.scan(&page(self.size, ID)), &self.expected())
    }

    fn verdict(&self) -> Verdict {
        self.measured().unwrap_or_else(|e| panic!("{e:?}")).judge(&self.expected())
    }

    fn problems(&self) -> Vec<Problem> {
        match self.verdict() {
            Verdict::Wrong(p) => p,
            other => panic!("{other:?}"),
        }
    }

    /// True loss at a side, from the same two edge scales.
    fn loss(&self, side: Side) -> f64 {
        let (w, h) = self.size;
        let l = Layout::new(w, h).unwrap();
        let end = |f: f64| {
            let at = |d: f64| match side {
                Side::Left => (d - w / 2.0, f * h - h / 2.0),
                Side::Right => (w / 2.0 - d, f * h - h / 2.0),
                Side::Top => (f * w - w / 2.0, d - h / 2.0),
                Side::Bottom => (f * w - w / 2.0, h / 2.0 - d),
            };
            (0..1200).map(|i| i as f64 / 100.0).find(|d| self.printed(self.to_paper(at(*d)))).unwrap_or(12.0)
        };
        l.scales_at(1.0).map(end).into_iter().fold(0.0, f64::max)
    }
}

fn lost(p: &[Problem], side: Side) -> f64 {
    p.iter().find_map(|p| if let Problem::Lost(s, mm) = p { (*s == side).then_some(*mm) } else { None }).unwrap_or(0.0)
}

fn scale(p: &[Problem]) -> (f64, f64) {
    p.iter().find_map(|p| if let Problem::Scale(x, y) = p { Some((*x, *y)) } else { None }).unwrap_or_else(|| panic!("{p:?}"))
}

#[test]
fn a_right_print_is_verified() {
    // The far edge of an A4 sheet lies outside an A4 glass, so its place is not known to half a millimetre.
    assert_eq!(Sim::new(A4).verdict(), Verdict::VerifiedExceptPosition);
    assert_eq!(Sim { dpi: 300.0, ..Sim::new(A4) }.verdict(), Verdict::VerifiedExceptPosition);
    assert_eq!(Sim::new((148.0, 210.0)).verdict(), Verdict::Verified);
    assert_eq!(Sim { margin: 0.0, ..Sim::new(PHOTO) }.verdict(), Verdict::Verified);
    assert_eq!(Sim { margin: 0.0, ..Sim::new((89.0, 127.0)) }.verdict(), Verdict::Verified);
}

#[test]
fn a_second_scan_with_the_gap_on_the_other_side_gives_the_position() {
    let art = page(A4, ID);
    for (shift, right) in [((0.0, 0.0), true), ((0.0, 2.2), false)] {
        let first = Sim { shift, ..Sim::new(A4) };
        let second = Sim { corner: (3.0, -3.0), seed: 5, ..first.clone() };
        let verdict = check(&[first.scan(&art), second.scan(&art)], &first.expected()).unwrap().1;
        assert_eq!(verdict == Verdict::Verified, right, "{verdict:?}");
    }
}

#[test]
fn the_scanner_error_alone_never_fails_a_print() {
    let e = SCANNER_ERROR / 100.0;
    for stretch in [(e, e), (-e, -e), (e, -e)] {
        assert_eq!(Sim { stretch, placed: 0.2, corner: (3.0, 2.5), ..Sim::new(A4) }.verdict(), Verdict::VerifiedExceptPosition, "{stretch:?}");
    }
}

#[test]
fn shrinking_is_caught() {
    for k in [0.93, 0.97] {
        let p = Sim { scale: (k, k), ..Sim::new(A4) }.problems();
        let (x, y) = scale(&p);
        assert!((x - k * 100.0).abs() < 0.1 && (y - k * 100.0).abs() < 0.1, "{p:?}");
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].text().contains("menor"));
    }
}

#[test]
fn borderless_enlargement_is_caught_with_what_it_crops() {
    let p = Sim { scale: (1.03, 1.03), margin: 0.0, ..Sim::new(A4) }.problems();
    let (x, y) = scale(&p);
    assert!((x - 103.0).abs() < 0.1 && (y - 103.0).abs() < 0.1, "{p:?}");
    // 210 * 0.03 / 2 / 1.03 and the same for 297.
    assert!((lost(&p, Side::Left) - 3.06).abs() < 0.3 && (lost(&p, Side::Right) - 3.06).abs() < 0.3, "{p:?}");
    assert!((lost(&p, Side::Top) - 4.33).abs() < 0.3, "{p:?}");
}

#[test]
fn a_crop_without_enlargement_is_caught() {
    let p = Sim { margin: 3.0, ..Sim::new(PHOTO) };
    let expected = Expected { margins: [0.0; 4], ..p.expected() };
    let Verdict::Wrong(p) = p.measured().unwrap().judge(&expected) else { panic!() };
    assert!(p.len() == 4 && p.iter().all(|p| matches!(p, Problem::Lost(_, mm) if (mm - 3.0).abs() < 0.3)), "{p:?}");
}

#[test]
fn moving_is_caught_with_its_direction() {
    for (x, y) in [(2.0, 0.0), (-2.0, 0.0), (0.0, 2.0), (0.0, -2.0), (5.0, 0.0), (0.0, 5.0), (-5.0, 5.0)] {
        let p = Sim { shift: (x, y), ..Sim::new(A4) }.problems();
        let moved = p.iter().find_map(|p| if let Problem::Moved(x, y) = p { Some((*x, *y)) } else { None });
        let (mx, my) = moved.unwrap_or_else(|| panic!("{x} {y}: {p:?}"));
        assert!((mx - x).abs() < 0.3 && (my - y).abs() < 0.3, "{x} {y}: {p:?}");
    }
    assert_eq!(Sim { shift: (1.0, -1.0), ..Sim::new(A4) }.verdict(), Verdict::VerifiedExceptPosition);
    assert_eq!(Sim { shift: (1.0, -1.0), ..Sim::new((148.0, 210.0)) }.verdict(), Verdict::Verified);
}

#[test]
fn mirroring_is_caught() {
    for placed in [0.5, 180.5] {
        assert!(Sim { mirror: true, placed, ..Sim::new(A4) }.problems().contains(&Problem::Mirrored));
    }
    let up_down = Sim { mirror: true, turn: 180.0, ..Sim::new(A4) }.problems();
    assert!(up_down.contains(&Problem::Mirrored));
}

#[test]
fn different_sizes_across_and_along_are_caught() {
    let p = Sim { scale: (0.97, 1.0), ..Sim::new(A4) }.problems();
    assert!(matches!(p[..], [Problem::Scale(x, y)] if (x - 97.0).abs() < 0.1 && (y - 100.0).abs() < 0.1), "{p:?}");
    assert!(p[0].text().contains("deformada"));
    let p = Sim { scale: (0.993, 1.007), ..Sim::new(A4) }.problems();
    assert!(matches!(p[..], [Problem::Scale(..)]), "{p:?}");
}

#[test]
fn a_quarter_turn_on_the_paper_is_caught() {
    for turn in [90.0, 270.0] {
        let cropped = Sim { turn, ..Sim::new(PHOTO) }.problems();
        assert!(cropped.contains(&Problem::Sideways), "{cropped:?}");
        let fitted = Sim { turn, scale: (0.66, 0.66), ..Sim::new(PHOTO) }.problems();
        assert!(fitted.contains(&Problem::Sideways) && (scale(&fitted).0 - 66.0).abs() < 0.2, "{fitted:?}");
        // An A4 sheet hides its short edges beyond the glass, so the person has to say how it lay.
        assert_eq!(Sim { turn, ..Sim::new(A4) }.measured().unwrap_err(), Unmeasured::Across);
        let fitted = Sim { turn, scale: (0.7, 0.7), ..Sim::new(A4) }.problems();
        assert!((scale(&fitted).0 - 70.0).abs() < 0.2, "{fitted:?}");
    }
}

#[test]
fn a_sheet_lying_across_the_glass_is_not_blamed_on_the_printer() {
    for placed in [90.5, 270.5] {
        assert_eq!(Sim { placed, ..Sim::new(A4) }.measured().unwrap_err(), Unmeasured::Across);
    }
}

#[test]
fn half_a_turn_of_the_print_looks_like_a_sheet_put_the_other_way() {
    let m = Sim { turn: 180.0, ..Sim::new(A4) }.measured().unwrap();
    assert!((m.placed - 180.6).abs() < 0.1 && !m.sideways && !m.mirrored);
}

#[test]
fn any_direction_on_the_glass_is_fine() {
    for turn in [0.0, 90.0, 180.0, 270.0] {
        for skew in [-5.0, 0.0, 5.0] {
            let corner = (14.0, 14.0);
            let sim = Sim { placed: turn + skew, corner, ..Sim::new(PHOTO) };
            assert_eq!(sim.verdict(), Verdict::Verified, "{turn} {skew}");
            let small = Sim { scale: (0.97, 0.97), ..sim };
            assert!((scale(&small.problems()).0 - 97.0).abs() < 0.15, "{turn} {skew}");
        }
    }
}

#[test]
fn a_crooked_sheet_is_not_a_crooked_print() {
    let straight = Sim { placed: 3.0, corner: (30.0, 30.0), ..Sim::new(PHOTO) };
    let m = straight.measured().unwrap();
    assert!(m.skew.unwrap().abs() < 0.15 && (m.placed - 3.0).abs() < 0.1);
    let p = Sim { turn: 1.2, ..straight }.problems();
    assert!(p.iter().any(|p| matches!(p, Problem::Skewed(d) if (d - 1.2).abs() < 0.2)), "{p:?}");
}

#[test]
fn a_crooked_a4_sheet_still_measures() {
    for placed in [-5.0, 5.0, 175.0] {
        let sim = Sim { placed, scale: (0.93, 0.93), ..Sim::new(A4) };
        let m = sim.measured().unwrap();
        assert!((m.scale[0] - 93.0).abs() < 0.15 && (m.scale[1] - 93.0).abs() < 0.15, "{m:?}");
    }
}

#[test]
fn invisible_paper_edges_leave_position_unknown() {
    let sim = Sim { lid: 232.0, shadow: 0.0, ..Sim::new(A4) };
    let m = sim.measured().unwrap();
    assert_eq!((m.gap, m.skew), ([None; 4], None));
    assert_eq!(m.judge(&sim.expected()), Verdict::VerifiedExceptPosition);
    // The size does not need the edges.
    assert!((scale(&Sim { scale: (0.97, 0.97), ..sim }.problems()).0 - 97.0).abs() < 0.1);
}

#[test]
fn faint_and_dark_surroundings_still_show_the_edges() {
    for (lid, shadow) in [(237.0, 0.0), (232.0, 12.0), (30.0, 0.0), (120.0, 0.0)] {
        let right = Sim { lid, shadow, ..Sim::new(PHOTO) };
        assert_eq!(right.verdict(), Verdict::Verified, "{lid}");
        // On a dark lid a bar cut by the paper's edge must not seem to go on.
        let p = Sim { scale: (1.03, 1.03), margin: 0.0, lid, shadow, ..Sim::new(PHOTO) }.problems();
        assert!((lost(&p, Side::Top) - 2.22).abs() < 0.3, "{lid}: {p:?}");
    }
}

#[test]
fn a_side_outside_the_scan_is_asked_for_again() {
    let first = Sim { margin: 0.0, corner: (3.0, 4.0), ..Sim::new(A4) };
    let expected = first.expected();
    assert_eq!(first.verdict(), Verdict::Incomplete(vec![Side::Bottom]));
    let second = Sim { corner: (3.0, -4.0), seed: 9, ..first.clone() };
    let art = page(A4, ID);
    let both = [first.scan(&art), second.scan(&art)];
    assert_eq!(check(&both, &expected).unwrap().1, Verdict::Verified);
    let other = Sim { scale: (0.97, 0.97), ..second }.scan(&art);
    assert_eq!(check(&[first.scan(&art), other], &expected).unwrap_err(), Unmeasured::ScansDisagree);
    assert!(check(&[], &expected).is_err());
}

#[test]
fn another_paper_in_the_tray_is_noticed() {
    let letter = Sim { paper: (215.9, 279.4), glass: (230.0, 297.0), corner: (5.0, 5.0), ..Sim::new(A4) };
    assert!(matches!(letter.measured().unwrap_err(), Unmeasured::PaperSize(..)));
}

#[test]
fn a_wrong_resolution_gives_no_verdict() {
    let mut scan = Sim { dpi: 300.0, ..Sim::new(A4) }.scan(&page(A4, ID));
    for dpi in [150.0, 72.0, 0.0, f64::NAN, 310.0, 285.0] {
        scan.dpi = dpi;
        assert!(measure(&scan, &Sim::new(A4).expected()).is_err(), "{dpi}");
    }
}

#[test]
fn a_blank_or_unreadable_scan_is_never_verified() {
    let expected = Sim::new(A4).expected();
    let (w, h) = (1700, 2338);
    let flat = |v: u8| Scan { width: w, height: h, grey: vec![v; w * h], dpi: 200.0 };
    for v in [0, 128, 255] {
        assert_eq!(measure(&flat(v), &expected).unwrap_err(), Unmeasured::Blank);
    }
    let mut random = Random(77);
    let mut noise = flat(0);
    noise.grey.iter_mut().for_each(|v| *v = (random.unit() * 255.0) as u8);
    assert!(measure(&noise, &expected).is_err());
    let blank = Art { w: 100, h: 100, k: 0.4, grey: vec![255; 10_000] };
    assert!(measure(&Sim { dust: 200, ..Sim::new(A4) }.scan(&blank), &expected).is_err());
    assert!(Sim { ink: 215.0, ..Sim::new(A4) }.measured().is_err());
    assert!(Sim { blur: 400, dpi: 100.0, ..Sim::new(PHOTO) }.measured().is_err());
    let art = page(A4, ID);
    let mut torn = Sim::new(A4).scan(&art);
    torn.grey[w * h / 4..].fill(240);
    assert!(measure(&torn, &expected).is_err());
    let mut short = Sim::new(A4).scan(&art);
    short.grey.truncate(1000);
    assert!(measure(&short, &expected).is_err());
    assert!(measure(&Scan { width: 0, height: 0, grey: Vec::new(), dpi: 300.0 }, &expected).is_err());
}

#[test]
fn another_page_is_never_verified() {
    let sim = Sim::new(A4);
    assert_eq!(measure(&sim.scan(&page(A4, ID + 1)), &sim.expected()).unwrap_err(), Unmeasured::OtherPage(ID + 1));
    let path = folder().join("other.pdf");
    crate::selftest::make(&path, 595.0, 842.0, false).unwrap();
    assert_eq!(measure(&sim.scan(&art_of(&path)), &sim.expected()).unwrap_err(), Unmeasured::NoMarks);
    // The page for another paper size.
    assert!(measure(&Sim::new(PHOTO).scan(&page(PHOTO, ID)), &sim.expected()).is_err());
    // The right marks with a damaged code.
    let good = page(A4, ID);
    let mut art = Art { w: good.w, h: good.h, k: good.k, grey: good.grey.clone() };
    for (x, y) in Layout::new(A4.0, A4.1).unwrap().codes() {
        for j in 0..(4.0 * art.k) as usize {
            let from = ((y + 5.0) * art.k) as usize * art.w + j * art.w + (x * art.k) as usize;
            art.grey[from..from + (12.0 * art.k) as usize].fill(0);
        }
    }
    assert_eq!(measure(&sim.scan(&art), &sim.expected()).unwrap_err(), Unmeasured::Code);
}

#[test]
fn a_page_that_moved_while_scanning_is_refused() {
    let art = page(A4, ID);
    let sim = Sim::new(A4);
    let (mut a, b) = (sim.scan(&art), Sim { corner: (5.0, 2.5), ..sim.clone() }.scan(&art));
    let half = a.grey.len() / 2;
    a.grey[half..].copy_from_slice(&b.grey[half..]);
    assert!(measure(&a, &sim.expected()).is_err());
}

fn file(name: &str, bytes: &[u8]) -> Result<Scan, String> {
    let path = folder().join(name);
    std::fs::write(&path, bytes).unwrap();
    Scan::from_file(std::fs::File::open(path).unwrap())
}

#[test]
fn reads_what_scanimage_writes() {
    let load = |bytes: &[u8]| Scan::from_pnm(bytes, 300.0);
    let s = load(b"P5\n# SANE data follows\n3 1\n255\n\x00\x80\xff").unwrap();
    assert_eq!((s.width, s.height, s.grey, s.dpi), (3, 1, vec![0, 128, 255], 300.0));
    assert_eq!(load(b"P5 2 1 65535\n\x80\x00\xff\xff").unwrap().grey, [127, 255]);
    assert_eq!(load(b"P6 2 1 255\n\x00\x00\x00\xff\xff\xff").unwrap().grey, [0, 255]);
    assert_eq!(load(b"P4 9 2\n\x80\x00\x00\x80").unwrap().grey.iter().map(|v| (*v == 0) as u8).collect::<Vec<_>>(), [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    for bad in [&b"P5 9 9 255\nabc"[..], b"P5 99999999 99999999 255\n", b"hello", b"P5", b""] {
        assert!(load(bad).is_err());
    }
}

/// Two grey pixels, 0 and 200, at 7874 dots per metre.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1,
    8, 0, 0, 0, 0, 209, 73, 32, 86, 0, 0, 0, 9, 112, 72, 89, 115, 0, 0, 30, 194, 0, 0, 30,
    194, 1, 110, 208, 117, 62, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 56, 1, 0, 0, 203, 0,
    201, 105, 200, 195, 108, 0, 0, 0, 0, 73, 69, 78, 68, 174,
];

#[test]
fn reads_images_of_other_programs() {
    let png = [PNG, &[66, 96, 130]].concat();
    let s = file("e.png", &png).unwrap();
    assert_eq!((s.width, s.height, s.grey), (2, 1, vec![0, 200]));
    assert!((s.dpi - 200.0).abs() < 0.1);
    // Without the resolution nothing can be said about size, so 300 is not guessed.
    let silent = [&png[..33], &png[54..]].concat();
    assert!(file("silent.png", &silent).is_err_and(|e| e.contains("não diz com que resolução")));
    let photo = &crate::jpeg::tests::photos("image-scan-rotated")[0];
    let s = file("photo.jpg", photo).unwrap();
    assert_eq!((s.width, s.height, s.dpi), (877, 620, 75.0));
    let mean = |x: usize| (100..500).map(|y| s.grey[y * s.width + x] as u32).sum::<u32>() / 400;
    assert!(mean(40).abs_diff(mean(830)) > 150, "the gradient is not there: {} {}", mean(40), mean(830));
    assert!(file("cut.jpg", &photo[..photo.len() / 2]).is_err());
    assert!(file("silent.jpg", &crate::jpeg::tests::photos("image-photos")[0]).is_err_and(|e| e.contains("não diz com que resolução")));
    for (name, bad) in [("h", &b"hello"[..]), ("i.png", &png[..40]), ("p5", b"P5 1 1 255\na"), ("k", b""), ("l.pdf", b"%PDF-1.4 nothing")] {
        assert!(file(name, bad).is_err(), "{name}");
    }
}

/// The scan as a PDF, the way scanner programs save it.
#[test]
fn measures_a_scan_saved_as_pdf() {
    for (k, right) in [(1.0, true), (0.97, false)] {
        let sim = Sim { scale: (k, k), dpi: 300.0, ..Sim::new(PHOTO) };
        let s = sim.scan(&page(PHOTO, ID));
        let (w, h) = (s.width as f64 * 0.24, s.height as f64 * 0.24);
        let hex: String = s.grey.iter().map(|v| format!("{v:02x}")).collect();
        let body = format!("q {w} 0 0 {h} 0 0 cm BI /W {} /H {} /BPC 8 /CS /G /F /AHx ID {hex}> EI Q", s.width, s.height);
        let path = folder().join(format!("scan-{k}.pdf"));
        crate::selftest::make_with(&path, w, h, &body).unwrap();
        let read = Scan::from_file(std::fs::File::open(&path).unwrap()).unwrap();
        assert_eq!((read.width, read.height, read.dpi), (s.width, s.height, 300.0));
        let verdict = measure(&read, &sim.expected()).unwrap().judge(&sim.expected());
        assert_eq!(verdict == Verdict::Verified, right, "{verdict:?}");
    }
}

fn random_case(seed: u64) -> Sim {
    let mut r = Random(seed.wrapping_mul(0xd134_2543_de82_ef95) | 1);
    for _ in 0..5 {
        r.unit();
    }
    let size = [A4, A4, PHOTO, (148.0, 210.0)][(r.unit() * 4.0) as usize];
    let plain = r.unit() < 0.4;
    let mut pick = |a: f64, b: f64| r.between(a, b);
    let k = if plain { 1.0 } else { pick(0.9, 1.06) };
    let uneven = if plain { 0.0 } else { pick(-0.02, 0.02) };
    let reach = if plain { 1.0 } else { 4.0 };
    let turned = if size == A4 { [0.0, 180.0][pick(0.0, 2.0) as usize] } else { [0.0, 90.0, 180.0, 270.0][pick(0.0, 4.0) as usize] };
    let lean = if size == A4 { 1.5 } else { 5.0 };
    let corner = if size == A4 { (pick(0.0, 5.0), pick(-4.0, 6.0)) } else { (pick(-2.0, if size == PHOTO { 30.0 } else { 6.0 }), pick(-2.0, 30.0)) };
    let white = pick(190.0, 240.0);
    Sim {
        scale: (k + uneven, k),
        shift: (pick(-reach, reach), pick(-reach, reach)),
        turn: pick(-0.4, 0.4),
        margin: [0.0, 3.0, 4.2][pick(0.0, 3.0) as usize],
        dpi: [200.0, 200.0, 300.0][pick(0.0, 3.0) as usize],
        placed: turned + pick(-lean, lean),
        corner,
        stretch: (pick(-0.004, 0.004), pick(-0.004, 0.004)),
        white,
        ink: pick(25.0, 110.0),
        lid: white + pick(-15.0, 15.0),
        shadow: pick(0.0, 40.0),
        slope: pick(0.0, 15.0),
        noise: pick(1.0, 7.0),
        blur: pick(0.0, 4.0) as usize,
        dust: pick(0.0, 80.0) as usize,
        seed,
        ..Sim::new(size)
    }
}

#[derive(Default)]
struct Errors {
    /// Name, limit for 99 of 100, measurements.
    all: Vec<(&'static str, f64, Vec<(f64, u64)>)>,
}

impl Errors {
    fn add(&mut self, name: &'static str, limit: f64, error: f64, seed: u64) {
        match self.all.iter_mut().find(|a| a.0 == name) {
            Some(a) => a.2.push((error.abs(), seed)),
            None => self.all.push((name, limit, vec![(error.abs(), seed)])),
        }
    }
}

/// Measures many random prints and compares with what was done to them.
fn survey(seeds: std::ops::Range<u64>) {
    let errors = Mutex::new(Errors::default());
    let (next, total) = (Mutex::new(seeds.clone()), seeds.end - seeds.start);
    let failed = Mutex::new(Vec::new());
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some(seed) = next.lock().unwrap().next() else { break };
                    let sim = random_case(seed);
                    let m = match sim.measured() {
                        Ok(m) => m,
                        Err(e) => {
                            failed.lock().unwrap().push((seed, e));
                            continue;
                        }
                    };
                    let mut e = errors.lock().unwrap();
                    let true_scale = [sim.scale.0 / (1.0 + sim.stretch.0), sim.scale.1 / (1.0 + sim.stretch.1)];
                    let lying = (sim.placed / 90.0).round() as i64 % 2 != 0;
                    let seen = if lying { [sim.scale.0 / (1.0 + sim.stretch.1), sim.scale.1 / (1.0 + sim.stretch.0)] } else { true_scale };
                    e.add("scale as scanned, %", 0.12, (m.scale[0] - seen[0] * 100.0).abs().max((m.scale[1] - seen[1] * 100.0).abs()), seed);
                    e.add("scale of the print, %", 0.55, (m.scale[0] - sim.scale.0 * 100.0).abs().max((m.scale[1] - sim.scale.1 * 100.0).abs()), seed);
                    for (across, shift) in [(true, sim.shift.0), (false, sim.shift.1)] {
                        if let Some(s) = m.moved(across) {
                            if s.both {
                                e.add("position, both edges, mm", 0.3, s.mm - shift, seed);
                            } else if (sim.scale.0 - 1.0).abs() < 1e-9 {
                                e.add("position, one edge, mm", 0.5, s.mm - shift, seed);
                            }
                        }
                    }
                    if let Some(skew) = m.skew {
                        e.add("crooked print, degrees", 0.4, skew - sim.turn, seed);
                    }
                    for (i, side) in crate::measure::SIDES.into_iter().enumerate() {
                        match m.lost[i] {
                            Loss::Seen(mm) => e.add("loss at a side, mm", 0.5, mm.min(10.0) - sim.loss(side).min(10.0), seed),
                            Loss::AtMost(mm) => assert!(sim.loss(side) < mm + 0.3, "seed {seed}: {side:?} {mm}"),
                        }
                    }
                    drop(e);
                    let fine = matches!(m.judge(&sim.expected()), Verdict::Verified | Verdict::VerifiedExceptPosition);
                    let off = [sim.scale.0, sim.scale.1].iter().any(|k| (k - 1.0).abs() > 0.0152);
                    let moved = m.gap.iter().any(Option::is_some) && [(true, sim.shift.0), (false, sim.shift.1)].iter().any(|(a, s)| s.abs() > 2.0 && m.moved(*a).is_some());
                    if fine && (off || moved) {
                        wrong.lock().unwrap().push(seed);
                    }
                    let plain = sim.scale == (1.0, 1.0);
                    if plain && matches!(m.judge(&sim.expected()), Verdict::Wrong(_)) {
                        wrong.lock().unwrap().push(seed);
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    println!("{total} prints, {} not measured: {failed:?}", failed.len());
    let mut bad = Vec::new();
    for (name, limit, mut list) in errors.into_inner().unwrap().all {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (n, mean) = (list.len(), list.iter().map(|e| e.0).sum::<f64>() / list.len() as f64);
        let (most, worst) = (list[n * 99 / 100], list[n - 1]);
        println!("{name:28} n {n:5}  mean {mean:.3}  95% {:.3}  99% {:.3}  worst {:.3} (seed {})", list[n * 95 / 100].0, most.0, worst.0, worst.1);
        if most.0 > limit {
            bad.push(format!("{name}: {:.3} over {limit}, seed {}", most.0, most.1));
        }
    }
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "wrong verdicts: {wrong:?}");
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(failed.len() as u64 * 50 <= total, "{failed:?}");
}

#[test]
fn random_prints_are_measured_within_the_stated_error() {
    survey(1..81);
}

/// SEED=<n> cargo test --offline one_random -- --ignored --nocapture
#[test]
#[ignore]
fn one_random_print() {
    let sim = random_case(std::env::var("SEED").unwrap().parse().unwrap());
    println!("{sim:#?}\n{:#?}\ntrue loss {:?}", sim.measured(), crate::measure::SIDES.map(|s| sim.loss(s)));
}

/// cargo test --offline many_random -- --ignored --nocapture
#[test]
#[ignore]
fn many_random_prints() {
    survey(1000..3000);
}

/// PIDUF_OUT=<folder> cargo test --offline save_samples -- --ignored
#[test]
#[ignore]
fn save_samples() {
    let out = PathBuf::from(std::env::var("PIDUF_OUT").unwrap());
    for (name, sim) in [("a4", Sim::new(A4)), ("photo", Sim::new(PHOTO)), ("a4-103", Sim { scale: (1.03, 1.03), margin: 0.0, ..Sim::new(A4) }), ("photo-side", Sim { turn: 90.0, ..Sim::new(PHOTO) })] {
        let art = page(sim.size, ID);
        for (name, scan) in [(format!("{name}-page"), Scan { width: art.w, height: art.h, grey: art.grey.clone(), dpi: 300.0 }), (format!("{name}-scan"), sim.scan(&art))] {
            let mut bytes = format!("P5\n{} {}\n255\n", scan.width, scan.height).into_bytes();
            bytes.extend(&scan.grey);
            std::fs::write(out.join(format!("{name}.pgm")), bytes).unwrap();
        }
    }
}

/// The way the program does it, from the printed page to what the print screen says.
#[test]
fn a_test_is_kept_and_says_no_more_than_it_measured() {
    use crate::verified::Route;
    use serde_json::{Value, json};
    crate::bridge::tests::own_cache();
    let m = 3.0 / 25.4 * 72.0;
    let ppd = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/ui/urf.ppd");
    let paper = json!({"key": "A4", "width": 210.0 / 25.4 * 72.0, "height": 297.0 / 25.4 * 72.0, "left": m, "right": m, "top": m, "bottom": m});
    let with = |ppd: &str| -> crate::trial::Setup { serde_json::from_value(json!({"queue": "judge", "ppd": ppd, "paper": paper, "options": []})).unwrap() };
    let setup = with(ppd);
    assert_eq!([ppd, &ppd.replace("urf.ppd", "test.ppd")].map(|p| with(p).combination().route), [Route::Pixels, Route::Pdf]);
    let state = || setup.status().unwrap()["state"].as_str().unwrap().to_string();
    let art = page(A4, ID);
    let first = Sim::new(A4);
    let second = Sim { corner: (3.0, -3.0), seed: 5, ..first.clone() };
    let says = |v: &Value, text: &str| v.to_string().contains(text);

    assert_eq!(state(), "never");
    assert!(setup.judge(ID, &first.scan(&art), false).is_err(), "a page nobody printed");
    setup.printed(ID, Route::Pixels).unwrap();
    assert_eq!((state().as_str(), setup.waiting()), ("never", Some(ID)));
    let one = setup.judge(ID, &first.scan(&art), false).unwrap();
    assert!(one["state"] == "position" && one["rows"][1]["value"] == "Não deu para medir" && !says(&one, "mm na posição"), "{one}");
    assert_eq!(state(), "position");
    // Something unreadable in between changes nothing.
    assert_eq!(setup.judge(ID, &first.scan(&page(A4, ID + 1)), false).unwrap()["state"], "unmeasured");
    assert_eq!(state(), "position");
    let both = setup.judge(ID, &second.scan(&art), false).unwrap();
    assert!(both["state"] == "verified" && both["rows"][1]["value"] == "Certa" && says(&both, "0,5% no tamanho e 0,5 mm na posição"), "{both}");
    assert_eq!(state(), "verified");

    let across = setup.judge(ID, &Sim { placed: 90.5, ..first.clone() }.scan(&art), false).unwrap();
    assert_eq!((across["state"].as_str(), state().as_str()), (Some("across"), "verified"));
    assert!(says(&setup.sideways(ID).unwrap(), "A imagem sozinha não prova isso"));
    assert_eq!(state(), "wrong");

    let small = Sim { scale: (0.972, 0.972), ..first.clone() }.scan(&art);
    let wrong = setup.judge(ID, &small, false).unwrap();
    // Measured to half a percent, so 97.2 is not said.
    assert!(wrong["state"] == "wrong" && wrong["rows"][0]["value"] == "97%" && says(&wrong, "9,7 cm") && !says(&wrong, "resolução"), "{wrong}");
    assert!(says(&setup.judge(ID, &small, true).unwrap(), "resolução escrita na imagem"));
    let moved = setup.judge(ID, &Sim { shift: (3.1, 0.0), ..first }.scan(&art), false).unwrap();
    assert!(says(&moved, "cerca de 3 mm para a direita") && moved["rows"][1]["good"] == false, "{moved}");
}
