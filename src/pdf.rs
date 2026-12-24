use crate::facts::{self, Fact};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uchar, c_uint, c_void};
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

type Ptr = *mut c_void;

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *const c_char,
}
#[repr(C)]
struct GList {
    data: Ptr,
    next: *mut GList,
    prev: *mut GList,
}
#[repr(C)]
struct Rectangle {
    x1: c_double,
    y1: c_double,
    x2: c_double,
    y2: c_double,
}

#[repr(C)]
struct Matrix {
    xx: c_double,
    yx: c_double,
    xy: c_double,
    yy: c_double,
    x0: c_double,
    y0: c_double,
}

unsafe extern "C" {
    fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
    fn g_file_new_for_path(path: *const c_char) -> Ptr;
    fn g_object_unref(object: Ptr);
    fn g_error_free(error: *mut GError);
    fn g_list_free(list: *mut GList);
    fn poppler_document_new_from_fd(fd: c_int, password: *const c_char, error: *mut *mut GError) -> Ptr;
    fn poppler_error_quark() -> u32;
    fn g_log_set_handler(domain: *const c_char, levels: c_int, handler: extern "C" fn(*const c_char, c_int, *const c_char, Ptr), data: Ptr) -> u32;
    fn poppler_document_new_from_gfile(file: Ptr, password: *const c_char, cancel: Ptr, error: *mut *mut GError) -> Ptr;
    fn poppler_document_get_n_pages(doc: Ptr) -> c_int;
    fn poppler_document_get_page(doc: Ptr, index: c_int) -> Ptr;
    fn poppler_page_get_size(page: Ptr, w: *mut c_double, h: *mut c_double);
    fn poppler_page_render(page: Ptr, cairo: Ptr);
    fn poppler_page_render_for_printing(page: Ptr, cairo: Ptr);
    fn poppler_page_find_text(page: Ptr, text: *const c_char) -> *mut GList;
    fn poppler_rectangle_free(rectangle: Ptr);
    fn cairo_image_surface_create(format: c_int, w: c_int, h: c_int) -> Ptr;
    fn cairo_image_surface_get_data(surface: Ptr) -> *const c_uchar;
    fn cairo_image_surface_get_stride(surface: Ptr) -> c_int;
    fn cairo_pdf_surface_create(path: *const c_char, w: c_double, h: c_double) -> Ptr;
    fn cairo_surface_flush(surface: Ptr);
    fn cairo_surface_finish(surface: Ptr);
    fn cairo_surface_status(surface: Ptr) -> c_int;
    fn cairo_surface_destroy(surface: Ptr);
    fn cairo_create(surface: Ptr) -> Ptr;
    fn cairo_destroy(cairo: Ptr);
    fn cairo_status(cairo: Ptr) -> c_int;
    fn cairo_set_source_rgb(cairo: Ptr, r: c_double, g: c_double, b: c_double);
    fn cairo_paint(cairo: Ptr);
    fn cairo_save(cairo: Ptr);
    fn cairo_restore(cairo: Ptr);
    fn cairo_set_matrix(cairo: Ptr, matrix: *const Matrix);
    fn cairo_scale(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_translate(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_rotate(cairo: Ptr, angle: c_double);
    fn cairo_rectangle(cairo: Ptr, x: c_double, y: c_double, w: c_double, h: c_double);
    fn cairo_clip(cairo: Ptr);
    fn cairo_show_page(cairo: Ptr);
}

/// Seventy metres, in points. Beyond it the size is a mistake in the file.
const LARGEST: f64 = 200_000.0;

// Poppler shares state between documents, so one call runs at a time.
static POPPLER: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    POPPLER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What Poppler said since the last `listen`, always read under the lock above.
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "C" fn hear(_: *const c_char, _: c_int, message: *const c_char, _: Ptr) {
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if !message.is_null() && said.len() < 1000 {
        said.push(unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned());
    }
}

/// Runs something that draws or reads a page; true if Poppler could not do all of it.
fn listen<T>(_locked: &MutexGuard<()>, work: impl FnOnce() -> T) -> (T, bool) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // Every level but none of the flags.
    ONCE.call_once(|| {
        unsafe { g_log_set_handler(c"Poppler".as_ptr(), !3, hear, std::ptr::null_mut()) };
    });
    let said = || SAID.lock().unwrap_or_else(PoisonError::into_inner);
    said().clear();
    let out = work();
    let damaged = lost_something(&said());
    (out, damaged)
}

/// Errors after which the page still has everything that prints. Anything not listed counts as damage.
const HARMLESS: [&str; 36] = [
    // Layers, links, outline, structure and page effects.
    "optional content", "OCG", "Couldn't find group", "annotation destination", "named destination", "Illegal annotation", "URI", "MarkInfo", "structure tree", "StructParents", "MCID", "Marked",
    "EMC", "Nums ", "Obj object", "Pg object", "Page thumb", "Page transition", "Page duration", "Page additional action", "top-level",
    // Text for search and copy.
    "ToUnicode", "unicodeMap", "cidToUnicode", "nameToUnicode",
    // Marks around the content, not in it.
    "Missing 'endstream'", "Bad 'Length'", "%%EOF", "trailer", "extraneous byte", "linearization", "hint", "Leftover args", "closepath",
    // Fonts that are there, described badly.
    "Mismatch between font type", "Bad bounding box in Type 3 glyph",
];

fn lost_something(said: &[String]) -> bool {
    let (mut lost, mut unfound) = (false, false);
    for text in said {
        if text.contains("try to reconstruct") {
            // It looks for the object again; if that fails too, it says so again.
            unfound = false;
        } else if text.contains("Invalid XRef entry") {
            unfound = true;
        } else if !text.starts_with("Syntax warning") && !HARMLESS.iter().any(|h| text.contains(h)) {
            lost = true;
        }
    }
    lost || unfound
}

#[derive(Debug, PartialEq)]
pub enum OpenError {
    Password,
    Broken(String),
}

/// What the user must know before printing a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Doubt {
    /// Part of it could not be drawn.
    Damaged,
    /// The file does not say its size; it is shown as US Letter.
    NoSize,
    /// Nobody could tell whether its size is right.
    Unchecked,
}

