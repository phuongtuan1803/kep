# Clipboard history for GNOME: design

Status: approved by the owner on 2026-12-31. Working name in this document: **Kep** (from Vietnamese "kẹp", a clip). The name is not decided and its availability is not checked.

Marks: **[owner]** decided by the owner. **[proposed]** our call, open to change during review.

## 1. Intent

Windows has Win+V: press it, see everything you copied, pick one, it is pasted. GNOME on Wayland has nothing as quick and good looking built in. Kep fills that gap as an open-source app written in Rust **[owner]**.

It must beat existing tools on three things **[owner]**: speed, good looks, and showing content visually.

## 2. Goals, non-goals, anti-goals

**Goals for version 1**
- Super+V opens the history. Ctrl+V keeps pasting immediately, untouched **[owner]**.
- Text, rich text, images and copied files are recorded, and survive a restart.
- Picking an item pastes it into the window the user came from, as the original or as plain text.
- GNOME on Wayland only **[owner]**.

**Non-goals for version 1**
- KDE, Sway, Hyprland, X11 sessions. The structure allows them later (section 5).
- Sync between machines, emoji or GIF picker, AI features.
- Snippets, text transforms, OCR, QR reading, merging items, a command line, a plugin system.
- Encrypted history (section 9 states what this means).

**Anti-goals** (failure even if it works)
- Opening feels slower than Win+V, or the pointer stutters while the popup opens.
- A copied password from a password manager shows up in the history.
- Paste lands in the wrong window, or an item is pasted twice.
- Recording stops without the user being told.

## 3. What the user sees

### Popup
Two columns **[owner]**: text on the left, images and files on the right. Search on top, key hints and item count at the bottom. Reference pictures: `mockups/f1-light-grid.png` and `mockups/f2-dark-large.png`.

| Column | Content |
| --- | --- |
| Left | Plain text, rich text, links, code (monospace), colours (with a swatch) |
| Right | Images as thumbnails, copied files as name and size |

Two independent settings **[proposed]**, so an automatic light/dark change never moves items:

| Setting | Values | Default |
| --- | --- | --- |
| Colour | Light (F1), Dark (F2), Follow system | Follow system |
| Image column | Even grid (F1), Large selected image (F2) | Even grid |

Behaviour **[proposed]**:
- Opens near the pointer, fully inside the monitor's work area, already in its final place on the first frame.
- The top item is always what is on the clipboard now, and it is selected and visible when the popup opens, in whichever column it lives. Pasting an older item therefore makes it the top item. Super+V then Enter repeats the last copy or paste.
- Pinned items come first in their column. Every item shows its age.
- Closes on Escape, on losing focus, on a second Super+V, and after a paste.
- Motion is at most 120 ms, never delays input, and is off when the system asks for reduced motion. Opening has no animation.
- No blur or transparency effects.
- Empty history and "no results" each show one plain sentence.

### Keys

| Key | Action |
| --- | --- |
| Typing | Filters both columns at once |
| Up, Down | Move in the column (by row in the image grid) |
| Left, Right | Search empty: change column, or move inside the image grid. Search not empty: move the text caret |
| Tab | Change column, always |
| Enter, or click | Paste the original |
| Shift+Enter | Paste as plain text |
| Space | Search empty: large preview while held. Search not empty: types a space |
| Ctrl+P | Pin or unpin |
| Shift+Delete | Delete the item, with a short Undo |
| Escape | Clear the search; if already empty, close |

Shift+Enter on a file pastes its path. On an image it does the same as Enter, because there is no text.

An input method that is still composing (IBus, Vietnamese typing) keeps Enter, Space and arrows until it commits.

### Search **[proposed]**
Case-insensitive and accent-insensitive: `hop nhom` finds `Họp nhóm`. Accents typed by the user narrow the match. `đ` matches `d`. Images match on file name when known, source app and date. A column with no result gives its width to the other.

### Settings window
Colour, image column, shortcut, limits, pause recording, clear history (asks first, keeps pinned items unless chosen), turn Kep off. The popup shows a visible "Paused" state.

Interface languages: English (default) and Vietnamese **[proposed]**.

## 4. Recording rules **[proposed]**

