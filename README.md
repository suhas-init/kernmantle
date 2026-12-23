<p align="center">
  <img src="assets/kernmantle.svg" width="112" height="112" alt="Kernmantle woven K">
</p>
<h1 align="center">Kernmantle</h1>
<p align="center"><strong>Offline voice control and dictation for Debian Linux</strong></p>
<p align="center">
  <a href="docs/INSTALL.md">Install</a> ·
  <a href="docs/UI.md">Desktop guide</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

Say **“Computer, open Firefox”**, navigate a page, then dictate a note.
Kernmantle runs English speech recognition on your CPU. You choose when
the microphone opens and which actions a session can take. Preview is the
default. There is no account, background service or cloud speech API.

**Beta · Debian 13 · x86-64** — Recognition can miss or mishear commands.
Start with preview and keep a manual stop within reach.

## Download for Debian 13

[**Download the desktop beta · amd64 (.deb, 67 MiB)**](https://github.com/suhas-init/kernmantle/raw/refs/heads/artifacts/beta-0.2.0-1/kernmantle_0.2.0~beta.1%2Bdesktop1_amd64.deb) · [SHA-256 checksum](https://github.com/suhas-init/kernmantle/blob/artifacts/beta-0.2.0-1/kernmantle_0.2.0~beta.1%2Bdesktop1_amd64.deb.sha256) · [Browse files](https://github.com/suhas-init/kernmantle/tree/artifacts/beta-0.2.0-1)

The unsigned package includes the desktop app, CLI and offline English model.
[Verify and install it](docs/INSTALL.md#install-a-local-package) before opening
Kernmantle from the applications menu. Prefer to build it yourself?
[Build from source](docs/INSTALL.md#build-from-source).

## Try it without a microphone

After [installing the desktop package or building from source](docs/INSTALL.md),
run these commands as your normal user. From a checkout, replace `km` with
`./target/release/km`.

```sh
km demo
km preview "Computer, could you open Firefox for me?"
km doctor
```

The demo decodes three bundled speech samples. The second command should
print `Preview · open firefox` and leave your desktop unchanged.
Run `km gui` in the desktop build or `km listen --once` in a terminal.
Wait for **Listening**, then say **“Computer, what time is it?”**

## What you can do

| Task | Example | Requirements for live use |
| --- | --- | --- |
| Check [system status](docs/DESKTOP.md) | “Computer, battery” | `km listen --apply` |
| Control output and media | “Computer, volume down” | PulseAudio or PipeWire Pulse, playerctl for media |
| [Launch and switch apps](docs/BROWSER_APPS.md) | “Computer, switch to Firefox” | Add `--apps`. Window control requires local X11 |
| [Navigate Firefox](docs/BROWSER_APPS.md#firefox-setup) | “Computer, show numbers” | Add `--web`, register the bridge and grant page access |
| [Dictate and revise](docs/DICTATION.md) | “Dear team comma new paragraph” | `km dictate` previews. Direct writing requires explicit permission and Mousepad on X11 |
| [Move selected text](docs/CROSS_APP.md) | “Computer, copy the selected text to Mousepad” | Firefox grant, writing permission and GTK review |
| [Keep a voice note](docs/CROSS_APP.md#notes-and-readback) | `km notes --speak` | In-memory note, eSpeak NG for readback |

Run `km commands` for supported phrases and `km apps` to check installed
targets. The parser accepts a bounded vocabulary. It never runs spoken shell
commands. Firefox support uses a temporary extension that must be loaded
again after restart. Use draft preview on Wayland.

## Control and privacy

- **Stop manually** with Ctrl+C in the terminal or **Stop** / Escape in the
  focused GTK window. “Stop listening” can be missed. Already dispatched
  actions may finish.
- **Limit permissions.** Start with `km listen --once --apply` for a single
  live turn. Anyone in earshot or a recording can say “computer”. This
  prefix provides no speaker authentication.
- **Keep speech local.** Setup downloads verified build inputs. Recognition
  then works offline. Kernmantle does not save microphone audio or send
  transcripts to a speech service. Displayed text, editor contents and
  terminal history can persist outside Kernmantle.
- **Review outgoing data.** Apps and websites can use the network. Web
  searches need `--web --search` and explicit review in Firefox. Page text
  and dictated prose stay separate from executable commands.

## Get involved

[@suhas-init](https://github.com/suhas-init) is the creator and primary maintainer of Kernmantle.

Start with the [contributor guide](CONTRIBUTING.md), [test matrix](docs/INTEGRATION.md)
and [security policy](SECURITY.md). Help with real microphones, English
accents, accessible GTK workflows and Debian desktop compatibility is especially
welcome. Next priorities include more reliable cancellation, signed Firefox
distribution and additional editors with verifiable focus and document state.

Kernmantle is licensed under [Apache-2.0](LICENSE).
See [NOTICE](NOTICE) and [third-party materials](docs/THIRD_PARTY.md) for
model, audio and dependency attribution.