pub struct Document {
    raw: Ptr,
    /// In points, on paper.
    pub sizes: Vec<(f64, f64)>,
    /// Points in each unit of the page. Poppler ignores it, so every drawing here applies it.
    units: Vec<f64>,
    /// Found when a page is opened, drawn or searched, whoever asked for it.
    doubts: Mutex<BTreeSet<(usize, Doubt)>>,
}

unsafe impl Send for Document {}
unsafe impl Sync for Document {}

impl Drop for Document {
    fn drop(&mut self) {
        let _guard = lock();
        unsafe { g_object_unref(self.raw) }
    }
}

struct Page(Ptr);

impl Drop for Page {
    fn drop(&mut self) {
        unsafe { g_object_unref(self.0) }
    }
}

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Four bytes a pixel, blue first, the last always 255, rows packed.
    pub data: Vec<u8>,
}

impl Picture {
    pub fn grey(&self) -> Vec<u8> {
        self.data.chunks_exact(4).map(|p| ((p[0] as u32 + 2 * p[1] as u32 + p[2] as u32) >> 2) as u8).collect()
    }

    pub fn make_grey(&mut self) {
        for p in self.data.chunks_exact_mut(4) {
            let v = ((p[0] as u32 * 29 + p[1] as u32 * 150 + p[2] as u32 * 77) >> 8) as u8;
            p[..3].fill(v);
        }
    }

    /// Quarter turn clockwise.
    pub fn turned(&self) -> Picture {
        let (w, h) = (self.width, self.height);
        let mut data = vec![0; self.data.len()];
        for y in 0..h {
            for x in 0..w {
                let (from, to) = ((y * w + x) * 4, (x * h + (h - 1 - y)) * 4);
                data[to..to + 4].copy_from_slice(&self.data[from..from + 4]);
            }
        }
        Picture { width: h, height: w, data }
    }
}

impl Document {
    pub fn open(path: &Path, password: Option<&str>) -> Result<Self, OpenError> {
        let mut doc = Self::open_plain(path, password)?;
        // From the launcher, or by its name.
        let file = crate::guard::file(&path.to_string_lossy()).map(std::fs::File::from).or_else(|| std::fs::File::open(path).ok());
        let password = password.map(|p| CString::new(p).unwrap_or_default());
        doc.learn(file.and_then(|f| facts::read(f, password.as_deref())));
        if doc.sizes.iter().any(|(w, h)| w.max(*h) > LARGEST) {
            return Err(OpenError::Broken("o PDF tem uma página de tamanho impossível".into()));
        }
        Ok(doc)
    }

    fn learn(&mut self, facts: Option<Vec<Fact>>) {
        let facts = facts.filter(|f| f.len() == self.sizes.len());
        let doubts = self.doubts.get_mut().unwrap_or_else(PoisonError::into_inner);
        for (i, size) in self.sizes.iter_mut().enumerate() {
            let Some(Fact { unit, sized, cut }) = facts.as_ref().map(|f| f[i]) else {
                doubts.insert((i, Doubt::Unchecked));
                continue;
            };
            if !sized {
                doubts.insert((i, Doubt::NoSize));
            }
            if cut {
                doubts.insert((i, Doubt::Damaged));
            }
            self.units[i] = unit;
            *size = (size.0 * unit, size.1 * unit);
        }
    }

