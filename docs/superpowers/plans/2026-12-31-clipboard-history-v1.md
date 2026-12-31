# Kep v1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A clipboard history popup for GNOME on Wayland that opens on Super+V in under 50 ms and pastes the picked item.

**Architecture:** A small GNOME extension announces clipboard changes, streams one format into a pipe, places the popup and presses paste. A Rust process holds all rules, storage, search and the GTK4 popup. The core library knows nothing about GTK, GNOME or D-Bus.

**Tech Stack:** Rust 2024, `gtk4` 0.11 (feature `v4_14`), `rusqlite` (bundled), `blake3`, `image` (png, jpeg, webp, gif, bmp), `unicode-normalization`, GJS for GNOME Shell 50, Python 3 + PyGObject for test clients only.

**Spec:** `docs/superpowers/specs/2026-12-31-clipboard-history-design.md`. Working spike to read, not copy wholesale: `~/clipboard-spike` (`ext/extension.js`, `run/session.sh`, `run/target.py`, `run/fd.py`).

## Global Constraints

- GNOME Shell 50, Wayland only. `metadata.json` lists `["50"]` and nothing else.
- `kep-core` depends on no GTK, GNOME or D-Bus crate.
- No network code, no telemetry. No clipboard content in any log or error message.
- Data in `$XDG_DATA_HOME/kep/`: directory 0700, files 0600.
- Limits: 5,000 items, 1 GB total, 50 MB per item. Pinned items never expire.
- Super+V to painted, warm: 95% under 50 ms. First open after login under 100 ms. Search over 10,000 items: 95% under 10 ms. Private memory under 120 MB with 5,000 items.
- No blur or transparency. Motion at most 120 ms, off under reduced motion, none on opening.
- UI strings in English with a Vietnamese translation. Licence GPL-3.0-or-later.
- IDs: app and bus name `io.github.kep.Kep`, extension `kep@kep.github.io`, extension bus name `io.github.kep.Shell`. Kept in one constant per language, because the name may change.
- Every process test runs in the isolated session under `systemd-run --user --scope -p MemoryMax=4G`, never on the real desktop.
- Commits stay local. No remote, no push.

## Review Focus

1. A large copy (40 MB, several seconds to read) followed at once by a small one: both are recorded in order and nothing blocks. Test in Task 6.
2. Decomposed Vietnamese text (NFD, as macOS files produce) must match a composed query. Test in Task 4.
3. The app restarts while the extension keeps running: recording resumes without a new login. Test in Task 6.
4. One 10 MB line of text: the popup still opens in time and shows a shortened row. Test in Task 7.
5. Super+V pressed twice quickly, or during a paste: one popup, closed by the second press, and never two pastes. Test in Task 8.

## Files

| Path | Responsibility |
| --- | --- |
| `crates/kep-core/src/content.rs` | Formats, kinds, preview text |
| `crates/kep-core/src/recorder.rs` | What to read, what to record, repeats, passwords |
| `crates/kep-core/src/store.rs` | SQLite, content files, limits, undo |
| `crates/kep-core/src/search.rs` | Folding and matching |
| `crates/kep-core/src/thumb.rs` | Thumbnails |
| `crates/kep/src/{main,ids,link,service}.rs` | Process, names, D-Bus to the extension, wiring |
| `crates/kep/src/ui/{popup,text_column,image_column,settings,first_run}.rs`, `ui/style.css` | Windows |
| `extension/{metadata.json,extension.js,clipboard.js,window.js,paste.js}`, `extension/schemas/` | GNOME side |
| `harness/{session.sh,client.py,test_*.py}` | Isolated session and end-to-end tests |
| `packaging/`, `po/`, `bench/` | `.deb`, translations, benchmark |

---

### Task 1: Content model

**Files:** Create workspace `Cargo.toml`, `.gitignore`, `LICENSE`, `crates/kep-core/src/{lib,content}.rs`. Tests inline.