- **Formats:** for one copy, keep every useful format together: `text/plain;charset=utf-8`, `text/html`, `image/png` (or the first supported image type), `text/uri-list`, and the GNOME copied-files format. Pasting the original offers all of them again.
- **Choosing the kind:** files, then image, then text. A copy with both an image and text (a spreadsheet range) counts as text and keeps the image format.
- **Duplicates:** copying something that is already in the history moves that item to the top.
- **Repeats from GNOME:** Mutter announces the previous content again around the next copy and when the source app closes, and it drops marker formats while doing so. In the spike this put a skipped password into the history. So:
  - Content equal to the immediately previous clipboard content, in any format they share, is ignored: no new item and no change of age. This also holds when the previous content was skipped, deleted, cleared, or copied while paused.
  - Announcements are handled strictly in the order they arrive. Handling them as reads finish let the password through again.
  - The comparison value is kept in RAM only, as a keyed hash. Skipped content is never written to disk or logs.
  - If the previous content was skipped and could not be read, the next announcement that follows an "empty clipboard" announcement is ignored too. If it was normal content that could not be read, that next announcement is recorded, so copies from short-lived programs are not lost.
- **Own writes:** content placed by Kep carries a private marker format and is not recorded as new.
- **Never recorded:** anything marked `x-kde-passwordManagerHint`. Empty or whitespace-only text. Primary selection (middle-click). Password tools that do not set this marker cannot be recognised; the README says so, and pausing covers that case.
- **Limits:** 5,000 items and 1 GB in total, oldest removed first; one item at most 50 MB. Pinned items do not expire. An item over the limit is skipped, and the popup says so once.
- **Files:** only the paths are stored, not the file contents. A stored "cut" is always offered again as "copy", so pasting from history never moves the user's files. A file that no longer exists is shown as missing.
- **Locked screen:** GNOME turns extensions off, so nothing is recorded.

## 5. Structure

```
 GNOME Shell                               Kep process (Rust)
+---------------------------+   D-Bus    +--------------------------------------+
| Extension (small, JS)     | <--------> | shell link  ->  core  <-  popup (GTK4)|
| - says "clipboard changed"|  + file    |                 | store, search,     |
| - copies one format to fd | descriptor |                 | thumbnails, rules  |
| - Super+V, window place   |            +--------------------------------------+
| - refocus and press paste |                          |
+---------------------------+                 SQLite + files on disk
```

| Part | Job | May depend on |
| --- | --- | --- |
| `core` (library) | Records, rules, search, thumbnails, storage | No GTK, no GNOME, no D-Bus |
| `shell link` | One interface: clipboard changed, read a format, show request, paste | D-Bus |
| `popup` | The window and settings | GTK4, `core` |
| Extension | Only what GNOME allows nobody else to do | GNOME Shell |

All rules live in Rust. The extension decides nothing about content, so it stays short enough to read in one sitting. Another desktop later means another `shell link`; `core` and `popup` stay.

### Extension interface
- Signal `ClipboardChanged(serial, formats, source app)`. No content in it.
- `Read(serial, format, file descriptor)`: streams one format into the app's pipe. Fails if the serial is old. Content never becomes a JavaScript object, so a large image does not load the desktop process.
- Signal `ShowRequested(time)` when Super+V is pressed.
- `Paste(method)`: see below.
- `Version`: a mismatch between app and extension is reported to the user, not guessed around.

### Copy
Signal arrives; the app checks for the password marker and format rules; reads the formats it wants; hashes; stores; makes the thumbnail in a worker thread. The popup's data is ready before anyone opens it.

### Paste
1. The app, still focused, takes the clipboard with all formats of the item (or plain text only).
2. The popup hides and the app calls `Paste`.
3. The extension activates the window that was focused before Super+V and **waits until it really has focus** and **until the user has released Shift, Ctrl, Alt and Super**. Without this, Shift+Enter would turn the paste into Ctrl+Shift+V.
4. It presses Ctrl+V, or Ctrl+Shift+V for terminals. Terminals are recognised from a list of app ids that the user can extend.
5. If focus does not arrive within 300 ms, the window is gone, or keys stay held for 1 s, nothing is pressed. The item is on the clipboard and a notification says to press Ctrl+V.

### Popup process
One process starts at login and stays. The window is built ahead of time, because the first open in the spike took up to 431 ms.

## 6. Storage

- SQLite in `$XDG_DATA_HOME/kep/`, directory mode 0700, files 0600. Image and other large content as separate files named by hash; thumbnails beside them.
- Deleting an item removes its row, content file and thumbnail. Undo delays the removal by a few seconds.
- Schema carries a version number and migrates forward. A database that cannot be opened is moved aside, never deleted, and the user is told.
- Disk full: recording stops with a visible message; the existing history stays usable.

## 7. Speed targets

