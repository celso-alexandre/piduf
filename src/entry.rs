use std::sync::atomic::{AtomicU64, Ordering};

#[cxx::bridge]
pub mod ffi {
    struct Rendered {
        width: i32,
        height: i32,
        data: Vec<u8>,
    }
    extern "Rust" {
        fn render_page(id: &str, width: i32) -> Rendered;
    }
    unsafe extern "C++" {
        include!("piduf/cpp/run.h");
        fn run_app() -> i32;
    }
}

/// Goes up when the window no longer wants the page it asked for at the printer's resolution.
pub static WANTED: AtomicU64 = AtomicU64::new(0);

/// `<document>/<page>/<flags>`: g = grey, t = quarter turn back to reading position, p = as printed.
/// With `/<name>` after it, the page is made from the very pixels the printer gets.
pub fn render_page(id: &str, width: i32) -> ffi::Rendered {
    let mut parts = id.split('/');
    let picture = (|| {
        let key = parts.next()?;
        let doc = crate::store::get(key)?;
        let page: usize = parts.next()?.parse().ok()?;
        let flags = parts.next().unwrap_or("");
        let turned = flags.contains('t');
        let (w, h) = *doc.sizes.get(page)?;
        if let Some(name) = parts.next() {
            let (spec, asked) = (crate::store::spec(key, name)?, WANTED.load(Ordering::SeqCst));
            let across = if turned { width as f64 * w / h } else { width as f64 };
            let (picture, drawn) = crate::pixels::page(&doc, &spec, page, across.round() as usize, &|| WANTED.load(Ordering::SeqCst) != asked).ok()?;
            crate::store::put_shown(key, name, page, drawn);
            return Some(if turned { picture.turned() } else { picture });
        }
        // Cairo draws up to 32767 pixels a side. A longer page comes smaller and the window stretches it.
        let most = (32_000.0 / w.max(h)).min((79_000_000.0 / (w * h)).sqrt());
        let scale = (width.clamp(16, 6000) as f64 / if turned { h } else { w }).min(most);
        let mut picture = doc.raster(page, scale, flags.contains('p'))?;
        if flags.contains('g') {
            picture.make_grey();
        }
        Some(if turned { picture.turned() } else { picture })
    })();
    picture.map_or(ffi::Rendered { width: 0, height: 0, data: Vec::new() }, |p| ffi::Rendered { width: p.width as i32, height: p.height as i32, data: p.data })
}