**Produces:**
```rust
pub struct Content { pub formats: Vec<(String, Vec<u8>)> }
pub enum Kind { Text, RichText, Link, Code, Color, Image, Files }
impl Content {
    pub fn get(&self, mime: &str) -> Option<&[u8]>;
    pub fn kind(&self) -> Option<Kind>;          // None = nothing worth recording
    pub fn plain_text(&self) -> Option<String>;  // Files -> paths, one per line; Image -> None
    pub fn hash(&self) -> [u8; 32];              // over kind's main format only
    pub fn for_paste(&self) -> Content;          // copied-files "cut" becomes "copy"
}
pub fn wanted_formats(offered: &[String]) -> Vec<String>;
pub const SECRET: &str = "x-kde-passwordManagerHint";
pub const OWN: &str = "application/x-kep-item";
```

- [ ] **Step 1: Write failing tests**
```rust
kind(text "  \n") == None
kind(text "https://docs.gtk.org/x") == Link;  kind(text "see https://a.b now") == Text
kind(text "#0F6E56") == Color;  kind(text "#12") == Text
kind(text "SELECT id FROM clips;") == Code;  kind(text "Họp nhóm lúc 9 giờ") == Text
kind(html + text) == RichText;  kind(html + image/png + text) == RichText   // spreadsheet range
kind(image/png only) == Image;  kind(uri-list + text) == Files
for_paste(x-special/gnome-copied-files "cut\nfile:///a") == "copy\nfile:///a"
plain_text(uri-list "file:///home/a/b%C3%A1o.pdf\r\n") == "/home/a/báo.pdf"
wanted_formats(["image/jpeg","image/png"]) == ["image/png"];  wanted_formats(["image/webp"]) == ["image/webp"]
wanted_formats(["UTF8_STRING"]) == ["UTF8_STRING"]            // stored as text/plain;charset=utf-8
```
- [ ] **Step 2:** `cargo test -p kep-core` fails to compile.
- [ ] **Step 3:** Implement. Code detection: at least two of `; { } () => :: == </ $(` or a line starting with a known command or keyword; when unsure, `Text`.
- [ ] **Step 4:** `cargo test -p kep-core` passes. Commit `feat: content model`.

### Task 2: Recorder

**Files:** Create `crates/kep-core/src/recorder.rs`.

**Consumes:** Task 1. **Produces:**
```rust
pub struct Announcement { pub serial: u64, pub formats: Vec<String>, pub source_app: Option<String> }
pub enum Read { Done(Content), Failed, TooLarge }
pub enum Outcome { Record { content: Content, source_app: Option<String> }, SkippedTooLarge }
impl Recorder {
    pub fn new(paused: bool) -> Self;
    pub fn set_paused(&mut self, paused: bool);
    pub fn announce(&mut self, a: Announcement) -> Vec<String>;            // formats to read, may be empty
    pub fn finish(&mut self, serial: u64, read: Read) -> Vec<Outcome>;     // in announcement order
    pub fn own_write(&mut self, content: &Content);
}
```
The previous content is held as one keyed hash (random key per process) per format. Skipped content is still read, so its repeat can be recognised.

- [ ] **Step 1: Write failing tests**, each as a sequence of `announce` and `finish`:
```
copy A, repeat A                                  -> [A]
secret X, empty, X without marker, copy B         -> [B]
secret X with finish(X) called after finish(repeat of older A) -> nothing recorded for X or A
secret X read Failed, empty, X without marker     -> []
normal A read Failed, empty, A                    -> [A]
paused copy A, resume, repeat A, copy B           -> [B]
own_write(A), repeat A without OWN marker         -> []
html+text A, repeat with only the text of A       -> [A] once
A, B, A                                           -> [A, B, A]
serial 2 finished before serial 1                 -> outcomes in order 1, 2
TooLarge                                          -> [SkippedTooLarge]
```
- [ ] **Step 2:** Tests fail. **Step 3:** Implement. **Step 4:** Tests pass. Commit `feat: recorder rules`.

### Task 3: Store

**Files:** Create `crates/kep-core/src/{store,thumb}.rs`.

