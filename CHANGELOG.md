# Changelog

## [0.1.0] 2026-12-22

### Added
- Basalt Station is a Windows desktop launcher for the Basalt local inference server. It includes model browsing, downloads, configuration presets, and a stats view.
- Basalt Station saves Basalt v2 configs and migrates existing presets.
- Light and dark themes include accessible form controls and explicit loading, error, and empty states.
- The README includes a current-feature checklist and roadmap.

### Fixed
- Hugging Face pagination uses the correct cursor. Cursors are no longer double-encoded.
- The sidebar shows the correct collapse icons and mobile width.
- The library shows update badges.
- Basalt Station handles the server process lifecycle correctly.
- Static-export scripts and strict TypeScript checks pass.
- Form controls are keyboard accessible.
- Basalt Station upgrades rusqlite and SQLite to a patched line.

### Security
- The inference server binds to loopback only.
- The main Tauri window uses a dedicated capability set and a restrictive Content Security Policy.
- The app sanitizes untrusted README HTML and restricts remote images.
- The app validates command paths, update targets, and archive extraction inputs.
- Hugging Face tokens stay out of settings responses to the webview. The app stores them in the operating-system credential manager.
- Basalt archive verification uses SHA-256 digests. The app rejects unsafe ZIP entries.

### Changed
- Frontend package management and GitHub Actions use Bun.
- The experimental benchmarks view and stale runtime data no longer ship.
- The project adds strict typechecking, dependency audits, and GitHub Actions build smoke tests.
- The release workflow builds Windows bundles and uploads a ZIP archive.
- The contribution guide documents the fork, branch, and pull request workflow.
