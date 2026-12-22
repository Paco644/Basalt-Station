# Contributing to Basalt Station

Basalt Station was built with heavy artificial intelligence assistance. Contributors and artificial intelligence coding agents use these project conventions.

## Development environment

- Use Windows 64-bit for the application target.
- Use Bun 1.5 or later for frontend development.
- Install a current stable Rust toolchain.
- Install `uv` only for manual Basalt development outside Basalt Station. First-run app setup downloads its own portable uv and Python.
- Install WebView2 for the Windows desktop app.

Run these commands from the repository root to install frontend dependencies and start Basalt Station:

```powershell
cd frontend
bun install
cd ../src-tauri
cargo tauri dev
```

Next.js exports the frontend statically. Do not add Next.js API routes, server actions, or server-side rendering data fetching. Do not use the default Next.js image optimizer.

## Project conventions

- Use existing shadcn/ui and Base UI components, semantic color tokens, and established component composition patterns.
- Keep Basalt configuration files in the v2 schema in `configs/`. Existing internal presets remain supported when loading.
- Validate Rust and TypeScript changes with the checks below.
- Do not commit model packs, databases, logs, tokens, benchmark output, telemetry files, or other runtime data.

## Checks

Run these commands before opening a pull request:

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

Add regression tests for security-sensitive path handling, configuration migration, pagination, and settings logic.

## Notes for contributors and artificial intelligence coding agents

- `cargo tauri dev` starts the frontend through Tauri's `beforeDevCommand`. Do not start a second frontend server on the same port.
- Tauri's Rust watcher restarts Basalt Station after backend edits. Avoid unnecessary restarts. Do not kill unrelated Node.js or agent processes.
- Keep `frontend/bun.lock` committed. Use it instead of `frontend/package-lock.json`.
- Do not commit generated `.next`, `out`, `target`, or `gen` directories.
- Review `.gitignore` when adding new generated or runtime file types.
- Keep `.agents/` local. Git ignores this folder.

## Fork, branch, and pull request workflow

Fork the main repository, create a branch on your fork, and open a pull request into the main repository's `main` branch.

1. Fork [Paco644/Basalt-Station](https://github.com/Paco644/Basalt-Station) on GitHub.
2. Clone your fork and add the main repository as `upstream`:

   ```powershell
   git clone https://github.com/<your-username>/Basalt-Station.git
   cd Basalt-Station
   git remote add upstream https://github.com/Paco644/Basalt-Station.git
   ```

3. Create a branch on your fork:

   ```powershell
   git switch -c <feature-branch>
   ```

4. Push the branch to your fork:

   ```powershell
   git push -u origin <feature-branch>
   ```

5. Open a pull request from your fork branch into `Paco644/Basalt-Station:main`.

Use [Conventional Commits](https://www.conventionalcommits.org/). Keep each commit focused on one logical change. Explain the problem, the fix, test results, and any manual release or security steps in each pull request.

## Releases

Maintainers create a `v*` tag after the checks pass. The release workflow uses `tauri-apps/tauri-action` to build and publish the Windows bundles. It also uploads a ZIP archive containing the MSI and setup executable, signed updater artifacts, and `latest.json`.

The app uses Tauri's updater with the GitHub Releases manifest. Configure the `TAURI_SIGNING_PRIVATE_KEY` repository secret with the private key. Keep the matching public key in `src-tauri/tauri.conf.json`. To generate a new key pair, run this command from `src-tauri`:

```powershell
cargo tauri signer generate -w "$env:USERPROFILE\.tauri\basalt-station.key"
```

Store the generated private key file outside the repository. For a local release build, set `TAURI_SIGNING_PRIVATE_KEY` to that file's path. Maintainers must also configure code signing and repository permissions before the first tag.
