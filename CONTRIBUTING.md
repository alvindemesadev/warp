# Contributing to Warp

Thanks for helping improve Warp. For bugs and feature proposals, open an issue with enough detail to reproduce the problem or understand the request. For security issues, use the private contact in [SECURITY.md](SECURITY.md).

## Set up

Use Windows 10 or 11 with Node.js 24, npm, Rust stable for MSVC, Visual Studio 2022 Build Tools with the C++ workload, the Windows SDK, and WebView2 Runtime. CI uses Node.js 24.

```powershell
git clone https://github.com/alvindemesadev/warp.git
cd warp
npm ci
npm run tauri -- dev
```

Tauri starts Vite through `beforeDevCommand`; a second Vite server is not needed. To work on the frontend alone, use `npm run dev`. Filesystem and Explorer integration require Windows and the Tauri application.

## Checks

Run the checks appropriate to your change. For the full local gate:

```powershell
npx svelte-kit sync
npm run ci
npx playwright install chromium
npx playwright test --project=chromium
npm run check:versions
node scripts/check-anchors.js
```

`npm run ci` includes lint, formatting, TypeScript, Svelte diagnostics, Vitest coverage, Rust formatting, Clippy, and Rust library tests. SvelteKit sync generates the TypeScript configuration required on a fresh checkout. Playwright uses mocked Tauri IPC; it does not replace testing actual Windows transfers. Hardware performance tests are ignored by default and need suitable drives.

Use disposable test folders for transfer tests, particularly Move and Sync. Include the Windows version, steps, expected and actual behavior, and relevant logs or screenshots in a pull request or bug report. Review logs for private paths and filenames before sharing.

## Project layout

| Path                                      | Purpose                                                                       |
| ----------------------------------------- | ----------------------------------------------------------------------------- |
| `src/routes/`                             | Svelte application and page wiring                                            |
| `src/lib/components/`                     | Transfer controls, progress, dialogs, and Explorer transfer view              |
| `src/lib/services/` and `src/lib/stores/` | Frontend services and state                                                   |
| `src-tauri/src/`                          | Commands, transfer engines, preflight, Explorer integration, and verification |
| `src-tauri/windows/`                      | Windows installer hooks                                                       |
| `e2e/`                                    | Playwright tests and mocked Tauri support                                     |
| `docs/`                                   | Architecture, decisions, and technical documentation                          |
| `warp-site/`                              | Separate website repository, when checked out locally                         |

Prefer small, focused changes. Keep TypeScript, Svelte, and Rust checks clean; explain safety requirements around `unsafe` code. Update documentation and tests when behavior changes.

## Builds and releases

`npm run build:win` builds the Windows bundles. Updater artifacts require the existing release signing key, provided through `TAURI_SIGNING_PRIVATE_KEY` and, if applicable, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Local builds can also discover the configured key under `~/.tauri/warp.key`. Never commit or share private keys.

Maintainers can inspect `npm run release -- <new-version>` for a dry run. The `--apply` variant builds, stages, commits, tags, and pushes both the app and website repositories, and removes older local installer copies from its target directories. Review the script, repository state, version references, artifacts, and release notes before using it. The version must differ from the current app version.

The tag workflow builds a draft GitHub release. Before publishing, verify the installer files, signatures and `latest.json` match, then confirm the website serves the intended artifacts. The website is a separate repository and deployment. Release artifacts signed for the updater are distinct from Windows Authenticode signing.
