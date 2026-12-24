//! The socket to the launcher, which opens files and talks to the outside for the sandboxed program.
//! Without a launcher (tests, `cargo run`) every function here says so and the program works alone.
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::{c_int, c_ulong, c_void};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}
#[repr(C)]
struct MsgHdr {
    name: *mut c_void,
    name_len: u32,
    iov: *mut IoVec,
    iov_len: usize,
    control: *mut c_void,
    control_len: usize,
    flags: c_int,
}
#[repr(C)]
struct Instruction(u16, u8, u8, u32);
#[repr(C)]
struct Program {
    len: u16,
    code: *const Instruction,
}

unsafe extern "C" {
    fn recvmsg(fd: c_int, message: *mut MsgHdr, flags: c_int) -> isize;
    fn sendmsg(fd: c_int, message: *const MsgHdr, flags: c_int) -> isize;
    fn prctl(option: c_int, a: c_ulong, b: c_ulong, c: c_ulong, d: c_ulong) -> c_int;
}

const MOST: usize = 200_001;
const HEADER: usize = 16;

type Answer = (Value, Vec<OwnedFd>);

static SOCKET: LazyLock<Option<OwnedFd>> = LazyLock::new(|| {
    let fd: RawFd = std::env::var("PIDUF_GUARD").ok()?.parse().ok().filter(|fd| *fd > 2)?;
    Some(unsafe { OwnedFd::from_raw_fd(fd) })
});
static FILES: LazyLock<Mutex<HashMap<String, OwnedFd>>> = LazyLock::new(Mutex::default);
static WAITING: LazyLock<Mutex<(u64, HashMap<u64, Sender<Answer>>)>> = LazyLock::new(Mutex::default);

fn lock<T>(m: &'static LazyLock<Mutex<T>>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn active() -> bool {
    SOCKET.is_some()
}

