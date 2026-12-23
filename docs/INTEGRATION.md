# Verification guide

Start from a clean [Debian build](INSTALL.md) as a regular user. Run the
[standard checks](../CONTRIBUTING.md#first-change) before the integration
suite. Run audio and desktop fixtures one at a time. A loaded CPU can cause
freshness timeouts. Investigate those failures without relaxing safety checks.

## Coverage

| Check | What it exercises |
| --- | --- |
| `km demo` | Bundled model and speech clips without a microphone |
| `scripts/smoke` | Private PulseAudio server, mute, recorder reuse and spoken stop |
| `scripts/desktop-ui-test target/release/km` | GTK startup, grants, cancellation and worker lifecycle |
| `scripts/dictation-test target/release/km` | Real Mousepad, synthetic speech, correction and undo |
| `KM_TEST_GTK=1 scripts/dictation-test target/release/km` | GTK focus loss, resume, pause and cleanup |
| `scripts/browser-smoke` | Disposable Firefox profile, loopback page and virtual microphone |
| `scripts/cross-app-test target/release/km` | Granted selection, GTK confirmation, literal editor insertion and focus restoration |
| `scripts/speech-bench negative` | Synthetic false activation regression |

The integration fixtures use combinations of FFmpeg with Flite, PulseAudio
server binaries and utilities, Xvfb, xauth, dbus-daemon, XFWM4, GTK3,
AT-SPI, gir1.2-atspi-2.0, Mousepad and Firefox ESR. Install mate-calc, Thunar
and espeak-ng for their optional checks. See [desktop](DESKTOP.md),
[dictation](DICTATION.md) and [browser](BROWSER_APPS.md) for individual
prerequisites. Use the default release build from the repository root.
Firefox needs a host that permits its process sandbox to initialize.

## Additional Rust fixtures

Use the matching test executable and isolated wrappers. Running every ignored
test in a personal desktop session can affect real applications. The speech
benchmark entry point requires a separate PCM protocol and is invoked by
`scripts/speech-bench`.

```sh
bin=$(cargo test --locked --release --bin km --no-run --message-format=json | python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads,sys.stdin) if m.get("executable") and m["target"]["name"]=="km"))')
scripts/desktop-test "$bin"
scripts/dictation-test target/release/km "$bin"
KM_MODEL_DIR="$PWD/models/en-20230626" cargo test --release --locked --bin km speech::tests:: -- --ignored --test-threads=1
```

## Package verification

```sh
scripts/package
scripts/package --gui
for file in dist/kernmantle_0.2.0~beta.1*_amd64.deb; do
    scripts/desktop-package-test "$file" || exit 1
done
```

The harness verifies checksums, metadata, bundled files and registration,
then runs the extracted program without installing it. It checks the GUI
when present. A real apt install, upgrade and removal on a disposable Debian
machine provide additional coverage.

## Before wider distribution

- Verify package provenance and third-party notices. Test the menu launcher
  and temporary extension in a fresh profile.
- On physical Debian hardware, check the default source and test preview in
  quiet and noisy rooms with multiple consenting speakers. Count missed
  commands, wrong actions and false activations separately. Use synthetic
  phrases and share only aggregate results.
- Check “mute” versus “unmute”, incomplete commands, negation, removal of
  permissions and cancellation before, during and after speech. Confirm
  the microphone indicator clears after manual stop and on worker exit.
- Verify X11 target identity, stale document refusal and selection changes.
  On Wayland verify draft preview and refusal of unsupported operations.
- Keep the [early measurements](VALIDATION.md) and [speech study](SPEECH.md)
  separate from results on the current build. Virtual audio cannot establish
  real-world accuracy or microphone compatibility.