**Produces:**
```rust
pub struct Item { pub id: i64, pub kind: Kind, pub preview: String, pub size: u64, pub used_at: i64,
                  pub pinned: bool, pub source_app: Option<String>, pub width: u32, pub height: u32 }
pub struct Limits { pub items: usize, pub total: u64, pub one: u64 }   // Default = 5_000, 1 GB, 50 MB
pub enum Opened { Fine(Store), Recovered { store: Store, moved_to: PathBuf } }
impl Store {
    pub fn open(dir: &Path, limits: Limits) -> Result<Opened>;
    pub fn add(&mut self, c: &Content, source_app: Option<&str>, now: i64) -> Result<i64>;
    pub fn items(&self) -> Result<Vec<Item>>;                 // pinned first, then newest
    pub fn content(&self, id: i64) -> Result<Content>;
    pub fn thumbnail(&self, id: i64) -> Option<PathBuf>;
    pub fn touch(&mut self, id: i64, now: i64) -> Result<()>;
    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> Result<()>;
    pub fn delete(&mut self, id: i64) -> Result<()>;          // hidden until purge
    pub fn undo_delete(&mut self, id: i64) -> Result<()>;
    pub fn purge(&mut self) -> Result<()>;
    pub fn clear(&mut self, keep_pinned: bool) -> Result<()>;
}
pub fn make_thumbnail(bytes: &[u8], max: u32) -> Result<(Vec<u8>, u32, u32)>;  // PNG, original size
```
`preview` is at most 500 characters. Formats over 64 KB go to files named by hash.

- [ ] **Step 1: Write failing tests:** same content twice gives one item, moved to the top; survives reopen; limit of 3 with 1 pinned drops the oldest unpinned; total-size limit; `delete` then `undo_delete` restores, then `purge` leaves no file behind; `clear(true)` keeps pinned; directory mode 0700 and database 0600; a garbage database file gives `Recovered`, with the old file still present; a version 0 fixture migrates; two items sharing one content file survive deletion of either; a 12,000 x 12,000 PNG gives a thumbnail no larger than `max`; a broken PNG is stored without a thumbnail.
- [ ] **Step 2:** Tests fail. **Step 3:** Implement, WAL mode, `secure_delete` on, every change in one transaction.
- [ ] **Step 4:** Tests pass. Commit `feat: store`.

### Task 4: Search

**Files:** Create `crates/kep-core/src/search.rs`, `crates/kep-core/benches/search.rs`.

**Produces:**
```rust
pub struct Index;   // folded text, at most 64 KB per item
impl Index { pub fn insert(&mut self, id: i64, text: &str); pub fn remove(&mut self, id: i64);
             pub fn find(&self, query: &str) -> HashSet<i64>; }
```
Folding: NFD, drop marks, `đ` to `d`, lowercase. Match on the folded text first. If the query has marks, each query word must also match with its marks.

- [ ] **Step 1: Write failing tests:** `hop nhom` finds `Họp nhóm`; `họp` does not find `hợp`; `hop` finds both; `duong` finds `Đường`; a composed query finds decomposed text and the reverse; all words must match, in any order; empty query returns everything; removed items are gone.
- [ ] **Step 2:** Tests fail. **Step 3:** Implement. **Step 4:** Tests pass.
- [ ] **Step 5:** `cargo bench -p kep-core` over 10,000 items of 200 characters and 100 of 64 KB, queries `cargo`, `hop nhom`, `9999`: 95% under 10 ms. Commit `feat: search`.

### Task 5: Extension and isolated session

**Files:** Create `extension/*`, `harness/session.sh`, `harness/client.py`, `harness/test_extension.py`.

