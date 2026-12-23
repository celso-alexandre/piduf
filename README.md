# Piduf

A PDF reader for Linux that prints what it shows.

Most readers hand a page to CUPS and let the queue or the printer rotate and scale it. Piduf builds the final sheet itself, previews that same file, and prints it with scaling off.

Before a page prints it:

1. asks the queue and the printer whether anything is wrong;
2. runs the sheet through CUPS' own page filter and compares the result with the preview;
3. queues the job on hold, reads back the recorded settings, and releases it only if they match.

It never scales or crops without asking. The print queue is built in, with cancel, pause and resume.

## Build

Needs Rust (see `.tool-versions`), Qt 6 with QML development files, CUPS and cairo development files, and the Poppler GLib library.

```sh
cargo build --release
./install.sh             # current user; add --default to make it the PDF reader
./check.sh               # tests, plus a picture of each screen in target/shots
piduf --conferir         # tries every queue with held jobs, prints nothing
```

The interface is in Brazilian Portuguese.
