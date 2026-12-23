mod bridge;
mod cups;
mod entry;
mod pdf;
mod selftest;
mod sheet;
mod store;

fn main() {
    store::clean_old();
    if std::env::args().nth(1).as_deref() == Some("--conferir") {
        std::process::exit(selftest::run());
    }
    let code = entry::ffi::run_app();
    store::clean_mine();
    std::process::exit(code);
}