    pub fn doubts(&self, page: usize) -> Vec<Doubt> {
        self.doubts.lock().unwrap_or_else(PoisonError::into_inner).range((page, Doubt::Damaged)..=(page, Doubt::Unchecked)).map(|d| d.1).collect()
    }

    fn note(&self, page: usize, damaged: bool) {
        if damaged {
            self.doubts.lock().unwrap_or_else(PoisonError::into_inner).insert((page, Doubt::Damaged));
        }
    }

    /// Opens a file made by Piduf or CUPS, whose pages need no such care.
    pub fn open_plain(path: &Path, password: Option<&str>) -> Result<Self, OpenError> {
        let broken = |text: &str| OpenError::Broken(text.to_string());
        let given = crate::guard::file(&path.to_string_lossy());
        let full = if given.is_some() { path.to_path_buf() } else { path.canonicalize().map_err(|_| broken("arquivo não encontrado"))? };
        let c_path = CString::new(full.as_os_str().as_encoded_bytes()).map_err(|_| broken("nome de arquivo inválido"))?;
        Self::load(given, &c_path, password)
    }

    /// A PDF that is only in memory.
    pub fn from_bytes(data: &[u8]) -> Result<Self, OpenError> {
        use std::io::Write;
        let failed = |e: std::io::Error| OpenError::Broken(e.to_string());
        // 1: closed on exec.
        let raw = unsafe { memfd_create(c"piduf".as_ptr(), 1) };
        if raw < 0 {
            return Err(failed(std::io::Error::last_os_error()));
        }
        let mut file = unsafe { std::fs::File::from_raw_fd(raw) };
        file.write_all(data).and_then(|()| std::io::Seek::rewind(&mut file)).map_err(failed)?;
        Self::load(Some(file.into()), c"", None)
    }

    fn load(given: Option<OwnedFd>, c_path: &CStr, password: Option<&str>) -> Result<Self, OpenError> {
        let broken = |text: &str| OpenError::Broken(text.to_string());
        let c_pass = password.map(|p| CString::new(p).unwrap_or_default());
        let _guard = lock();
        unsafe {
            let mut error: *mut GError = std::ptr::null_mut();
            let pass = c_pass.as_ref().map_or(std::ptr::null(), |p| p.as_ptr());
            let raw = if let Some(fd) = given {
                // Poppler closes it.
                poppler_document_new_from_fd(fd.into_raw_fd(), pass, &mut error)
            } else {
                let file = g_file_new_for_path(c_path.as_ptr());
                let raw = poppler_document_new_from_gfile(file, pass, std::ptr::null_mut(), &mut error);
                g_object_unref(file);
                raw
            };
            if raw.is_null() {
                if error.is_null() {
                    return Err(broken("não é um PDF válido"));
                }
                let ours = (*error).domain == poppler_error_quark();
                let encrypted = ours && (*error).code == 1;
                // Poppler speaks only English; the rest comes from the system in the user's language.
                let text = if ours { "o arquivo está danificado ou não é um PDF".into() } else { CStr::from_ptr((*error).message).to_string_lossy().into_owned() };
                g_error_free(error);
                return Err(if encrypted { OpenError::Password } else { OpenError::Broken(text) });
            }
            let mut doc = Document { raw, sizes: Vec::new(), units: Vec::new(), doubts: Mutex::default() };
            for i in 0..poppler_document_get_n_pages(raw) {
                let (mut w, mut h) = (0.0, 0.0);
                let ((), damaged) = listen(&_guard, || {
                    let page = poppler_document_get_page(raw, i);
                    if !page.is_null() {
                        poppler_page_get_size(page, &mut w, &mut h);
                        g_object_unref(page);
                    }
                });
                doc.note(i as usize, damaged);
                doc.sizes.push((w, h));
                doc.units.push(1.0);
            }
            if doc.sizes.is_empty() || doc.sizes.iter().any(|(w, h)| *w <= 0.0 || *h <= 0.0) {
                drop(_guard);
                return Err(broken("o PDF tem páginas danificadas"));
            }
            if doc.sizes.iter().any(|(w, h)| w.max(*h) > LARGEST) {
                drop(_guard);
                return Err(broken("o PDF tem uma página de tamanho impossível"));
            }
            Ok(doc)
        }
    }

