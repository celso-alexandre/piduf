# Piduf

A PDF reader for Linux that prints what it shows.

> [!WARNING]
> **Early software.** It was checked on real print queues, but hardly on paper yet. Try a cheap sheet before the good paper.

It needs x86-64, Wayland and CUPS, and has only been used on Fedora 45 with KDE.

Most readers hand a page to CUPS and let the queue or the printer rotate and scale it. Piduf builds the final sheet itself, previews that same file, and prints it with scaling off.

Before a page prints it:

1. asks the queue and the printer whether anything is wrong;
2. compares every page of the sheet with the original PDF, and stops at a damaged page, a photo cut short or a page without a size until the user has read the warning and agreed;
3. draws the sheet at the printer's resolution, in the format its queue passes on untouched (URF or PWG), reads the file back, and compares it pixel by pixel with what the preview showed;
4. queues the job on hold, reads back the recorded settings, format and size, and releases it only if they match.

At rest the preview is drawn from those same pixels. A queue that does not take them, or a job over 2 GB or 15 minutes of drawing, gets the PDF as before: it goes through CUPS' own page filter and the result is compared with the preview. The reason is written to the terminal or the journal.

A job is left to CUPS as soon as it is clear that it would pass one of those limits.

It never scales or crops without asking. The print queue is built in, with cancel, pause and resume.

## Printer test

No program can see what comes out of the printer, so Piduf offers a test: "Testar", under the paper choice. It prints a page of marks the same way as any job, the person puts it on a scanner, and Piduf measures the scan.

- **What it says.** Size, position and edges, measured to about 0.5% and 0.5 mm. It accepts up to 1% and 1.5 mm, because the scanner and the paper feed stray too. The numbers come from simulated scans (`src/scantest.rs`).
- **When it does not know.** A scan it cannot read is never a pass. Position needs the paper's edge on all four sides; an A4 sheet hides one on an A4 glass, so the result is "Conferida, menos a posição" until a second scan shows the other end. When the drawing lies across the glass, Piduf asks how the sheet lies, because the scan alone cannot tell. A page printed upside down looks like a sheet put the other way, and is not noticed.
- **What a result covers.** One queue, device, driver, paper, border, quality and paper type, and the way the page went (page images or PDF). Any change shows as "Mudou desde o teste" or "Nunca testada". Only the last page printed counts. Results are in `~/.config/piduf/printer-tests.json`, with no address in it.
- **Paper.** From 88 x 125 mm to A4 or Letter, fed standing.
- **Scanner.** Through SANE's `scanimage` (package sane-backends, optional), or an image from any other program: PDF, PNG or JPEG that says its resolution. A network scanner needs the firewall to let `/usr/bin/scanimage` reach it.

## Install

Fedora 45, x86-64. The packages and the repository are signed; dnf checks both.

```sh
sudo dnf config-manager addrepo --from-repofile=https://celso-alexandre.github.io/piduf/rpm/piduf.repo
sudo dnf install piduf          # shows the key's fingerprint and asks
sudo dnf upgrade piduf          # update; a plain dnf upgrade does it too
sudo dnf downgrade piduf-0.1.0  # any older version is still there
sudo dnf remove piduf && sudo rm /etc/yum.repos.d/piduf.repo
```

It is offered for PDF files, but does not make itself the default reader: `gio mime application/pdf piduf.desktop` does.

A copy installed for one user by `./install.sh` hides the package, in the terminal and in the menu, and gets no updates. Close Piduf and remove it; settings and printer tests stay:

```sh
rm -f ~/.local/bin/piduf ~/.local/share/applications/piduf.desktop ~/.local/share/icons/hicolor/scalable/apps/piduf.svg
rm -rf ~/.local/lib/piduf
update-desktop-database ~/.local/share/applications; hash -r
```

## Build

Needs podman, Rust (see `.tool-versions`), cargo-deny, qpdf-libs, and Qt 6, CUPS and cairo with their development files.
The tests also need Python 3 with PyGObject, `dbus-run-session` and Qt Quick Test. The screen tests print to a pretend CUPS (`tests/ui/cups.py`) and touch no real queue.