/// Forbids starting programs, for this thread and all it creates. x86_64, like the launcher.
pub fn forbid_programs() -> Result<(), String> {
    let refuse = 0x0005_0001;
    let code = [
        Instruction(0x20, 0, 0, 4),
        Instruction(0x15, 1, 0, 0xc000_003e),
        Instruction(0x06, 0, 0, 0x8000_0000),
        Instruction(0x20, 0, 0, 0),
        Instruction(0x35, 2, 0, 0x4000_0000),
        Instruction(0x15, 1, 0, 59),
        Instruction(0x15, 0, 1, 322),
        Instruction(0x06, 0, 0, refuse),
        Instruction(0x06, 0, 0, 0x7fff_0000),
    ];
    let program = Program { len: code.len() as u16, code: code.as_ptr() };
    let done = unsafe { prctl(38, 1, 0, 0, 0) == 0 && prctl(22, 2, &raw const program as c_ulong, 0, 0) == 0 };
    if done { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
}

fn receive(fd: RawFd) -> Option<(Value, Vec<OwnedFd>)> {
    let mut data = vec![0u8; MOST];
    let mut control = [0u64; 130];
    let mut iov = IoVec { base: data.as_mut_ptr().cast(), len: data.len() };
    let mut message = MsgHdr { name: std::ptr::null_mut(), name_len: 0, iov: &mut iov, iov_len: 1, control: control.as_mut_ptr().cast(), control_len: size_of_val(&control), flags: 0 };
    // Close on exec.
    let size = unsafe { recvmsg(fd, &mut message, 0x4000_0000) };
    let mut files = Vec::new();
    if message.control_len >= HEADER && control[1] == 1 | 1 << 32 {
        let count = (control[0] as usize).min(message.control_len).saturating_sub(HEADER) / 4;
        for i in 0..count {
            let raw = (control[2 + i / 2] >> (32 * (i % 2))) as u32 as RawFd;
            files.push(unsafe { OwnedFd::from_raw_fd(raw) });
        }
    }
    if size <= 0 {
        return None;
    }
    Some((serde_json::from_slice(&data[..size as usize]).unwrap_or(Value::Null), files))
}

fn send(message: &Value, files: &[RawFd]) -> Result<(), String> {
    let socket = SOCKET.as_ref().ok_or("sem o iniciador do Piduf")?;
    let mut data = message.to_string().into_bytes();
    let mut control = [0u64; 8];
    let used = HEADER + files.len() * 4;
    control[0] = used as u64;
    control[1] = 1 | 1 << 32;
    for (i, fd) in files.iter().enumerate() {
        control[2 + i / 2] |= (*fd as u32 as u64) << (32 * (i % 2));
    }
    let mut iov = IoVec { base: data.as_mut_ptr().cast(), len: data.len() };
    let control_len = if files.is_empty() { 0 } else { used.next_multiple_of(8) };
    let message = MsgHdr { name: std::ptr::null_mut(), name_len: 0, iov: &mut iov, iov_len: 1, control: control.as_mut_ptr().cast(), control_len, flags: 0 };
    let sent = unsafe { sendmsg(socket.as_raw_fd(), &message, 0x4000) };
    if sent < 0 { Err(std::io::Error::last_os_error().to_string()) } else { Ok(()) }
}

/// Reads the launcher's messages. Files are kept for `take`; everything else goes to `event`.
pub fn listen(event: impl Fn(Value) + Send + 'static) {
    let Some(socket) = SOCKET.as_ref() else { return };
    let fd = socket.as_raw_fd();
    std::thread::spawn(move || {
        while let Some((message, files)) = receive(fd) {
            if let Some(id) = message["id"].as_u64() {
                if let Some(waiting) = lock(&WAITING).1.remove(&id) {
                    let _ = waiting.send((message, files));
                }
                continue;
            }
            if let Some(paths) = message["paths"].as_array() {
                let mut known = lock(&FILES);
                for (path, file) in paths.iter().filter_map(Value::as_str).zip(files) {
                    known.insert(path.to_string(), file);
                }
            }
            event(message);
        }
        // The launcher is gone: whoever waits for an answer gets an error.
        lock(&WAITING).1.clear();
    });
}

/// The open file for a path the user chose, if it came from the launcher.
pub fn file(path: &str) -> Option<OwnedFd> {
    lock(&FILES).get(path)?.try_clone().ok()
}

pub fn forget(path: &str) {
    lock(&FILES).remove(path);
}

pub fn tell(message: &Value) {
    if let Err(e) = send(message, &[]) {
        eprintln!("piduf: {e}");
    }
}

/// Gives up when `stopped` says so, with an error; the caller knows why.
fn ask(message: Value, files: &[&File], limit: u64, stopped: &dyn Fn() -> bool) -> Result<Value, String> {
    Ok(ask_files(message, files, limit, stopped)?.0)
}

fn ask_files(mut message: Value, files: &[&File], limit: u64, stopped: &dyn Fn() -> bool) -> Result<Answer, String> {
    let (sender, answer): (Sender<Answer>, Receiver<Answer>) = channel();
    let id = {
        let mut waiting = lock(&WAITING);
        waiting.0 += 1;
        let id = waiting.0;
        waiting.1.insert(id, sender);
        id
    };
    message["id"] = json!(id);
    let raw: Vec<RawFd> = files.iter().map(|f| f.as_raw_fd()).collect();
    let end = Instant::now() + Duration::from_secs(limit);
    let got = send(&message, &raw).and_then(|()| {
        loop {
            match answer.recv_timeout(Duration::from_millis(20)) {
                Err(RecvTimeoutError::Timeout) if Instant::now() < end && !stopped() => {}
                got => break got.map_err(|_| "o Piduf não respondeu".to_string()),
            }
        }
    });
    lock(&WAITING).1.remove(&id);
    let got = got?;
    let error = got.0["error"].as_str().map(str::to_string);
    error.map_or(Ok(got), Err)
}

/// What the printer itself says. `None`: it did not answer.
pub fn printer(queue: &str) -> Result<Option<HashMap<String, String>>, String> {
    let got = ask(json!({"do": "printer", "queue": queue}), &[], 40, &|| false)?;
    if got["silent"] == json!(true) {
        return Ok(None);
    }
    let pairs = got["attrs"].as_object().into_iter().flatten();
    Ok(Some(pairs.filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()))
}

/// CUPS' page filter, run by the launcher. Returns whether it worked.
pub fn rehearse(options: &[(String, String)], sheet: &File, ppd: &File, out: &File, stopped: &dyn Fn() -> bool) -> Result<bool, String> {
    let done = ask(json!({"do": "rehearse", "options": options}), &[sheet, ppd, out], 1900, stopped);
    if done.is_err() {
        tell(&json!({"do": "halt"}));
    }
    Ok(done?["ok"] == json!(true))
}

/// The filters a queue runs on a kind of file: whether CUPS answered, and their names.
pub fn filters(options: &[(String, String)], ppd: &File, mime: &str, stopped: &dyn Fn() -> bool) -> Result<(bool, String), String> {
    let done = ask(json!({"do": "filters", "options": options, "kind": mime}), &[ppd], 40, stopped)?;
    Ok((done["ok"] == json!(true), done["filters"].as_str().unwrap_or_default().to_string()))
}

/// Asks, and tells the launcher to end the scanner's program if the answer is no longer wanted.
fn ask_scanner(message: Value, limit: u64, stopped: &dyn Fn() -> bool) -> Result<Answer, String> {
    let done = ask_files(message, &[], limit, stopped);
    if done.is_err() {
        tell(&json!({"do": "unscan"}));
    }
    done
}

pub fn scanners(stopped: &dyn Fn() -> bool) -> Result<Value, String> {
    Ok(ask_scanner(json!({"do": "scanners"}), 120, stopped)?.0)
}

/// The image and its resolution. The launcher asks the user first, who may take a while. None: the user said no.
pub fn scan(name: &str, stopped: &dyn Fn() -> bool) -> Result<Option<(File, f64)>, String> {
    let (about, files) = ask_scanner(json!({"do": "scan", "scanner": name}), 1200, stopped)?;
    if about["refused"] == json!(true) {
        return Ok(None);
    }
    let dpi = about["dpi"].as_f64().filter(|d| *d > 0.0);
    files.into_iter().next().map(File::from).zip(dpi).map(Some).ok_or_else(|| "O scanner não mandou nenhuma imagem.".to_string())
}

/// The image chosen in the open dialog, if any.
pub fn image(stopped: &dyn Fn() -> bool) -> Result<Option<File>, String> {
    Ok(ask_files(json!({"do": "image"}), &[], 3600, stopped)?.1.into_iter().next().map(File::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_cannot_start_after_the_lock() {
        // In a thread of its own, because the lock cannot be undone.
        let (before, after) = std::thread::spawn(|| {
            let run = || std::process::Command::new("/usr/bin/true").status().map(|s| s.success()).map_err(|e| e.raw_os_error());
            let before = run();
            forbid_programs().unwrap();
            (before, run())
        })
        .join()
        .unwrap();
        assert_eq!(before, Ok(true));
        assert_eq!(after, Err(Some(1)));
    }
}
