# Changelog

## [2.0.0] 2026-12-22

### Changed
- Renamed the application and repository to Basalt Studio.
- Updated the Windows installers, updater metadata, and contributor documentation for the new name.

## [0.2.0] 2026-12-22

### Added
- The database tracks installed Basalt releases separately for Ampere, Blackwell, and Ada.
- Engine information is cached briefly to avoid repeating GPU and executable detection on every startup.

### Fixed
- Ampere uses the official `dunkman/Basalt-Ampere` releases, including `v0.10.0-ampere.1`.
- Windows-created ZIP paths with backslash separators are accepted without weakening traversal checks.
- Signed station update checks run before first-run Basalt setup, even when Basalt is not installed.
- The Serve header no longer repeats the current release. The app title retains the architecture and version.

## [0.1.0] 2026-12-22

### Added
- Basalt Studio is a Windows desktop launcher for the Basalt local inference server. It includes model browsing, downloads, configuration presets, and a stats view.
- Basalt Studio saves Basalt v2 configs and migrates existing presets.
- Light and dark themes include accessible form controls and explicit loading, error, and empty states.
- The README includes a current-feature checklist and roadmap.
- Signed application updates use GitHub Releases. Options includes startup settings and a dismissible update dialog.
- Startup shows an unskippable circular-progress modal while scanning data, checking Basalt, and prefetching the library and model browser.
- Windows installers use the Basalt Studio icon. Uninstall preserves models and configs unless Delete application data is selected.
- The sidebar includes a branded header and a primary Serve icon while the server is running.
- First-run setup detects the GPU, installs a compatible engine and portable Python runtime, and keeps each fork in an isolated environment.
- Downloads can be paused and resumed without losing progress.
- The header shows the active GPU architecture and current Basalt release.

### Fixed
- Hugging Face pagination uses the correct cursor. Cursors are no longer double-encoded.
- The sidebar shows the correct collapse icons and mobile width.
- The library shows update badges.
- Basalt Studio handles the server process lifecycle correctly.
- Static-export scripts and strict TypeScript checks pass.
- Form controls are keyboard accessible.
- The root layout typechecks without generated Next.js route types.
- The library provides download buttons in model rows, and startup initialization can automatically download model updates.
- Next.js devtools indicators are disabled in frontend builds.
- New config reuses scanned pack metadata. Configs has a dedicated table with an icon-only quick action in its header and a full-page editor, with Max context in Model and settings grouped into separate cards inside a transparent Advanced parameters accordion.
- Model browser startup prefetches only official Jesdga results, device information, and avatars. Windows GPU and RAM helper processes no longer open console windows.
- Model Browser files use an in-panel card and table instead of a separate sheet, with primary download actions and a ghost close button.
- Full-screen config and options views show a content-width floating save card only when changes are dirty, with red destructive Delete actions and confirmation dialogs; quick actions remain at the top or in the table header.
- Configs table actions use a primary quick action, white ghost row menus and Edit actions, a visible Actions column, and labeled Actions context menus.
- Removed the redundant readiness message from the Serve card.
- Basalt Studio upgrades rusqlite and SQLite to a patched line.

### Security
- The inference server binds to loopback only.
- The main Tauri window uses a dedicated capability set and a restrictive Content Security Policy.
- The app sanitizes untrusted README HTML and restricts remote images.
- The app validates command paths, update targets, and archive extraction inputs.
- Hugging Face tokens stay out of settings responses to the webview. The app stores them in the operating-system credential manager.
- Basalt archive verification uses SHA-256 digests. The app rejects unsafe ZIP entries.

### Changed
- Frontend package management and GitHub Actions use Bun.
- CI runs only for pull requests; tag releases still use the release workflow.
- The experimental benchmarks view and stale runtime data no longer ship.
- The project adds strict typechecking, dependency audits, and GitHub Actions build smoke tests.
- The release workflow builds Windows bundles, uploads a ZIP archive, and publishes signed updater artifacts with `latest.json`.
- The contribution guide documents the fork, branch, and pull request workflow.
