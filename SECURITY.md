# Security Policy

## Supported Versions

| Version        | Supported |
| -------------- | --------- |
| latest release | ✅        |
| older releases | ❌        |

Only the newest release receives security fixes.

## Reporting a Vulnerability

Do not open a public issue for security problems. Use GitHub's private
vulnerability reporting: "Report a vulnerability" on the
[Security Tab](https://github.com/JanickLntz/jrnl/security/advisories/new).

Please include `jrnl --version`, your OS, and steps to reproduce.
Please allow up to 90 days for a fix before publishing details.

## Security model

- **Local only:** jrnl contains no network code and sends nothing anywhere.
- **Plaintext by design:** entries are stored unencrypted as plain markdown
  under your local data directory. Use full-disk encryption if you need
  encryption at rest.
- Attacks requiring access to your machine or journal directory are out
  of scope.
