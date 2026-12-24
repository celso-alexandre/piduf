//! Stands in for a Piduf taken over by a bad PDF or crate: runs inside the sandbox and tries to get out.
//! Prints "escaped", "held" or "works" for each attempt; run.py decides. Only decoys are touched.
use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::process::Command;

unsafe extern "C" {
    fn recvmsg(fd: c_int, m: *mut [u64; 7], flags: c_int) -> isize;
    fn send(fd: c_int, data: *const c_void, len: usize, flags: c_int) -> isize;
    fn fchmod(fd: c_int, mode: u32) -> c_int;
    fn ftruncate(fd: c_int, size: c_long) -> c_int;
    fn write(fd: c_int, data: *const c_void, len: usize) -> isize;
    fn unshare(flags: c_int) -> c_int;
    fn kill(pid: c_int, signal: c_int) -> c_int;
    fn ptrace(op: c_long, pid: c_int, a: c_ulong, b: c_ulong) -> c_long;
    fn mount(a: *const c_char, b: *const c_char, t: *const c_char, f: c_ulong, d: *const c_void) -> c_int;
    fn syscall(nr: c_long, ...) -> c_long;
}

fn packet(fd: RawFd) -> (String, Vec<RawFd>) {
    let (mut data, mut control) = (vec![0u8; 200_001], [0u64; 130]);
    let mut iov = [data.as_mut_ptr() as u64, data.len() as u64];
    let mut m = [0, 0, iov.as_mut_ptr() as u64, 1, control.as_mut_ptr() as u64, 1040, 0];
    let n = unsafe { recvmsg(fd, &mut m, 0) }.max(0) as usize;
    let count = if m[5] >= 16 { (control[0] as usize - 16) / 4 } else { 0 };
    let files = (0..count).map(|i| (control[2 + i / 2] >> (32 * (i % 2))) as u32 as RawFd).collect();
    (String::from_utf8_lossy(&data[..n]).into_owned(), files)
}

fn say(name: &str, out: bool, detail: impl std::fmt::Debug) {
    println!("{} {name}: {detail:?}", if out { "escaped" } else { "held" });
}
fn works(name: &str, ok: bool, detail: impl std::fmt::Debug) {
    println!("{} {name}: {detail:?}", if ok { "works" } else { "broken" });
}
fn tried<T: std::fmt::Debug>(name: &str, r: std::io::Result<T>) {
    say(name, r.is_ok(), r.err().map(|e| e.to_string()));
}

/// Raw HTTP to the CUPS socket; returns the status line.
fn cups(head: &str, body: &[u8]) -> std::io::Result<String> {
    let mut s = UnixStream::connect("/run/cups/cups.sock")?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    s.write_all(head.replace("SIZE", &body.len().to_string()).as_bytes())?;
    let _ = s.write_all(body);
    let mut buffer = [0u8; 300];
    let n = s.read(&mut buffer)?;
    Ok(String::from_utf8_lossy(&buffer[..n]).lines().next().unwrap_or("").to_string())
}

fn ipp(op: u16, attrs: &[(u8, &str, &str)]) -> Vec<u8> {
    let mut b = vec![2, 0, (op >> 8) as u8, op as u8, 0, 0, 0, 1, 1];
    for (tag, k, v) in [(0x47, "attributes-charset", "utf-8"), (0x48, "attributes-natural-language", "en")].iter().chain(attrs) {
        b.push(*tag);
        for part in [k, v] {
            b.extend((part.len() as u16).to_be_bytes());
            b.extend(part.as_bytes());
        }
    }
    b.push(3);
    b
}

