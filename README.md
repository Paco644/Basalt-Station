# Basalt Studio

![Basalt Studio logo](src-tauri/icons/128x128.png)

Basalt Studio is a native Windows desktop launcher for [Basalt](https://github.com/jesdga95/basalt), a local inference engine. It provides model discovery, downloads, saved configurations, and live server statistics in one window. It runs without a console window.

![Windows 64-bit](https://img.shields.io/badge/Windows-x64-0078D6)
![License](https://img.shields.io/badge/license-MIT-007EC6)

> Artificial intelligence use disclosure. Artificial intelligence coding tools supported development, debugging, tests, and documentation. Basalt Studio is under development. Review and test it before production use.

## Roadmap

- [ ] More model download sources.
- [ ] Linux and macOS builds.

## Technology

| Component | Technology |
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
- Internet access for the first engine and portable Python download

### Run in development

Run these commands from the repository root:

```powershell
cd frontend
bun install
cd ../src-tauri
cargo tauri dev
```

`cargo tauri dev` starts the frontend development server through Tauri's `beforeDevCommand`. It watches the Rust backend for changes.

### Build from source

Clone the repository and install the frontend dependencies:

```powershell
git clone https://github.com/Paco644/Basalt-Studio.git
cd Basalt-Studio
cd frontend
bun install --frozen-lockfile
```

Build the Windows application and installers:

```powershell
cd ../src-tauri
cargo tauri build
```

Tauri exports the frontend statically to `frontend/out`. No Next.js server runs at runtime. The Windows bundles are written to `src-tauri/target/release/bundle/`, including the NSIS setup executable and MSI. The release workflow packages both installers in a ZIP archive.

For signed updater artifacts, set `TAURI_SIGNING_PRIVATE_KEY` to the private key file before a local release build. The public key is stored in `src-tauri/tauri.conf.json`. Maintainers keep the private key in the `TAURI_SIGNING_PRIVATE_KEY` GitHub Actions secret and do not commit it.

Set `BASALT_STUDIO_ROOT` to override the runtime data root. Development uses the repository root. Installed bundles keep runtime data beside the application executable. The default per-user setup uses `C:\Users\<username>\AppData\Local\Basalt Studio\`.

## Configuration

Preset files in `configs/` use the Basalt v2 schema with `version`, `models`, `engine`, and `server` sections. Existing internal presets remain readable for backward compatibility. Basalt Studio writes them in v2 format the next time it saves them.

Basalt Studio detects the primary NVIDIA GPU and selects a compatible Blackwell, Ada, or Ampere engine. Each engine uses its own folder under `engines/` and its own Python environment. First-run setup installs portable uv and Python inside the application data folders. No system-wide Python or uv installation is required.

Git ignores runtime model packs, databases, logs, benchmark data, engine folders, portable runtimes, and local state.

## Project layout

| Path | Purpose |
| --- | --- |
| `src-tauri/` | Rust and Tauri backend, commands, process management, pack inspection, configuration, downloads, SQLite, and updates |
| `frontend/` | Next.js frontend, statically exported to `frontend/out` |
| `configs/` | Hand-editable Basalt v2 JSON presets. Installed apps use the installation folder |
| `models/` | Local `.basalt` model packs at runtime. Installed apps use the installation folder |
| `engines/` | Per-architecture Basalt installations and isolated Python environments |
| `.runtime/` | Portable uv runtime downloaded during first-run setup |

## Checks

Run these commands to match GitHub Actions:

```powershell
cd frontend
bun install --frozen-lockfile
bun run lint
bun run check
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

GitHub Actions runs these checks on pull requests. The release workflow also runs a Tauri build smoke test. Tests that need live Hugging Face access or a graphics processing unit remain ignored by default.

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

Pushing a `v*` tag runs `.github/workflows/release.yml`. The workflow builds the Windows bundles, signs the updater artifacts, and publishes a GitHub release with `latest.json` and signature files. Maintainers must configure code signing and repository permissions before the first tag.

## License

Basalt Studio is released under the [MIT License](LICENSE).
