# Security policy

## Supported versions

Maintainers provide security fixes for the current `0.1.x` release line.

## Reporting a vulnerability

Use GitHub private vulnerability reporting for this repository instead of opening a public issue. If private reporting is not enabled, contact the maintainer through the repository's official contact channel. Do not include model weights, access tokens, or other secrets in a report.

## Security architecture

- The inference server binds to `127.0.0.1`, not all interfaces.
- The main Tauri window uses a restrictive Content Security Policy and a dedicated capability set.
- The app sanitizes Hugging Face README HTML and allowlists remote images.
- The app validates command paths, update URLs, and archive extraction inputs.
- The app verifies Basalt archives with SHA-256 before extraction. The backend fetches trusted release metadata again during updates.
- Hugging Face tokens use the operating-system credential manager. Settings responses do not return tokens to the webview. When the credential store is available, the app migrates legacy SQLite tokens.
- GitHub Actions runs Bun and Cargo dependency audits.

## Dependency audits

Run these commands:

```sh
cd frontend && bun audit --audit-level=high
cd ../src-tauri && cargo audit
```

Report vulnerable dependencies through GitHub private vulnerability reporting. Do not include public exploitation details.
