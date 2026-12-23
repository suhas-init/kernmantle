# Kernmantle for Debian 13

This branch contains a private, unsigned desktop test build for amd64.
It includes the CLI, GTK application, Firefox bridge and offline English
speech model. See the [source and installation guide](https://github.com/suhas-init/kernmantle/blob/3527d7243870f959759a52cbb854f48edfb76a31/docs/INSTALL.md).

Download [the installer](kernmantle_0.2.0~beta.1+desktop1_amd64.deb) and its [SHA-256 checksum](kernmantle_0.2.0~beta.1+desktop1_amd64.deb.sha256)
using **Download raw file**. In the download directory run

```sh
sha256sum -c kernmantle_0.2.0~beta.1+desktop1_amd64.deb.sha256 && sudo apt install ./kernmantle_0.2.0~beta.1+desktop1_amd64.deb
km demo
km gui
```

Start with preview. Use Stop or Escape in the focused window to cancel.
Direct writing requires a verified Mousepad document on X11.