```sh
./dev                    # lists every command
./dev screen print many  # one screen test, with one of the PDFs of tests/ui/make.py
./dev shot sample test-ok # a picture of one screen, in target/shots
./dev test               # what your changes can affect, side by side; a failed test is told at once
./dev test ui::turn      # only these; --list shows every name
./dev check              # scan, all tests, a picture of each screen, attempts to escape from the sandbox
./dev release            # the same, then the program in .dev/release
./install.sh             # installs that release for the current user; --default makes it the PDF reader
./dev rpm                # the RPM, in target/rpm
piduf --conferir         # tries every queue with held jobs, prints nothing
```

A tag `v` + the version of `Cargo.toml` makes GitHub test, build, sign and publish the RPM (`.github/workflows/release.yml`). It refuses without the secrets `RPM_GPG_PRIVATE_KEY` (armored, without a passphrase) and `RPM_GPG_KEY_ID` (the full fingerprint). Older versions come from the GitHub releases, so do not delete those.

Crate code never runs on the host: `./dev` uses throwaway containers without network, home folder or git history, where only `target/` can be written. Do not run `cargo` here directly, and turn off build scripts and proc macros in your editor's rust-analyzer, which would run them on the host.

`scripts/check.py` runs the tests, on the release build that ships. What passed is kept in `.dev/passed`, out of reach of the container, and counts for `./dev check` and `./dev release` only with exactly the same source files and installed programs. The scan always runs.

## Sandbox

`launcher/piduf` is what people start. From `/usr/bin` it only ever starts the package's `/usr/libexec/piduf/piduf`. It is one Python file that uses only the standard library, and it runs the program inside bubblewrap:

- no home folder, network, D-Bus or other processes, and no other program to start;
- each PDF arrives as a file already open, read-only; only `~/.config/piduf` and `~/.cache/piduf` can be written;
- CUPS is reached through a filter that lets printing through and refuses, for example, new queues;
- the launcher runs `scanimage` for the printer test: always with the same arguments, only on a scanner it has just found itself (never a camera), and only after a yes in a dialog of its own. The image goes in as a read-only file in memory of at most 120 MB, is parsed inside the sandbox, and never touches the disk;
- the launcher itself shows the open dialog, asks the printer for its state, follows the desktop's theme and wish for less motion, and runs CUPS' filters, in a second sandbox;
- on KDE the window is marked as sandboxed, so the desktop refuses it screen capture and clipboard spying.

`./dev sandbox` proves it with decoys, and runs the main screen tests in there. An open Piduf can still see every PDF open in it, the sheets in its cache and the names of the scanners, and print.

## Security scan

`./dev scan` covers RustSec advisories, yanked and too recent crates, licences, checksums, build scripts nobody read, pending Fedora security updates, and secrets or personal data in the source. A check that cannot run, or whose data is more than 7 days old, fails. `./dev release` and `install.sh` refuse to go on without it, and `./dev gate-test` proves that.

`./dev update` downloads the data and `./dev add NAME@VERSION` adds or updates a crate. Both need `/usr/bin/pasta` (or `pasta.avx2`) to reach `index.crates.io`, `static.crates.io` and `github.com` on 443/tcp, and DNS. Fedora's data comes with `dnf makecache`.

## Test files

`tests/corpus/pdf` holds small PDFs of many kinds, all written by `tests/corpus/generate.py`; `index.json` says what each covers and where its marks must appear. `./dev test corpus` opens each one, builds the sheets, and compares them with the marks, with the original, with CUPS' page filter and with Ghostscript and `pdftoppm`, which it needs installed. Good files must raise no warning, and damaged ones must. Every file goes through every scale and turn. Set `PIDUF_ONLY=turn` in `./dev shell` to pick files by name.

Bugs that are still open are listed in `KNOWN`, in `src/corpus.rs`; the test fails when one of them is gone.

The interface is in Brazilian Portuguese.

## License

GPL-3.0-only, see [LICENSE](LICENSE). It draws pages with [Poppler](https://poppler.freedesktop.org), which is GPL too.
