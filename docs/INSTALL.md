# Debian 13 amd64 development build

Use Rust 1.85.1 or compatible, Cargo, build-essential, curl, ca-certificates,
bzip2 and pkg-config. For the menu build also install desktop-file-utils.
From the repository root, with network access for the first two commands,

```sh
./scripts/setup
cargo fetch --locked --target x86_64-unknown-linux-gnu
cargo build --locked --release
target/release/km demo
scripts/package --gui
```

The last command builds an unsigned local package with a menu entry.
Use `scripts/package` without flags for CLI only. Both variants install
the same package name. The packaging stage runs offline, checks the
staged model through the demo and writes an adjacent SHA-256 file.
Checksums detect damage, not publisher identity.

To test without root, use the isolated validation instructions in UI.md.
For a supervised install after reviewing the package, run from `dist/`,

```sh
sha256sum -c kernmantle_0.1.0~alpha1+desktop1_amd64.deb.sha256
sudo apt install ./kernmantle_0.1.0~alpha1+desktop1_amd64.deb
km doctor
km gui
```

Voice input requires pulseaudio-utils and a working local PulseAudio or
PipeWire Pulse service. The optional interface uses Python 3.11+, python3-gi
and gir1.2-gtk-3.0. Optional playerctl and espeak-ng provide media and spoken
feedback. No system service, autostart, desktop extension or first-run
download. Models live under /usr/share/kernmantle/en. Unset KM_MODEL_DIR
to use them. See /usr/share/doc/kernmantle for licenses and attribution.

Close the window and run `sudo apt remove kernmantle` to uninstall.
There are no package-maintained user files or maintainer scripts. User
preferences in the XDG config directory remain under user control.