**Produces** (D-Bus, path `/io/github/kep/Shell`, interface `io.github.kep.Shell1`):
```
signal ClipboardChanged(t serial, as formats, s source_app)   # empty formats when the clipboard has no owner
signal ShowRequested(x monotonic_us)
Read(t serial, s format, h fd)      # errors: Stale, NoFormat
WindowReady(s title)                # next window with this title is placed near the pointer
Paste() -> s result                 # pasted | no-window | no-focus | keys-held   (body in Task 8)
property Version (u) = 1
```
Methods answer only the connection that owns `io.github.kep.Kep`; others get `AccessDenied`. A test-only control interface (`Keys`, `Focus`, `Shot`, `Timings`) loads only when `KEP_TEST=1`.

- [ ] **Step 1:** Port the session script. It creates its own HOME, runtime directory, bus and settings under `target/session/$TAG`, and hides `/dev/dri` when `KEP_CPU=1`.
- [ ] **Step 2: Write failing tests:** text copy signals its formats; `Read` streams 40 MB with an equal hash while `Focus` answers within 100 ms throughout; an old serial gives `Stale`; a caller without the bus name gives `AccessDenied`; Super+V emits `ShowRequested`; a window named by `WindowReady` is inside the work area at its first frame with the pointer in each screen corner; disabling and enabling the extension leaves no duplicate signals.
- [ ] **Step 3:** `python3 harness/test_extension.py` fails. **Step 4:** Implement. **Step 5:** Tests pass. Commit `feat: extension`.

### Task 6: Recording service

**Files:** Create `crates/kep/src/{main,ids,link,service}.rs`, `harness/test_recording.py`.

**Before starting:** the owner runs `sudo apt install libgtk-4-dev`.

**Consumes:** Tasks 1 to 5. **Produces:**
```rust
pub trait ShellLink { fn read(&self, serial: u64, format: &str, max: u64, done: Box<dyn FnOnce(Read)>);
                      fn window_ready(&self, title: &str); fn paste(&self, done: Box<dyn FnOnce(PasteResult)>); }
pub enum Health { Ok, Paused, ExtensionMissing, ExtensionOff, WrongVersion { app: u32, ext: u32 }, DiskFull }
pub struct Service;  // owns Recorder, Store on a worker thread, Index
impl Service { pub fn snapshot(&self) -> Rc<Vec<Item>>; pub fn on_change(&self, f: impl Fn() + 'static); pub fn health(&self) -> Health; }
```
`kep --service` runs without a window. `kep --dump` prints ids and kinds, never content, and works only with `KEP_TEST=1`.

- [ ] **Step 1: Write failing tests:** text, image, HTML and files are stored; the password cases `secret then copy` and `secret then source exits`, each 3 times, store nothing of the secret in the data directory (search all files for its bytes); the same for an image, a deleted item and a copy made while paused; 40 MB followed at once by a short text stores both in order; killing and restarting the app resumes recording; a missing extension gives `ExtensionMissing`; a full disk (small tmpfs) gives `DiskFull` and old items still open; 60 idle seconds use under 0.05 s of CPU.
- [ ] **Step 2:** Tests fail. **Step 3:** Implement. Reading stops at `max` and returns `TooLarge`. **Step 4:** Tests pass. Commit `feat: recording service`.

### Task 7: Popup

**Files:** Create `crates/kep/src/ui/{popup,text_column,image_column}.rs`, `ui/style.css`, `harness/test_popup.py`.

**Consumes:** `Service`, `Index`, `ShellLink::window_ready`. **Produces:**
```rust
pub enum ColorMode { Light, Dark, System }   pub enum ImageLayout { Grid, Large }
impl Popup { pub fn new(app: &gtk::Application, service: Rc<Service>) -> Rc<Self>;
             pub fn toggle(&self, requested_us: i64);
             pub fn set_look(&self, color: ColorMode, images: ImageLayout);
             pub fn connect_pick(&self, f: impl Fn(i64, bool) + 'static); }   // item, plain text
```

