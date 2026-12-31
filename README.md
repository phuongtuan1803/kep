<img src="packaging/icons/256.png" width="96" alt="">

# Kep

Clipboard history for GNOME, written in Rust. Press **Super+V**, see the texts, images and files you copied, pick one, and it is pasted into the window you came from. **Ctrl+V** stays as it is.

"Kep" comes from the Vietnamese *kẹp*, a clip. This is version 0.1.1, a first release with few users so far.

![Kep in light and dark, with an even grid and with one large image](docs/screenshots.png)

## Requirements

GNOME 50 on Wayland. Other versions of GNOME are not supported yet, and Kep says so when it meets one.

## Install

1. Download the `.deb` file from the [latest release](https://github.com/phuongtuan1803/kep/releases/latest) and install it. It is built for Ubuntu 26.04 on x86-64:

   ```bash
   sudo apt install ./kep_0.1.1_amd64.deb
   ```

2. Log out and in once, so that GNOME finds the extension.
3. Open **Kep** and press **Turn on**. It lists every change first, including other uses of Super+V, such as GNOME's notification list (which keeps Super+M).

**Before you uninstall**, open the settings and press **Turn off**. This gives the shortcuts back; a package cannot do that for you.

## Keys

| Key | Action |
| --- | --- |
| Typing | Search both columns. Accents are optional: `hop nhom` finds `Họp nhóm` |
| Arrows, Tab | Move, change column |
| Enter, click | Paste |
| Shift+Enter | Paste as plain text; for a file, its path |
| Space | Large view while held |
| Ctrl+P | Pin |
| Shift+Delete | Delete, with Undo |
| Ctrl+, | Settings |
| Escape | Clear the search, then close |

Programs in the list `terminals` get Ctrl+Shift+V. To add one, use its app id:

```bash
gsettings --schemadir /usr/share/gnome-shell/extensions/kep@kep.github.io/schemas set org.gnome.shell.extensions.kep terminals "['org.gnome.Ptyxis', 'my.Terminal']"
```

## Privacy

- Kep has no network code and sends nothing anywhere.
- The history is **not encrypted**. It is in `~/.local/share/kep`, readable only by your user, which means that any program you run can read it, like your other files.
- Copies that a password manager marks as secret are never saved. **Password tools that do not mark them cannot be recognised.** Pause Kep in the settings before copying from one.
- GNOME normally keeps the clipboard from background programs. Kep's extension opens a door for Kep, and answers only the program that owns Kep's name on the session bus. This stops accidents and sandboxed apps. It does not stop a malicious program that runs outside a sandbox.
- For files, only the paths are saved. This includes files copied in VS Code, which can then be pasted in Files and the other way round.
- Nothing is recorded while the screen is locked.

## Speed

Measured in an isolated GNOME session, see [bench](bench/README.md). With 10,000 items, the history was on screen in under 50 ms in 120 of 120 openings after the first one. The first opening after a start took 40 to 78 ms, or 160 to 190 ms when the graphics driver had nothing cached yet.

## Development

Build the package yourself with `packaging/build-deb.sh`; it lands in `target/`. It needs Rust, `libgtk-4-dev`, `libglib2.0-dev-bin` and `dpkg-dev`.

```bash
cargo test
harness/split.sh 2 harness/test_popup.py
```

The end-to-end tests start their own headless GNOME Shell with a private home, settings and bus. They never touch your desktop. Needed: `libgtk-4-dev`, `python3-gi`, `gnome-shell`, `bubblewrap`.

`crates/kep-core` holds all rules, storage and search, without GTK or GNOME. `crates/kep` is the app. `extension` is the small part that only GNOME Shell can do.

## Licence

[GPL-3.0-or-later](LICENSE). The wallpapers visible in the screenshots and design pictures are not part of the program: they come from the [ubuntu-wallpapers](https://launchpad.net/ubuntu-wallpapers) package (mendhak, manuej, jdituicha and others) under CC-BY-SA-3.0, and so are those pictures. The icon was made with an AI image generator.