Measured in the spike on the owner's machine (GTX 1650, isolated GNOME 50.1 session, 60 Hz virtual monitor, 10,000 text items).

| | Spike | Version 1 must reach |
| --- | --- | --- |
| Super+V to painted, warm | median 35-37 ms, 146 of 147 under 50 ms | 95% under 50 ms |
| First open after login | 35-426 ms | under 100 ms |
| Search over 10,000 items | 3-17 ms | 95% under 10 ms |
| Idle CPU | 0-2 ticks in 3 s | no periodic wake-ups |
| Private memory | about 88 MB | under 120 MB with 5,000 items |

The popup never decodes a full image to open. The benchmark ships in the repository with a comparison against CopyQ on the same machine, and results are published as measured, including any that Kep loses.

## 8. Install and first run

1. Install a `.deb` that holds the app and the extension. AUR and RPM come after version 1.
2. Log out and in once, so GNOME finds the extension.
3. Open Kep and press **Turn on**. It enables the extension, starts Kep at login, and gives Super+V to Kep.

GNOME uses Super+V for the notification list, and the user may have bound it to another tool such as CopyQ. First run finds every existing use, names it, and asks before changing it; Super+M still opens the notification list. **Turn Kep off** in settings gives the shortcut back. The settings text asks the user to do this before uninstalling, since a package cannot safely edit each user's settings.

If the extension is missing, off, or does not support the running GNOME version, the app says exactly that and what to do. The old history stays searchable and items can still be copied by hand.

Supported: GNOME 50. Another version is listed only after the test run passes on it.

## 9. Privacy and security

- No network code at all, no telemetry.
- History is **not encrypted** in version 1. Any program running as the user can read it, as it can read the user's other files. The README says this plainly.
- GNOME normally keeps the clipboard from background apps, and the extension opens a door to it. The extension therefore answers only the connection that owns Kep's bus name. This stops accidents and sandboxed apps; it does not stop a malicious unsandboxed program, and the README says so.
- Logs never contain clipboard content.

## 10. Approaches considered

| | Rust + GTK4 + small extension | Rust + Slint or iced | Popup drawn inside the extension |
| --- | --- | --- | --- |
| For | Proven in the spike; native text input and IBus; light and dark | Freer drawing, possibly less memory | Possibly the fastest to appear |
| Against | More memory | Input methods and accessibility are a risk | JavaScript, can freeze the desktop, breaks with GNOME versions |

**Picked: the first.** The owner approved the spike with it, and the spike met the speed target. Running without an extension was also dropped: GNOME on Wayland gives normal apps no background clipboard access, no paste into other windows and no window placement.

## 11. Checks

- `core`: unit tests for rules, duplicates, limits, migration, Vietnamese search.
- Isolated headless GNOME session (built in the spike): copy, password skip followed by another copy and by closing the source app, delete or pause followed by another copy, paste of each kind, focus and held-key cases, latency. Runs in CI without a GPU, where latency is reported but does not fail the build.
- By hand before release, on a real desktop: GNOME's own Print Screen, Firefox, Chrome, VS Code, LibreOffice, Files, GNOME's terminal, one XWayland app; IBus Vietnamese typing; two monitors; fractional scaling; screen lock; reboot.

## 12. Risks, checked first when building

Tried in the spike after approval, all three work:

1. Streaming through a file descriptor: 40 MB arrived intact and the desktop process never paused longer than 28 ms. (The 4.8 s measured first was a pipe the spike left open, not the transfer.)
2. The app taking the clipboard before its window hides: text, HTML and the private marker all reached the target window.
3. Placing the popup before its first frame: 50 of 50 in the right place. It did not make opening faster (median still 35.6 ms); the gain is no visible jump.

Still open:

4. Pasting into browsers, Electron, terminals and XWayland apps. The spike tried one GTK window only. Fallback for an app that fails: leave the item on the clipboard and say so.
5. Each new GNOME version, about every six months, can break the extension. Section 8 says how the user is told.

The password rule in section 4 is proven in the spike for text: 6 of 6 runs, covering another copy and closing the source app. Images, deleted items and pausing are not tried yet.

## 13. Project

- Its own public repository, separate from PHIM. English README and docs.
- Licence: GPL-3.0-or-later for app and extension **[proposed]**.
- Creating the public repository and publishing anything waits for the owner's explicit go-ahead.
- The spike is thrown away. Its test session script and its measurements are reused.

**Left to the builder:** crate choices, D-Bus names, exact CSS values within the two mockups, thumbnail sizes, how the window is kept warm, internal module layout.
