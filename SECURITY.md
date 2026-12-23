# Security and privacy

## Reporting a vulnerability

Please report permission bypasses, unexpected writing, private data exposure
and unsafe automation confidentially. Use [GitHub private reporting](https://github.com/suhas-init/kernmantle/security/advisories/new)
if available. If that page is unavailable, ask [the maintainer](https://github.com/suhas-init)
for a private channel in a minimal issue titled “Private security contact
requested”. Keep all technical details out of public issues and pull requests.

Include the commit or package version, Debian version, desktop session,
granted permissions, expected behavior and a minimal reproduction using
fictional data. Never attach personal recordings, transcripts, browsing
history, credentials or unredacted diagnostics. Coordinate disclosure
before publishing details. Security fixes target the current main branch.

## Trust boundaries

- Use a trusted desktop session and restrict live permissions. Other local
  processes running under your account and audio played near the microphone
  can affect behavior. The spoken prefix does not identify the speaker.
- Keep the model and executable in directories you control. Verify downloaded
  inputs and install packages only from trusted sources.
- Review search terms, page text and the destination document. Browser
  content is untrusted. A website or opened application may send data online.
- Use Ctrl+C or the focused GUI stop control if speech recognition fails.
  A stop request cannot reverse an operation already delivered.
