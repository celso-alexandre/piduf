mod bridge;
mod compare;
#[cfg(test)]
mod corpus;
mod cups;
mod entry;
mod facts;
mod guard;
mod jpeg;
mod measure;
mod pdf;
mod pixels;
mod scanner;
#[cfg(test)]
mod scantest;
mod selftest;
mod sheet;
mod store;
mod testpage;
mod trial;
mod verified;

fn main() {
    if guard::active()
        && let Err(e) = guard::forbid_programs()
    {
        eprintln!("piduf: sem isolamento: {e}");
        std::process::exit(1);
    }
    store::clean_old();
    if std::env::args().nth(1).as_deref() == Some("--conferir") {
        guard::listen(|_| {});
        std::process::exit(selftest::run());
    }
    let code = entry::ffi::run_app();
    store::clean_mine();
    std::process::exit(code);
}
