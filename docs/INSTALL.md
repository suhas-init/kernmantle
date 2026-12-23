# Install Kernmantle

Target platform is **Debian 13 (trixie), amd64**. Both package variants include
the English model and speech runtime. Choose the desktop build for GTK,
the application menu and the CLI. The smaller CLI build uses the same
package name. Install one variant at a time.

## Install a local package

Download the [desktop installer](https://github.com/suhas-init/kernmantle/raw/refs/heads/artifacts/beta-0.2.0-1/kernmantle_0.2.0~beta.1%2Bdesktop1_amd64.deb)
and open a terminal in the download folder. You can also [browse both files](https://github.com/suhas-init/kernmantle/tree/artifacts/beta-0.2.0-1)
and select **Download raw file**. The commands below check the desktop build
against its expected SHA-256 before installing. Stop if the check fails.
The package is unsigned. A checksum detects corruption but cannot establish
the publisher's identity.

```sh
file=kernmantle_0.2.0~beta.1+desktop1_amd64.deb
printf '%s  %s\n' 'a646efb0ef9aa8573af65007a2e35c8f0d475dc59a2119b78eab3a146a139def' "$file" | sha256sum -c - && sudo apt install "./$file"
km demo
km doctor
km gui
```

For a CLI-only build, follow the [source instructions](#build-from-source)
and run `./scripts/package`. Use the checksum generated alongside that package
instead of the desktop digest above.

No service, autostart entry or privileged installation script runs on
Kernmantle's behalf. Run the program as your desktop user.

## Build from source

Install Rust and Cargo (tested with 1.85.1, minimum 1.85) using
[rustup](https://rustup.rs/) or the distribution. Set up the native tools
and download the build inputs once.

```sh
sudo apt install git build-essential pkg-config curl ca-certificates bzip2 python3 pulseaudio-utils
git clone https://github.com/suhas-init/kernmantle.git
cd kernmantle
./scripts/setup
cargo fetch --locked --target x86_64-unknown-linux-gnu
cargo build --locked --release --offline
./target/release/km demo
export PATH="$PWD/target/release:$PATH"
```

Setup verifies SHA-256 pins before extracting the speech libraries and
model. Keep `.cache/` and `models/` for subsequent offline builds.
The executable checks the model at startup. From a checkout it uses
`models/en-20230626`. An explicit `KM_MODEL_DIR` overrides the default.
If a check fails, verify your checkout and rerun setup with a fresh cache.

To build a Debian package from that checkout, run either command below.
Use the files under `dist/` with the installation steps above.

```sh
sudo apt install dpkg-dev desktop-file-utils
./scripts/package
./scripts/package --gui
```

## Optional integrations

| Integration | What to install or enable |
| --- | --- |
| [GTK desktop](UI.md) from source | python3-gi, gir1.2-gtk-3.0, librsvg2-common |
| Microphone and volume | A running local PulseAudio or PipeWire Pulse session. Check the default source with `pactl get-default-source` |
| Media and speech output | playerctl for MPRIS players, espeak-ng for local readback |
| [Writing](DICTATION.md) | mousepad, at-spi2-core, GTK accessibility, X11 with EWMH and XRes 1.2 |
| [Firefox](BROWSER_APPS.md#firefox-setup) | Native firefox-esr 128+, registration and temporary extension. GTK bindings for reviewed transfers |

With the package installed, run `km-firefox` **without sudo**. Load the
printed manifest in Firefox under `about:debugging#/runtime/this-firefox`
using **Load Temporary Add-on**. Registration is per user and survives a
browser restart. The extension itself lasts until Firefox exits.

## Troubleshooting and removal

- `km doctor` checks the model and microphone environment. Use
  `km doctor --desktop` for desktop capabilities or `km doctor --json` for
  their machine-readable form. A headless setup can still run `km demo`.
- If the microphone is busy, close other Kernmantle listeners. Try
  `km listen --once` in a quiet room and wait for the listening prompt.
- If you change the location of the registered binary, remove the old
  registration first. Reload the extension after an upgrade.
- To uninstall, stop Kernmantle, remove the temporary add-on and run
  `km-firefox --remove` if registered. Then run `sudo apt remove kernmantle`.
  Review user preferences under `${XDG_CONFIG_HOME:-$HOME/.config}/kernmantle`
  separately. Package removal leaves user files alone.