- [ ] **Step 1: Write failing tests** driving real keys: every row of the spec's key table; the newest item is selected and fully visible after a new copy (the spike's scroll fault); `hop nhom` filters both columns; the other column widens when one is empty; Escape clears, then closes; losing focus closes; pin and undo work; a 10 MB single line opens in time and shows a shortened row; empty history and no result show their sentence; an item skipped for size is mentioned once; a copied file that no longer exists is marked missing; reduced motion removes all motion; with no extension the popup, opened from the app icon, still searches and copies.
- [ ] **Step 2:** Tests fail. **Step 3:** Implement both columns as recycling list views. Text wraps to 2 lines. Ages refresh only while open. The window is mapped once, invisible, at start so the first open is warm.
- [ ] **Step 4:** Tests pass.
- [ ] **Step 5:** Take screenshots of Light and Dark with Grid and Large, at 100% and 150% scale, with real sample content. Compare with the two mockups, fix visible differences, and show the owner before moving on.
- [ ] **Step 6:** 3 runs of 50 opens with 10,000 items on the GPU: 95% under 50 ms, first open under 100 ms. Commit `feat: popup`.

### Task 8: Paste

**Files:** Create `extension/paste.js`; modify `crates/kep/src/{service,link}.rs`; create `harness/test_paste.py`.

- [ ] **Step 1: Write failing tests:** Enter pastes text with HTML offered to the target; Shift+Enter **with Shift held for 400 ms** pastes plain text and the target sees Ctrl+V, not Ctrl+Shift+V; an image pastes; a file pastes as `copy`, and with Shift+Enter as its path; a window whose app id is in the terminal list receives Ctrl+Shift+V; a closed target gives `no-window`, presses nothing and shows the notification; keys held over 1 s give `keys-held`; Super+V twice within 50 ms ends closed; Enter twice pastes once; the pasted item is now on top and is not recorded again.
- [ ] **Step 2:** Tests fail. **Step 3:** Implement. The app sets the clipboard with all formats plus `OWN`, calls `Recorder::own_write`, hides, then calls `Paste`. The extension waits for real focus (300 ms limit) and for modifiers to be released (1 s limit). The terminal list is a setting; defaults: GNOME Terminal, Ptyxis, Console, kitty, Alacritty, Ghostty, WezTerm, foot, Konsole, xterm.
- [ ] **Step 4:** Tests pass. Commit `feat: paste`.

### Task 9: Settings, first run, languages

**Files:** Create `crates/kep/src/ui/{settings,first_run}.rs`, `extension/schemas/*.gschema.xml`, `po/vi.po`, `harness/test_setup.py`.

- [ ] **Step 1: Write failing tests:** first run lists the notification list and a custom CopyQ shortcut when both use Super+V, and changes nothing until confirmed; Turn on enables the extension, the login start and the shortcut; Turn off restores the exact earlier shortcuts; locking the screen does not count as turning off; pausing shows in the popup; each `Health` value shows its own message and remedy; Clear asks first and keeps pinned items by default; colour follows a system change without moving items; an app id added to the terminal list is used by the next paste; the interface is Vietnamese under `LANG=vi_VN.UTF-8`.
- [ ] **Step 2:** Tests fail. **Step 3:** Implement. **Step 4:** Tests pass. Commit `feat: settings and first run`.

### Task 10: Package, benchmark, real desktop

**Files:** Create `packaging/build-deb.sh`, `packaging/kep.service`, `bench/{run.sh,README.md}`, `README.md`.

- [ ] **Step 1:** Build the `.deb`. `dpkg-deb -c` lists the binary, extension, schema, service, desktop file, icon and translation, and nothing under a home directory.
- [ ] **Step 2:** Run every harness test against the unpacked package, not the build tree.
- [ ] **Step 3:** Benchmark Kep and CopyQ in the same isolated session: shortcut to painted, search, idle CPU, memory. CopyQ uses its own temporary config, never the owner's. Publish the numbers as measured.
- [ ] **Step 4:** README: what it does, install, the log-out step, privacy limits exactly as in spec section 9, turning off before uninstalling.
- [ ] **Step 5:** Ask the owner before installing on the real desktop. Then go through the manual list in spec section 11 and record each result as pass, fail or not tested. Commit `release: 0.1.0`, local only.
