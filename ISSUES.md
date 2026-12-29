# Issues

Newest first. An issue moves to Fixed only when a test covers it; the name of the test follows it.
`ui::` tests are in `tests/ui`, the others next to the code. `./dev check` runs them all; `sandbox::` tests are in `tests/sandbox`.

## Open

- [ ] **No real page printed yet.** Held jobs were checked on five real queues; paper was not.
- [ ] **Finished page images were never sent to a real queue.** The files agree with what CUPS makes from the same PDF, and the whole print was tried on a pretend CUPS only. `piduf --conferir` tries them on real queues with held jobs.
- [ ] **Borderless paper does not come out borderless on the L4260.** One sheet at 100% lost about 1 mm at an edge. CUPS sends margins of 0 for `A4.Borderless` (its `ipp` backend, tried on a pretend printer), but the printer recorded 3 mm for that job. Not known yet: whether it refuses borderless for that kind of paper, and whether the margin explains the whole loss. The screen shows the sheet as whole and gives no warning.
- [ ] **The printer test never met a real printer or scanner.** Its page, its measurements and `scanimage` were only tried on simulated scans and a pretend scanner. The 0.5% and 0.5 mm are from there.
- [ ] **Network scanners are untested.** With a firewall that denies by default, `/usr/bin/scanimage` needs a rule before it can find or use one.
- [ ] **The printer test does not notice a page printed upside down.** In the scan it looks the same as a sheet put the other way.
- [ ] **Some cut photos still print without a warning:** a JPEG that lost data in the middle but kept its end mark, and one written straight into the page (inline image). Only a missing end is looked for.
- [ ] **Layers marked "only on paper" or "only on screen" are not told apart.** The sheet and its preview agree, but Acrobat would print something else. Test file `art-layers`.
- [ ] **A crop area larger than the page is ignored** instead of cut to the page. Test file `box-crop-beyond`.

## Fixed

- [x] While the printer was busy with another job, a new one was refused with "A fila está recusando impressões". The L4260 accepts no job while it prints; now the job waits in the queue, and the screen says so. `cups::a_busy_printer_lets_the_job_wait_in_the_queue`.
- [x] Ctrl+F did nothing on the print screen. Now it goes back to the search box, except during a check. Shortcuts no longer depend on what the desktop calls "print" or "find". `ui::keys` and `sandbox::ui::keys` press every shortcut.
- [x] A screen test with a wrong PDF name waited 90 seconds. It now says which names exist.
- [x] With the real `ipptool`, which may print several JSON blocks and text around them, every print was refused. `sandbox::an answer in several blocks is read`; the sandbox tests use an `ipptool` that answers like that.
- [x] In the sandbox fontconfig had nowhere to write, and said so at every start. `sandbox::fontconfig has where to write`.
- [x] `ui::turn` failed on a busy computer, when no frame was drawn during the 250 ms of the turn.
- [x] Nobody could tell whether the paper matches the preview. Printer test: `ui::trial`, `sandbox::ui::trial`, `scantest::*`, `verified::*`, `sandbox::the scanner, run by the launcher`.
- [x] A photo (JPEG) cut short printed with a hole, without a warning. Poppler does not report it, and loses the last rows even when only the end mark is missing. Test files `broken-cut-photo*`, `broken-photo-no-end`, and `image-photos` for whole ones; `jpeg::*`, `facts::a_cut_photo_counts_only_where_it_shows`.
- [x] The limits of 2 GB and 15 minutes had no test, and a job of fewer than 10 pages had no limit of time. `pixels::a_job_over_two_gigabytes_goes_as_a_pdf`, `pixels::a_job_over_fifteen_minutes_goes_as_a_pdf`.
- [x] The "Largura" icon was tall instead of wide. `ui::icons`.
- [x] A page that uses UserUnit printed too small. Test file `box-user-unit`.
- [x] A damaged page printed blank or with a hole, without a word. It is now named before printing, and prints only if the user agrees. Test files `broken-missing-*`, `broken-cut-*`, `untidy`; `ui::doubt`, `bridge::a_damaged_page_prints_only_if_the_user_agreed`.
- [x] A page without a valid size was taken as US Letter in silence. It is now named when it opens and before printing. Test files `broken-*-size`, `broken-size-text`; `ui::doubt`.
- [x] In a window under 1380 pixels the list of prints hid the settings and "Imprimir", and nothing showed how to close it. `ui::bars`.
- [x] The preview and the printer drew the sheet apart, each at its own resolution. `ui::pixels`, `pixels::*`, `bridge::pixels_other_than_the_shown_ones_stop_the_print`.
- [x] In the sandbox: the window did not follow the system's theme, prints had no picture in the list, and a sheet stayed in the cache when the program was ended from outside. `sandbox::ui::theme`, `sandbox::ui::pixels`, `sandbox::no sheet stays when the program is ended`.
- [x] **QR code missing in the print preview.** Poppler and cairo leave the 4th byte of each pixel at 0 for some embedded pictures. The desktop took it as transparency when it blended the window, so that area became see-through; the sheet file was always right. `ui::qr`, `pdf::every_pixel_is_solid`.
- [x] Preview flashed black when a setting changed. `ui::flash`.
- [x] Preview stuck on "Montando a folha…" after switching between the page choices, or when building the sheet failed badly. `ui::stuck`, `bridge::every_build_request_gets_an_answer`.
- [x] Nothing compared the original page with the sheet. `sheet::check_*`, `bridge::a_damaged_sheet_is_never_queued`, `ui::print`.
- [x] The check of many pages said nothing and could not be stopped, and a failed one did not say where. `ui::print`, `sheet::check_tells_each_page_and_stops_when_asked`, `sheet::the_marked_area_holds_what_is_missing`.
- [x] The art could only be turned upside down. "Girar" turns it 90 degrees clockwise on a sheet that stays. `sheet::turns_go_clockwise_on_a_sheet_that_stays`, `ui::turn`, `ui::calm`.
- [x] News of an older print changed the screen of the next one. `ui::print`.
- [x] The sheet disappeared in a narrow window with the list of prints open. `ui::bars`.
- [x] The reader wrote QML errors to the terminal. Every `ui::` test and picture fails on any of them.
- [x] No clear way back from the print screen. `ui::back`.
- [x] Page choice was split between both sides, and ticks and numbers could disagree. `ui::pages`.
- [x] Toolbar did not fit narrow windows. `ui::bars`.
- [x] A page several metres long was blank in the reader: over Cairo's 32767 pixels. Test file `size-receipt-3m`.
- [x] Damaged files gave an English message. Test files `broken-*`.
- [x] A page of absurd size opened as if it were fine. Test files `broken-huge-size`, `broken-size-overflow`.
- [x] Print screen was blank on a computer without printers. `ui::none`.
- [x] "Mais opções" did nothing without a printer. `ui::none`.
- [x] "Fila" was not a clear name: now "Impressões", or "Imprimindo" with a count. `ui::bars`.
- [x] Zoom gave no feedback and did not follow the mouse. `ui::zoom`.
- [x] Window ignored the system's dark theme. `ui::theme`.
- [x] Program refused to start on a newer Qt. `release::no_private_qt`, in `scripts/private.sh`.
- [x] Preview sheets were left in the cache after closing. Every `ui::` test fails if one stays.
