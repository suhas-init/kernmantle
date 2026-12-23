# Changelog

## 0.2.0-beta.1

### Desktop and speech

- Preview speech from a microphone or bundled clips. Run the GTK interface
  or use the standalone CLI, with explicit grants for live actions.
- Check local system status and installed apps, launch approved applications
  and operate verified X11 windows.
- Dictate English prose, speak punctuation, correct session edits and hear
  notes read back locally. Direct edits target one focused Mousepad document.
- Capture microphone frames separately from decoding and retry eligible
  short utterances for cancellation only.

### Firefox and packaging

- Navigate tabs, inspect numbered page targets and review selected text
  before transferring it to Mousepad.
- Install the optional Firefox bridge from either Debian package with
  `km-firefox`. Remove its registration with `km-firefox --remove`.
- Include a desktop icon, local manual, dependency notices and SHA-256
  checksums for CLI and desktop builds.

### Compatibility

Debian 13 amd64 with English speech. Firefox requires a temporary extension.
Window management and direct writing require local X11. Voice cancellation
can fail. Use manual stop controls when needed.
