# Basalt Station

Basalt Station is a native Windows desktop launcher for the [Basalt](https://github.com/jesdga95/basalt) local inference engine. It combines model discovery, downloads, configuration, and live server statistics in one window. It runs without a console window.

![Windows 64-bit](https://img.shields.io/badge/Windows-x64-0078D6)
![License](https://img.shields.io/badge/license-MIT-007EC6)

> Artificial intelligence use disclosure. This project was coded with heavy artificial intelligence assistance. Coding tools helped with the Rust and Tauri backend, the Next.js and shadcn/ui frontend, debugging, tests, and documentation. Basalt Station is a work in progress. Review and test it before production use.

## Current features

- [x] Serve models with an architecture-aware editor for key-value formats, context, sampling, and engine options.
- [x] Browse and download `.basalt` packs from Hugging Face.
- [x] Manage the model library and see available updates.
- [x] Track downloads and review completed or failed transfers.
- [x] Watch live statistics in an embedded WebView while the server runs.
- [x] Use Basalt v2 configs stored as readable JSON in `configs/`.
- [x] Switch between dark and light themes with keyboard-accessible controls.
- [x] Show loading, error, and empty states.
- [x] Install the pinned Basalt release and create its Python environment with `uv` on first start.

## Roadmap

- [ ] Benchmarking with repeatable model runs and saved results.
- [ ] Additional model download sources.
- [ ] Linux and macOS builds.

## Technology

| Layer | Technology |
| --- | --- |
| Desktop | Tauri 2 and Rust |
| Frontend | Next.js static export, React, and shadcn/ui with Base UI |
| Frontend tooling | Bun, TypeScript, Tailwind CSS, and Vitest |
| Target | Windows x64 with WebView2 |

## Quick start

### Requirements

- Windows 64-bit with WebView2
- Bun 1.5 or later
- A current stable Rust toolchain
- `uv` on `PATH` for the first Basalt Python environment

### Run in development

Run these commands from the repository root:

```powershell
cd frontend
bun install
cd ../src-tauri
cargo tauri dev
```

`cargo tauri dev` starts the frontend development server through Tauri's `beforeDevCommand`. It watches the Rust backend for changes.

### Build a release

Run these commands from the repository root:

```powershell
cd src-tauri
cargo tauri build
```

Next.js exports the frontend statically to `frontend/out`. No Next.js server runs at runtime. The release workflow packages the Windows MSI and setup executable in a ZIP archive.

Set `BASALT_STATION_ROOT` to override the runtime data root. Development uses the repository root. Installed bundles use the per-user Tauri app-data directory.

## Configuration

Preset files in `configs/` use the Basalt v2 schema with `version`, `models`, `engine`, and `server` sections. Existing internal presets remain readable for backward compatibility. Basalt Station writes them in v2 format the next time it saves them.

Git ignores runtime model packs, databases, logs, benchmark data, and local state.

## Project layout

| Path | Purpose |
| --- | --- |
| `src-tauri/` | Rust and Tauri backend, commands, process management, pack inspection, configuration, downloads, SQLite, and updates |
| `frontend/` | Next.js frontend, statically exported to `frontend/out` |
| `configs/` | Hand-editable Basalt v2 JSON presets |
| `models/` | Local `.basalt` model packs at runtime |
| `basalt/` | Managed Basalt installation created on first start |

## Checks

Run these commands to match GitHub Actions:

```powershell
cd frontend
bun install --frozen-lockfile
bun run lint
bun run typecheck
bun run test
bun audit --audit-level=high
bun run build

cd ../src-tauri
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
cargo audit
cargo tauri build --no-bundle
```

GitHub Actions runs these checks on pushes and pull requests. The workflow also runs a Tauri build smoke test. GitHub Actions ignores tests that need live Hugging Face access or a graphics processing unit by default.

## Security

- The inference server binds to `127.0.0.1`.
- The main Tauri window uses a restrictive Content Security Policy and a dedicated capability set.
- The app sanitizes untrusted README HTML and allowlists remote images.
- The app validates command paths, update targets, and archive extraction inputs.
- The app verifies downloaded Basalt archives with SHA-256 before extraction.
- Hugging Face tokens use the operating-system credential manager. Settings responses do not return tokens to the webview.
- GitHub Actions runs Bun and Cargo dependency audits.

See [SECURITY.md](SECURITY.md) for vulnerability reporting.

## Contributing and releases

See [CONTRIBUTING.md](CONTRIBUTING.md) for the development workflow and [CHANGELOG.md](CHANGELOG.md) for release notes.

Pushing a `v*` tag runs `.github/workflows/release.yml`. The workflow builds the Windows bundles and publishes a GitHub release. Maintainers must configure code signing and repository permissions before the first tag.

## License

Basalt Station is released under the [MIT License](LICENSE).
