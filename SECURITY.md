# Security policy

Kairo can see your screen and control your mouse and keyboard, so we treat security bugs as our top priority.

## Reporting a vulnerability

**Please don't open a public issue.** Use GitHub's private
["Report a vulnerability"](https://github.com/priyanshu-73/kairo/security/advisories/new) button on this repository.
We reply within 72 hours and aim to ship a fix within 14 days for critical issues.

Please include:
- what you found and which version or commit it affects;
- steps to reproduce it;
- what an attacker could do with it.

## What counts

We especially want to hear about:
- prompt-injection paths that make Kairo act without passing the safety engine (`crates/kairo-safety`);
- ways to read API keys out of the keyring or the process;
- screen frames or audio being written to disk or sent anywhere other than the chosen model provider;
- bypasses of entitlement or billing checks in `services/`.

## Supported versions

Only the latest release gets security fixes until 1.0.
