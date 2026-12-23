#[cxx::bridge]
pub mod ffi {
    struct Rendered {
        width: i32,
        height: i32,
        data: Vec<u8>,
    }
    extern "Rust" {
        fn render_page(id: &str, width: i32) -> Rendered;
        fn startup_files() -> String;
    }
    unsafe extern "C++" {
        include!("piduf/cpp/run.h");
        fn run_app() -> i32;
    }
}

use crate::bridge::startup_files;

/// `<document>/<page>/<flags>`: g = grey, t = quarter turn back to reading position, p = as printed.
fn render_page(id: &str, width: i32) -> ffi::Rendered {
    let mut parts = id.split('/');
    let picture = (|| {
        let doc = crate::store::get(parts.next()?)?;
        let page: usize = parts.next()?.parse().ok()?;
        let flags = parts.next().unwrap_or("");
        let turned = flags.contains('t');
        let (w, h) = *doc.sizes.get(page)?;
        let mut picture = doc.raster(page, width.clamp(16, 6000) as f64 / if turned { h } else { w }, flags.contains('p'))?;
        if flags.contains('g') {
            picture.make_grey();
        }
        Some(if turned { picture.turned() } else { picture })
    })();
    picture.map_or(ffi::Rendered { width: 0, height: 0, data: Vec::new() }, |p| ffi::Rendered { width: p.width as i32, height: p.height as i32, data: p.data })
}