    unsafe fn page(&self, index: usize) -> Option<Page> {
        let raw = unsafe { poppler_document_get_page(self.raw, index as c_int) };
        (!raw.is_null()).then_some(Page(raw))
    }

    pub fn raster(&self, index: usize, scale: f64, printing: bool) -> Option<Picture> {
        let (w, h) = *self.sizes.get(index)?;
        let (width, height) = ((w * scale).round().max(1.0) as usize, (h * scale).round().max(1.0) as usize);
        let matrix = Matrix { xx: width as f64 / w, yx: 0.0, xy: 0.0, yy: height as f64 / h, x0: 0.0, y0: 0.0 };
        self.paint(index, width, height, &matrix, printing)
    }

    /// The page where `place` puts it on the paper. Does its own arithmetic, so a mistake in `write_sheets` shows.
    pub fn placed(&self, place: &Placement, paper: (f64, f64), scale: f64) -> Option<Picture> {
        let (w, h) = *self.sizes.get(place.page)?;
        let k = place.scale * scale;
        let (xx, yx, xy, yy) = match place.left.rem_euclid(360.0) as u32 {
            0 => (k, 0.0, 0.0, k),
            90 => (0.0, -k, k, 0.0),
            180 => (-k, 0.0, 0.0, -k),
            270 => (0.0, k, -k, 0.0),
            _ => return None,
        };
        let x0 = (paper.0 * scale - xx * w - xy * h) / 2.0;
        let y0 = (paper.1 * scale - yx * w - yy * h) / 2.0;
        let (width, height) = ((paper.0 * scale).round().max(1.0) as usize, (paper.1 * scale).round().max(1.0) as usize);
        self.paint(place.page, width, height, &Matrix { xx, yx, xy, yy, x0, y0 }, true)
    }

    fn paint(&self, index: usize, width: usize, height: usize, matrix: &Matrix, printing: bool) -> Option<Picture> {
        let (w, h) = *self.sizes.get(index)?;
        if width * height > 80_000_000 {
            return None;
        }
        let _guard = lock();
        unsafe {
            let page = self.page(index)?;
            let surface = cairo_image_surface_create(1, width as c_int, height as c_int);
            let cairo = cairo_create(surface);
            cairo_set_source_rgb(cairo, 1.0, 1.0, 1.0);
            cairo_paint(cairo);
            cairo_set_matrix(cairo, matrix);
            cairo_rectangle(cairo, 0.0, 0.0, w, h);
            cairo_clip(cairo);
            cairo_scale(cairo, self.units[index], self.units[index]);
            let ((), damaged) = listen(&_guard, || if printing { poppler_page_render_for_printing(page.0, cairo) } else { poppler_page_render(page.0, cairo) });
            self.note(index, damaged);
            cairo_surface_flush(surface);
            let raw = cairo_image_surface_get_data(surface);
            let stride = cairo_image_surface_get_stride(surface) as usize;
            let picture = (!raw.is_null() && cairo_status(cairo) == 0).then(|| {
                let mut data = Vec::with_capacity(width * height * 4);
                for y in 0..height {
                    data.extend_from_slice(std::slice::from_raw_parts(raw.add(y * stride), width * 4));
                }
                // Cairo leaves the fourth byte unset where it draws pictures; anyone who reads it as
                // transparency would lose them.
                data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
                Picture { width, height, data }
            });
            cairo_destroy(cairo);
            cairo_surface_destroy(surface);
            picture
        }
    }

    /// Rows `from..from + rows` of the page drawn at exactly sx, sy pixels a point, for paper.
    pub fn band(&self, index: usize, sx: f64, sy: f64, width: usize, from: usize, rows: usize) -> Option<Picture> {
        let _guard = lock();
        unsafe {
            let page = self.page(index)?;
            let surface = cairo_image_surface_create(1, width as c_int, rows as c_int);
            let cairo = cairo_create(surface);
            cairo_set_source_rgb(cairo, 1.0, 1.0, 1.0);
            cairo_paint(cairo);
            cairo_translate(cairo, 0.0, -(from as f64));
            cairo_scale(cairo, sx * self.units[index], sy * self.units[index]);
            let ((), damaged) = listen(&_guard, || poppler_page_render_for_printing(page.0, cairo));
            self.note(index, damaged);
            cairo_surface_flush(surface);
            let raw = cairo_image_surface_get_data(surface);
            let whole = !raw.is_null() && cairo_status(cairo) == 0 && cairo_surface_status(surface) == 0;
            // 32 bits a pixel leaves no padding between rows.
            let data = whole.then(|| std::slice::from_raw_parts(raw, width * rows * 4).to_vec());
            cairo_destroy(cairo);
            cairo_surface_destroy(surface);
            data.map(|data| Picture { width, height: rows, data })
        }
    }

