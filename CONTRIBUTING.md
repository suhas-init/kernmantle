# Contributing to Kernmantle

A small fix, reproducible bug report or accessibility improvement is welcome.
Please use respectful language, focus feedback on the work and respect
people’s privacy. See the [code of conduct](CODE_OF_CONDUCT.md).
Use the [security policy](SECURITY.md) for sensitive reports.

## First change

1. Read the [architecture](docs/ARCHITECTURE.md) and follow the
   [build instructions](docs/INSTALL.md). Fork the repository or work in
   a branch of your own. Start from current `main`.
2. Reproduce the issue in preview, with synthetic speech or in an isolated
   test session. For larger changes discuss the scope in an issue first.
3. Make one focused change. Include a regression test and update the relevant
   guide. Avoid committing recordings, models, generated packages or profiles.
4. Run the checks below as a regular user. Rustup users can install the Rust
   tools with `rustup component add rustfmt clippy`. Use Node.js 18+ and
   Python 3.11+ for the bridge checks.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
node tests/browser.js
python3 tests/registration.py
git diff --check
```

For desktop, microphone, packaging or browser changes, also run the
[relevant isolated checks](docs/INTEGRATION.md). Avoid running all ignored
tests together. Some require a disposable display, editor or audio server.

## Maintainer and review

The primary maintainer, [@suhas-init](https://github.com/suhas-init), makes
the final decisions on merges and releases. Open pull requests against
`main` and mark them ready for review when you'd like feedback. Reviews
from other contributors are welcome.

## Review checklist

- Preserve offline startup after setup, preview defaults and explicit grants.
- Test rejection as well as success. Check cancellation, missing dependencies,
  ambiguous identities and stale targets where relevant.
- Keep raw speech, browser text, file paths and identifiers out of logs.
  Use synthetic fixtures. Describe any performance change with its baseline,
  hardware and test conditions.
- Open a pull request against `main`. Explain the user impact, checks run
  and anything you could not verify. Include dependency origins and notices
  if you add third-party material.

By contributing you agree to license your contributions under the project's
[Apache License 2.0](LICENSE). Only submit work you have permission to share.
