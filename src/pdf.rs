use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uchar, c_void};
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

unsafe extern "C" {
    fn g_file_new_for_path(path: *const c_char) -> Ptr;
    fn g_object_unref(object: Ptr);
    fn g_error_free(error: *mut GError);
    fn g_list_free(list: *mut GList);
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
    fn cairo_scale(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_translate(cairo: Ptr, x: c_double, y: c_double);
    fn cairo_rotate(cairo: Ptr, angle: c_double);
    fn cairo_rectangle(cairo: Ptr, x: c_double, y: c_double, w: c_double, h: c_double);
    fn cairo_clip(cairo: Ptr);
    fn cairo_show_page(cairo: Ptr);
}

// Poppler shares state between documents, so one call runs at a time.
static POPPLER: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    POPPLER.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, PartialEq)]
pub enum OpenError {
    Password,
    Broken(String),
}

pub struct Document {
    raw: Ptr,
    pub sizes: Vec<(f64, f64)>,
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
    /// Four bytes a pixel, blue first, rows packed.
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
        let broken = |text: &str| OpenError::Broken(text.to_string());
        let full = path.canonicalize().map_err(|_| broken("arquivo não encontrado"))?;
        let c_path = CString::new(full.as_os_str().as_encoded_bytes()).map_err(|_| broken("nome de arquivo inválido"))?;
        let c_pass = password.map(|p| CString::new(p).unwrap_or_default());
        let _guard = lock();
        unsafe {
            let file = g_file_new_for_path(c_path.as_ptr());
            let mut error: *mut GError = std::ptr::null_mut();
            let raw = poppler_document_new_from_gfile(file, c_pass.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()), std::ptr::null_mut(), &mut error);
            g_object_unref(file);
            if raw.is_null() {
                if error.is_null() {
                    return Err(broken("não é um PDF válido"));
                }
                let encrypted = (*error).code == 1;
                let text = CStr::from_ptr((*error).message).to_string_lossy().into_owned();
                g_error_free(error);
                return Err(if encrypted { OpenError::Password } else { OpenError::Broken(text) });
            }
            let mut doc = Document { raw, sizes: Vec::new() };
            for i in 0..poppler_document_get_n_pages(raw) {
                let page = poppler_document_get_page(raw, i);
                let (mut w, mut h) = (0.0, 0.0);
                if !page.is_null() {
                    poppler_page_get_size(page, &mut w, &mut h);
                    g_object_unref(page);
                }
                doc.sizes.push((w, h));
            }
            if doc.sizes.is_empty() || doc.sizes.iter().any(|(w, h)| *w <= 0.0 || *h <= 0.0) {
                drop(_guard);
                return Err(broken("o PDF tem páginas danificadas"));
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
            cairo_scale(cairo, width as f64 / w, height as f64 / h);
            if printing { poppler_page_render_for_printing(page.0, cairo) } else { poppler_page_render(page.0, cairo) }
            cairo_surface_flush(surface);
            let raw = cairo_image_surface_get_data(surface);
            let stride = cairo_image_surface_get_stride(surface) as usize;
            let picture = (!raw.is_null()).then(|| {
                let mut data = Vec::with_capacity(width * height * 4);
                for y in 0..height {
                    data.extend_from_slice(std::slice::from_raw_parts(raw.add(y * stride), width * 4));
                }
                Picture { width, height, data }
            });
            cairo_destroy(cairo);
            cairo_surface_destroy(surface);
            picture
        }
    }

    /// Boxes as fractions of the page: x, y, width, height from the top left.
    pub fn find(&self, index: usize, text: &str) -> Vec<[f64; 4]> {
        let (Some(&(w, h)), Ok(text)) = (self.sizes.get(index), CString::new(text)) else { return Vec::new() };
        let _guard = lock();
        let mut out = Vec::new();
        unsafe {
            let Some(page) = self.page(index) else { return out };
            let list = poppler_page_find_text(page.0, text.as_ptr());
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

pub struct Placement {
    pub page: usize,
    pub scale: f64,
    /// Degrees, counter clockwise.
    pub turn: f64,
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
            cairo_rotate(cairo, -p.turn.to_radians());
            cairo_scale(cairo, p.scale, p.scale);
            cairo_translate(cairo, -w / 2.0, -h / 2.0);
            cairo_rectangle(cairo, 0.0, 0.0, w, h);
            cairo_clip(cairo);
            poppler_page_render_for_printing(page.0, cairo);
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