    /// Boxes as fractions of the page: x, y, width, height from the top left.
    pub fn find(&self, index: usize, text: &str) -> Vec<[f64; 4]> {
        let (Some(&(w, h)), Ok(text)) = (self.sizes.get(index), CString::new(text)) else { return Vec::new() };
        let (w, h) = (w / self.units[index], h / self.units[index]);
        let _guard = lock();
        let mut out = Vec::new();
        unsafe {
            let Some(page) = self.page(index) else { return out };
            let (list, damaged) = listen(&_guard, || poppler_page_find_text(page.0, text.as_ptr()));
            self.note(index, damaged);
            let mut node = list;
            while !node.is_null() {
                let r = &*((*node).data as *const Rectangle);
                out.push([r.x1.min(r.x2) / w, 1.0 - r.y1.max(r.y2) / h, (r.x2 - r.x1).abs() / w, (r.y2 - r.y1).abs() / h]);
                poppler_rectangle_free((*node).data);
                node = (*node).next;
            }
            g_list_free(list);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub page: usize,
    pub scale: f64,
    /// Degrees to the left, counter clockwise.
    pub left: f64,
}

pub fn write_sheets(doc: &Document, out: &Path, width: f64, height: f64, places: &[Placement]) -> Result<(), String> {
    let c_out = CString::new(out.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    unsafe {
        let surface = cairo_pdf_surface_create(c_out.as_ptr(), width, height);
        let cairo = cairo_create(surface);
        let mut result = Ok(());
        for p in places {
            let _guard = lock();
            let (Some(page), Some(&(w, h))) = (doc.page(p.page), doc.sizes.get(p.page)) else {
                result = Err(format!("não consegui ler a página {}", p.page + 1));
                break;
            };
            cairo_save(cairo);
            cairo_translate(cairo, width / 2.0, height / 2.0);
            cairo_rotate(cairo, -p.left.to_radians());
            cairo_scale(cairo, p.scale, p.scale);
            cairo_translate(cairo, -w / 2.0, -h / 2.0);
            cairo_rectangle(cairo, 0.0, 0.0, w, h);
            cairo_clip(cairo);
            cairo_scale(cairo, doc.units[p.page], doc.units[p.page]);
            let ((), damaged) = listen(&_guard, || poppler_page_render_for_printing(page.0, cairo));
            doc.note(p.page, damaged);
            cairo_restore(cairo);
            cairo_show_page(cairo);
        }
        let drawn = cairo_status(cairo);
        cairo_destroy(cairo);
        cairo_surface_finish(surface);
        let saved = cairo_surface_status(surface);
        cairo_surface_destroy(surface);
        result?;
        if drawn != 0 || saved != 0 { Err("não consegui gravar a folha".into()) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::{Doubt, Fact, facts};
    use crate::selftest::make_with;
    use crate::sheet::{open, tests::dir};

    #[test]
    fn a_size_nobody_could_check_is_told() {
        let path = dir("unchecked").join("in.pdf");
        make_with(&path, 200.0, 200.0, "").unwrap();
        std::fs::write(path.with_extension("txt"), "not a PDF").unwrap();
        assert!(facts::read(std::fs::File::open(path.with_extension("txt")).unwrap(), None).is_none());
        let good = facts::read(std::fs::File::open(&path).unwrap(), None);
        assert_eq!(good, Some(vec![Fact { unit: 1.0, sized: true, cut: false }]));
        for (known, doubts) in [(good.clone(), vec![]), (None, vec![Doubt::Unchecked]), (good.map(|g| [g.clone(), g].concat()), vec![Doubt::Unchecked])] {
            let mut doc = open(&path).unwrap();
            doc.learn(known);
            assert_eq!(doc.doubts(0), doubts);
        }
    }

    #[test]
    fn every_pixel_is_solid() {
        // A dense one bit picture, as the codes on invoices: cairo leaves its fourth byte at 0.
        let row = "F0F00FF0".repeat(33) + "F0";
        let body = format!("q 43 0 0 43 40 40 cm BI /W 1060 /H 1060 /BPC 1 /CS /G /F /AHx ID {}> EI Q", row.repeat(1060));
        let path = dir("solid").join("in.pdf");
        make_with(&path, 200.0, 200.0, &body).unwrap();
        let picture = open(&path).unwrap().raster(0, 1.0, true).unwrap();
        assert!(picture.grey().iter().any(|v| *v < 200), "the picture is missing");
        let clear = picture.data.chunks_exact(4).filter(|p| p[3] != 255).count();
        assert_eq!(clear, 0, "see-through pixels");
    }
}
