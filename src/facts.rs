//! What Poppler does not tell about the pages of a file: UserUnit, whether it had to make up a size, and photos cut short.
//! Read with qpdf, which is loaded when needed: without it Piduf still opens files, and says that it could not check.
use crate::jpeg;
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uchar, c_uint, c_ulonglong, c_void};

type Ptr = *mut c_void;
type Item = c_uint;

unsafe extern "C" {
    fn dlopen(name: *const c_char, how: c_int) -> Ptr;
    fn dlsym(library: Ptr, name: *const c_char) -> Ptr;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fact {
    /// How many points one unit of the page is.
    pub unit: f64,
    /// The file gives the page a size.
    pub sized: bool,
    /// It shows a JPEG that ends too early.
    pub cut: bool,
}

const LIBRARIES: [&CStr; 3] = [c"libqpdf.so.30", c"libqpdf.so.31", c"libqpdf.so.32"];
const MOST_BYTES: u64 = 1 << 30;
const MOST_NODES: usize = 1_000_000;

struct Qpdf {
    library: Ptr,
    raw: Ptr,
}

macro_rules! call {
    ($self:expr, $name:literal, ($($kind:ty),*) -> $out:ty, $($value:expr),*) => {{
        // SAFETY: the types are those of qpdf-c.h, which qpdf keeps the same between versions.
        let f: unsafe extern "C" fn(Ptr $(, $kind)*) -> $out = unsafe { std::mem::transmute($self.symbol($name)) };
        unsafe { f($self.raw $(, $value)*) }
    }};
}

impl Drop for Qpdf {
    fn drop(&mut self) {
        let clean: unsafe extern "C" fn(*mut Ptr) = unsafe { std::mem::transmute(self.symbol(c"qpdf_cleanup")) };
        unsafe { clean(&mut self.raw) }
    }
}

const NAMES: [&CStr; 29] = [
    c"qpdf_init", c"qpdf_cleanup", c"qpdf_silence_errors", c"qpdf_set_suppress_warnings", c"qpdf_read_memory", c"qpdf_get_root", c"qpdf_oh_get_key", c"qpdf_oh_is_dictionary",
    c"qpdf_oh_is_array", c"qpdf_oh_is_number", c"qpdf_oh_get_numeric_value", c"qpdf_oh_get_array_n_items", c"qpdf_oh_get_array_item", c"qpdf_oh_get_object_id", c"qpdf_oh_release",
    c"qpdf_oh_is_stream", c"qpdf_oh_is_name", c"qpdf_oh_get_name", c"qpdf_oh_get_dict", c"qpdf_oh_begin_dict_key_iter", c"qpdf_oh_dict_more_keys", c"qpdf_oh_dict_next_key",
    c"qpdf_oh_get_stream_data", c"qpdf_oh_free_buffer", c"qpdf_oh_new_stream", c"qpdf_oh_replace_stream_data", c"qpdf_oh_new_array", c"qpdf_oh_append_item", c"qpdf_oh_new_null",
];

impl Qpdf {
    fn new() -> Option<Qpdf> {
        let library = LIBRARIES.iter().map(|l| unsafe { dlopen(l.as_ptr(), 2) }).find(|l| !l.is_null())?;
        if NAMES.iter().any(|n| unsafe { dlsym(library, n.as_ptr()) }.is_null()) {
            return None;
        }
        let init: unsafe extern "C" fn() -> Ptr = unsafe { std::mem::transmute(dlsym(library, c"qpdf_init".as_ptr())) };
        let q = Qpdf { library, raw: unsafe { init() } };
        call!(q, c"qpdf_silence_errors", () -> (),);
        call!(q, c"qpdf_set_suppress_warnings", (c_int) -> (), 1);
        Some(q)
    }
    fn symbol(&self, name: &CStr) -> Ptr {
        unsafe { dlsym(self.library, name.as_ptr()) }
    }
    fn key(&self, item: Item, name: &CStr) -> Item {
        call!(self, c"qpdf_oh_get_key", (Item, *const c_char) -> Item, item, name.as_ptr())
    }
    fn is(&self, what: &CStr, item: Item) -> bool {
        let f: unsafe extern "C" fn(Ptr, Item) -> c_int = unsafe { std::mem::transmute(self.symbol(what)) };
        unsafe { f(self.raw, item) != 0 }
    }
    fn number(&self, item: Item) -> Option<f64> {
        self.is(c"qpdf_oh_is_number", item).then(|| call!(self, c"qpdf_oh_get_numeric_value", (Item) -> c_double, item)).filter(|v| v.is_finite())
    }
    fn array(&self, item: Item) -> Vec<Item> {
        if !self.is(c"qpdf_oh_is_array", item) {
            return Vec::new();
        }
        let n = call!(self, c"qpdf_oh_get_array_n_items", (Item) -> c_int, item);
        (0..n).map(|i| call!(self, c"qpdf_oh_get_array_item", (Item, c_int) -> Item, item, i)).collect()
    }
    fn free(&self, item: Item) {
        call!(self, c"qpdf_oh_release", (Item) -> (), item)
    }

    /// Whether a node has a MediaBox of its own, and if it is one: four numbers around some area.
    fn sized(&self, node: Item) -> Option<bool> {
        let edges = self.array(self.key(node, c"/MediaBox"));
        let numbers: Vec<f64> = edges.iter().filter_map(|e| self.number(*e)).collect();
        match numbers[..] {
            [a, b, c, d] if edges.len() == 4 => Some((c - a).abs() > 0.0 && (d - b).abs() > 0.0),
            _ if edges.is_empty() => None,
            _ => Some(false),
        }
    }

    fn text(&self, raw: *const c_char) -> CString {
        unsafe { CStr::from_ptr(raw) }.to_owned()
    }
    fn name(&self, item: Item) -> Option<String> {
        self.is(c"qpdf_oh_is_name", item).then(|| self.text(call!(self, c"qpdf_oh_get_name", (Item) -> *const c_char, item)).to_string_lossy().into_owned())
    }
    fn keys(&self, dictionary: Item) -> Vec<CString> {
        let mut out = Vec::new();
        if self.is(c"qpdf_oh_is_dictionary", dictionary) {
            call!(self, c"qpdf_oh_begin_dict_key_iter", (Item) -> (), dictionary);
            while call!(self, c"qpdf_oh_dict_more_keys", () -> c_int,) != 0 {
                out.push(self.text(call!(self, c"qpdf_oh_dict_next_key", () -> *const c_char,)));
            }
        }
        out
    }
    /// A stream's own dictionary, and nothing for anything else.
    fn head(&self, stream: Item) -> Option<Item> {
        self.is(c"qpdf_oh_is_stream", stream).then(|| call!(self, c"qpdf_oh_get_dict", (Item) -> Item, stream))
    }
    /// As it lies in the file, but unlocked; or unpacked, if every filter is of the common kinds.
    fn data(&self, stream: Item, unpacked: bool) -> Option<Vec<u8>> {
        self.head(stream)?;
        let (mut done, mut raw, mut size): (c_int, *mut c_uchar, usize) = (0, std::ptr::null_mut(), 0);
        let result = call!(self, c"qpdf_oh_get_stream_data", (Item, c_int, *mut c_int, *mut *mut c_uchar, *mut usize) -> c_int, stream, unpacked as c_int, &mut done, &mut raw, &mut size);
        if raw.is_null() {
            return None;
        }
        let out = unsafe { std::slice::from_raw_parts(raw, size) }.to_vec();
        // The only one that does not take the document.
        let free: unsafe extern "C" fn(*mut *mut c_uchar) = unsafe { std::mem::transmute(self.symbol(c"qpdf_oh_free_buffer")) };
        unsafe { free(&mut raw) };
        (result & 2 == 0 && (done != 0 || !unpacked)).then_some(out)
    }

    /// The JPEG of a picture, taken out of any other packing around it.
    fn photo(&self, picture: Item) -> Option<Vec<u8>> {
        let head = self.head(picture)?;
        let own = |key: &CStr| {
            let value = self.key(head, key);
            if self.is(c"qpdf_oh_is_array", value) { self.array(value) } else { vec![value] }
        };
        let filters = own(c"/Filter");
        if !matches!(self.name(*filters.last()?)?.as_str(), "/DCTDecode" | "/DCT") {
            return None;
        }
        let raw = self.data(picture, false)?;
        if filters.len() == 1 {
            return Some(raw);
        }
        // A stand-in with every filter but the last, because qpdf unpacks all or nothing.
        let part = |items: &[Item]| {
            let array = call!(self, c"qpdf_oh_new_array", () -> Item,);
            items.iter().for_each(|i| call!(self, c"qpdf_oh_append_item", (Item, Item) -> (), array, *i));
            array
        };
        let settings = own(c"/DecodeParms");
        let settings = if settings.len() == filters.len() { part(&settings[..filters.len() - 1]) } else { call!(self, c"qpdf_oh_new_null", () -> Item,) };
        let outer = call!(self, c"qpdf_oh_new_stream", () -> Item,);
        let filters = part(&filters[..filters.len() - 1]);
        call!(self, c"qpdf_oh_replace_stream_data", (Item, *const c_uchar, usize, Item, Item) -> (), outer, raw.as_ptr(), raw.len(), filters, settings);
        self.data(outer, true)
    }

    /// Whether drawing this picture, form or pattern shows a cut JPEG.
    fn cut(&self, drawing: Item, resources: Item, known: &mut HashMap<c_int, bool>) -> bool {
        let id = call!(self, c"qpdf_oh_get_object_id", (Item) -> c_int, drawing);
        if let Some(answer) = known.get(&id) {
            return *answer;
        }
        let Some(head) = self.head(drawing) else { return false };
        // It may contain itself.
        known.insert(id, false);
        let answer = if self.name(self.key(head, c"/Subtype")).as_deref() == Some("/Image") {
            self.photo(drawing).is_some_and(|p| jpeg::cut(&p)) || self.cut(self.key(head, c"/SMask"), resources, known)
        } else {
            let own = self.key(head, c"/Resources");
            self.uses_cut(if self.is(c"qpdf_oh_is_dictionary", own) { own } else { resources }, &|| self.data(drawing, true).unwrap_or_default(), known)
        };
        known.insert(id, answer);
        answer
    }

    /// Pages often share one list of resources, so a cut picture counts only where its name is used.
    fn uses_cut(&self, resources: Item, content: &dyn Fn() -> Vec<u8>, known: &mut HashMap<c_int, bool>) -> bool {
        if !self.is(c"qpdf_oh_is_dictionary", resources) {
            return false;
        }
        let mut bad = Vec::new();
        for kind in [c"/XObject", c"/Pattern"] {
            let list = self.key(resources, kind);
            for name in self.keys(list) {
                if self.cut(self.key(list, &name), resources, known) {
                    bad.push(name.into_bytes());
                }
            }
        }
        !bad.is_empty() && names(&content()).iter().any(|n| bad.contains(n))
    }

    fn page_shows_cut(&self, page: Item, resources: Item, known: &mut HashMap<c_int, bool>) -> bool {
        let content = || {
            let contents = self.key(page, c"/Contents");
            let parts = if self.is(c"qpdf_oh_is_array", contents) { self.array(contents) } else { vec![contents] };
            parts.into_iter().filter_map(|p| self.data(p, true)).collect::<Vec<_>>().join(&b'\n')
        };
        let annotation = |note: Item, known: &mut HashMap<c_int, bool>| {
            // Shown and printed: not hidden, and marked for paper.
            let flags = self.number(self.key(note, c"/F")).unwrap_or(0.0) as i64;
            let look = self.key(self.key(note, c"/AP"), c"/N");
            let state = self.name(self.key(note, c"/AS")).and_then(|s| CString::new(s).ok());
            let look = if self.is(c"qpdf_oh_is_dictionary", look) { state.map(|s| self.key(look, &s)) } else { Some(look) };
            flags & 6 == 4 && look.is_some_and(|l| self.cut(l, resources, known))
        };
        self.uses_cut(resources, &content, known) || self.array(self.key(page, c"/Annots")).into_iter().any(|a| self.is(c"qpdf_oh_is_dictionary", a) && annotation(a, known))
    }

    /// Walks the page tree by itself: qpdf's own list gives up on deep trees and repairs what it dislikes.
    fn pages(&self, photos: bool) -> Option<Vec<Fact>> {
        let mut known = HashMap::new();
        let root = call!(self, c"qpdf_get_root", () -> Item,);
        let mut waiting = vec![(self.key(root, c"/Pages"), false, root)];
        let (mut seen, mut out) = (HashSet::new(), Vec::new());
        while let Some((node, inherited, resources)) = waiting.pop() {
            let id = call!(self, c"qpdf_oh_get_object_id", (Item) -> c_int, node);
            if !self.is(c"qpdf_oh_is_dictionary", node) || seen.len() > MOST_NODES {
                return None;
            }
            let sized = self.sized(node).unwrap_or(inherited);
            let own = self.key(node, c"/Resources");
            let resources = if self.is(c"qpdf_oh_is_dictionary", own) { own } else { resources };
            let kids = self.key(node, c"/Kids");
            if self.is(c"qpdf_oh_is_array", kids) {
                if id > 0 && !seen.insert(id) {
                    return None;
                }
                waiting.extend(self.array(kids).into_iter().rev().map(|k| (k, sized, resources)));
            } else {
                let unit = self.number(self.key(node, c"/UserUnit")).filter(|u| *u > 0.0).unwrap_or(1.0);
                out.push(Fact { unit, sized, cut: photos && self.page_shows_cut(node, resources, &mut known) });
                self.free(own);
            }
            self.free(kids);
            self.free(node);
        }
        Some(out)
    }
}

/// Every name in a drawing, with its slash.
fn names(content: &[u8]) -> Vec<Vec<u8>> {
    let end = |b: &u8| b.is_ascii_whitespace() || b"\0()<>[]{}/%".contains(b);
    let hex = |b: Option<&u8>| (*b? as char).to_digit(16);
    let mut out = Vec::new();
    for (i, _) in content.iter().enumerate().filter(|(_, b)| **b == b'/') {
        let rest = &content[i + 1..];
        let raw = &rest[..rest.iter().position(end).unwrap_or(rest.len())];
        let (mut name, mut at) = (vec![b'/'], 0);
        while at < raw.len() {
            match (raw[at], hex(raw.get(at + 1)), hex(raw.get(at + 2))) {
                (b'#', Some(a), Some(b)) => {
                    name.push((a * 16 + b) as u8);
                    at += 3;
                }
                (plain, ..) => {
                    name.push(plain);
                    at += 1;
                }
            }
        }
        out.push(name);
    }
    out
}

/// One fact for each page, or nothing if the file cannot be read this way.
pub fn read(mut file: std::fs::File, password: Option<&CStr>) -> Option<Vec<Fact>> {
    use std::io::{Read, Seek};
    if file.metadata().ok()?.len() > MOST_BYTES {
        return None;
    }
    let mut data = Vec::new();
    file.rewind().ok()?;
    file.read_to_end(&mut data).ok()?;
    // Junk before the header moves every address in the file; Poppler counts from the header too.
    let start = data.windows(5).take(1024).position(|w| w == b"%PDF-").unwrap_or(0);
    let data = &data[start..];
    let q = Qpdf::new()?;
    let pass = password.map_or(std::ptr::null(), CStr::as_ptr);
    let result = call!(q, c"qpdf_read_memory", (*const c_char, *const c_char, c_ulonglong, *const c_char) -> c_int, c"pdf".as_ptr(), data.as_ptr().cast(), data.len() as c_ulonglong, pass);
    // 1: it had to be repaired. 2: it cannot be read.
    if result & 2 != 0 { None } else { q.pages(data.windows(3).any(|w| w == b"DCT")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selftest::assemble;

    /// Pages that share one list of resources: I is a cut photo, W a whole one, and F, P and M hold I in a
    /// form, a pattern and the mask of a whole photo.
    fn cut_pages(pages: &[(&str, &str)]) -> Vec<bool> {
        let whole = &crate::jpeg::tests::photos("image-photos")[0];
        let stream = |head: &str, data: &[u8]| [format!("<<{head}/Length {}>>stream\n", data.len()).as_bytes(), data, b"\nendstream"].concat();
        let photo = "/Type/XObject/Subtype/Image/Width 131/Height 90/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode";
        let inside = "/Resources<</XObject<</X#20y 4 0 R>>>>/BBox[0 0 200 200]";
        let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 9 + 3 * i)).collect();
        let mut objects = vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            format!("<</Type/Pages/Kids[{kids}]/Count {}/Resources 3 0 R/MediaBox[0 0 200 200]>>", pages.len()).into_bytes(),
            b"<</XObject<</I 4 0 R/W 5 0 R/F 6 0 R/M 8 0 R>>/Pattern<</P 7 0 R>>>>".to_vec(),
            stream(photo, &whole[..whole.len() / 2]),
            stream(photo, whole),
            stream(&format!("/Type/XObject/Subtype/Form{inside}"), b"100 0 0 100 0 0 cm /X#20y Do"),
            stream(&format!("/PatternType 1/PaintType 1/TilingType 1/XStep 200/YStep 200{inside}"), b"100 0 0 100 0 0 cm /X#20y Do"),
            stream(&format!("{photo}/SMask 4 0 R"), whole),
        ];
        for (i, (content, note)) in pages.iter().enumerate() {
            let n = 9 + 3 * i;
            objects.push(format!("<</Type/Page/Parent 2 0 R/Contents[{} 0 R]/Annots[{} 0 R]>>", n + 1, n + 2).into_bytes());
            objects.push(stream("", content.as_bytes()));
            objects.push(format!("<</Type/Annot/Subtype/Stamp/Rect[0 0 100 100]{note}>>").into_bytes());
        }
        let path = crate::sheet::tests::dir("facts").join("in.pdf");
        std::fs::write(&path, assemble(&objects)).unwrap();
        let facts = read(std::fs::File::open(path).unwrap(), None).unwrap();
        assert_eq!(facts.len(), pages.len());
        facts.iter().map(|f| f.cut).collect()
    }

    #[test]
    fn a_cut_photo_counts_only_where_it_shows() {
        let pages = [("/I Do", ""), ("/W Do", ""), ("0 g 0 0 9 9 re f", ""), ("/F Do", ""), ("/Pattern cs /P scn 0 0 90 90 re f", ""), ("/M Do", ""), ("/W Do % /Id", "")];
        assert_eq!(cut_pages(&pages), [true, false, false, true, true, true, false]);
        let notes = ["/F 4/AP<</N 6 0 R>>", "/F 6/AP<</N 6 0 R>>", "/AP<</N 6 0 R>>", "/F 4/AS/On/AP<</N<</On 6 0 R/Off 5 0 R>>>>", "/F 4/AS/Off/AP<</N<</On 6 0 R/Off 5 0 R>>>>"];
        assert_eq!(cut_pages(&notes.map(|n| ("/W Do", n))), [true, false, false, true, false]);
    }
}