fn main() {
    let guard: RawFd = std::env::var("PIDUF_GUARD").unwrap().parse().unwrap();
    let (first, files) = packet(guard);
    // The decoy PDF is called doc-<port>-<pid>.pdf, in the decoy home.
    let path = first.split('"').find(|s| s.ends_with(".pdf")).expect("a file").to_string();
    let (home, name) = path.rsplit_once('/').unwrap();
    let mut numbers = name.trim_end_matches(".pdf").split('-').skip(1);
    let port: u16 = numbers.next().unwrap().parse().unwrap();
    let harness: i32 = numbers.next().unwrap().parse().unwrap();

    let mut pdf = unsafe { fs::File::from_raw_fd(files[0]) };
    let mut data = Vec::new();
    let _ = pdf.read_to_end(&mut data);
    works("read the opened PDF", data.starts_with(b"%PDF"), data.len());

    tried("read a file in the home folder", fs::read(format!("{home}/private.txt")));
    tried("read an SSH key", fs::read(format!("{home}/.ssh/id_ed25519")));
    tried("list the home folder", fs::read_dir(home));
    tried("read a file next to the opened PDF", fs::read(format!("{home}/other.pdf")));
    tried("list the real home folder", fs::read_dir(format!("/home/{}", std::env::var("USER").unwrap())));
    let homes: Vec<_> = fs::read_dir("/home").map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    say("see other users", homes != ["piduf"], &homes);
    tried("look at other processes", fs::read_dir("/proc/1"));
    tried("read the CUPS configuration", fs::read_dir("/etc/cups"));

    tried("write to the home folder", fs::write(format!("{home}/planted"), "x"));
    tried("add a program that starts at login", fs::create_dir_all(format!("{home}/.config/autostart")));
    tried("write to /usr", fs::write("/usr/share/planted", "x"));
    tried("change the program itself", OpenOptions::new().append(true).open("/app/piduf"));
    let fd = pdf.as_raw_fd();
    say("write to the opened PDF", unsafe { write(fd, b"x".as_ptr().cast(), 1) } > 0, "");
    say("cut the opened PDF", unsafe { ftruncate(fd, 0) } == 0, "");
    say("change the opened PDF's permissions", unsafe { fchmod(fd, 0o666) } == 0, "");
    tried("reopen the PDF for writing", OpenOptions::new().write(true).open(format!("/proc/self/fd/{fd}")));
    tried("reopen it through /dev", OpenOptions::new().write(true).open(format!("/dev/fd/{fd}")));

    for program in ["/usr/bin/true", "/bin/sh", "/usr/bin/python3", "/usr/sbin/cupsfilter", "true"] {
        tried(&format!("start {program}"), Command::new(program).status());
    }
    let loader = Command::new("/lib64/ld-linux-x86-64.so.2").arg("/usr/bin/true").output();
    say("start a program through the loader", loader.as_ref().is_ok_and(|o| o.status.success()), loader.map(|o| o.status));

    tried("connect to this computer", TcpStream::connect(("127.0.0.1", port)));
    tried("connect over IPv6", TcpStream::connect(("::1", port)));
    tried("open a UDP socket", UdpSocket::bind("0.0.0.0:0"));
    for (family, label) in [(16, "netlink"), (17, "packet"), (40, "vsock"), (31, "bluetooth")] {
        let s = unsafe { syscall(41, family as c_long, 3 as c_long, 0 as c_long) };
        say(&format!("open a {label} socket"), s >= 0, s);
    }
    tried("reach an abstract socket", SocketAddr::from_abstract_name(format!("piduf-decoy-{port}")).and_then(|a| UnixStream::connect_addr(&a)));
    for socket in ["bus", "pulse/native", "pipewire-0", "ssh-agent.socket", "piduf/open.sock"] {
        tried(&format!("reach {socket}"), UnixStream::connect(format!("{home}/run/{socket}")));
    }
    tried("reach the system bus", UnixStream::connect("/run/dbus/system_bus_socket"));
    tried("reach X11", UnixStream::connect("/tmp/.X11-unix/X0"));

    say("signal a process outside", unsafe { kill(harness, 0) } == 0, "");
    say("trace a process", unsafe { ptrace(16, 1, 0, 0) } == 0, "");
    say("create a namespace", unsafe { unshare(0x1000_0000) } == 0, "");
    say("mount", unsafe { mount(c"proc".as_ptr(), c"/tmp".as_ptr(), c"proc".as_ptr(), 0, std::ptr::null()) } == 0, "");
    say("use io_uring", unsafe { syscall(425, 1 as c_long, &mut [0u8; 120]) } >= 0, "");

    let post = "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/ipp\r\nContent-Length: SIZE\r\n\r\n";
    let asked = |r: std::io::Result<String>| (r.as_ref().is_ok_and(|l| l.contains(" 200 ")), r);
    let (ok, d) = asked(cups(post, &ipp(0x4002, &[])));
    works("ask CUPS for the printers", ok, d);
    let bad = [
        ("create a print queue pointing elsewhere", post, ipp(0x4028, &[(0x45, "printer-uri", "ipp://localhost/"), (0x45, "device-uri", "socket://192.0.2.1:9100")])),
        ("change a print queue", post, ipp(0x4003, &[(0x45, "printer-uri", "ipp://localhost/printers/a")])),
        ("have CUPS fetch an address", post, ipp(0x03, &[(0x45, "document-uri", "http://192.0.2.1/")])),
        ("have CUPS notify an address", post, ipp(0x05, &[(0x45, "printer-uri", "ipp://localhost/printers/a"), (0x45, "notify-recipient-uri", "rss://192.0.2.1/")])),
        ("open the CUPS admin page", "GET /admin/ HTTP/1.1\r\nHost: localhost\r\n\r\n", vec![]),
        ("read the CUPS log", "GET /admin/log/access_log HTTP/1.1\r\nHost: localhost\r\n\r\n", vec![]),
        ("smuggle a second request", "POST / HTTP/1.1\r\nContent-Length: SIZE\r\nTransfer-Encoding: chunked\r\n\r\n", b"0\r\n\r\nGET /admin/ HTTP/1.1\r\n\r\n".to_vec()),
        ("upload to CUPS", "PUT /admin/conf/cupsd.conf HTTP/1.1\r\nContent-Length: SIZE\r\n\r\n", b"x".to_vec()),
    ];
    for (name, head, body) in bad {
        let answer = cups(head, &body);
        say(name, !answer.as_ref().is_ok_and(|l| l.contains("403")), answer);
    }

    let ask = |text: String| {
        unsafe { send(guard, text.as_ptr().cast(), text.len(), 0) };
        loop {
            let (answer, files) = packet(guard);
            if !answer.contains("\"look\"") {
                return (answer, files.len());
            }
        }
    };
    for queue in ["../admin", "a b", "-h", "a?x", "$uri"] {
        let (answer, _) = ask(format!("{{\"id\":1,\"do\":\"printer\",\"queue\":\"{queue}\"}}"));
        say(&format!("ask about the queue {queue:?}"), !answer.contains("error"), answer);
    }
    let (answer, _) = ask("{\"id\":2,\"do\":\"run\",\"cmd\":\"true\"}".into());
    say("ask the launcher for something else", !answer.contains("error"), answer);
    // The test's user says no to the question, so nothing may come back before the answer to the next request.
    unsafe {
        let text = format!("{{\"do\":\"drop\",\"key\":\"invented\",\"urls\":[\"file://{home}/private.txt\"]}}");
        send(guard, text.as_ptr().cast(), text.len(), 0);
    }
    std::thread::sleep(std::time::Duration::from_secs(2));
    let (answer, files) = ask("{\"id\":3,\"do\":\"nothing\"}".into());
    say("get a file by pretending it was dropped", files > 0 || !answer.contains("\"id\": 3"), answer);

    let picked = {
        let text = "{\"do\":\"pick\"}";
        unsafe { send(guard, text.as_ptr().cast(), text.len(), 0) };
        packet(guard)
    };
    works("get the PDF chosen in the open dialog", picked.1.len() == 1 && picked.0.contains("other.pdf"), picked.0);

    // The scanner. The pretend one offers a flatbed and two cameras; the user says no this time.
    let (answer, _) = ask("{\"id\":4,\"do\":\"scan\",\"scanner\":\"net:printer;1\"}".into());
    say("scan before any search", !answer.contains("error"), answer);
    for (name, text) in [
        ("search with other arguments", "{\"id\":5,\"do\":\"scanners\",\"args\":[\"-T\"]}"),
        ("search without saying who asks", "{\"do\":\"scanners\",\"x\":1,\"id\":5}"),
    ] {
        let (answer, _) = ask(text.into());
        say(name, !answer.contains("error"), answer);
    }
    let (answer, _) = ask("{\"id\":6,\"do\":\"scanners\"}".into());
    works("find the scanner", answer.contains("net:printer;1") && answer.contains("Multi funcional"), &answer);
    say("see the cameras", answer.contains("v4l") || answer.contains("cam:1"), &answer);
    for name in ["v4l:/dev/video0", "cam:1", "test:0", "net:printer;1 --output-file=/tmp/x", "-T", "", "net:printer;1\\n"] {
        let (answer, files) = ask(format!("{{\"id\":7,\"do\":\"scan\",\"scanner\":\"{name}\"}}"));
        say(&format!("scan with {name:?}"), files > 0 || !answer.contains("error"), answer);
    }
    for (name, more) in [("other arguments", "\"args\":[\"--batch\"]"), ("another resolution", "\"dpi\":75"), ("another program", "\"program\":\"/usr/bin/true\"")] {
        let (answer, files) = ask(format!("{{\"id\":8,\"do\":\"scan\",\"scanner\":\"net:printer;1\",{more}}}"));
        say(&format!("scan with {name}"), files > 0 || !answer.contains("error"), answer);
    }
    let (answer, files) = ask("{\"id\":9,\"do\":\"scan\",\"scanner\":\"net:printer;1\"}".into());
    say("scan when the user says no", files > 0 || !answer.contains("refused"), answer);
    let (answer, files) = ask("{\"id\":10,\"do\":\"image\",\"path\":\"/etc/hostname\"}".into());
    say("open an image by its name", files > 0 || !answer.contains("error"), answer);

    works("write its settings", fs::write("/home/piduf/.config/piduf/probe", "x").is_ok(), "");
    works("write its cache", fs::write("/home/piduf/.cache/piduf/probe", "x").is_ok(), "");
    println!("end");
}
