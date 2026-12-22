<div align="center">

<img src="docs/warp-logo.png" alt="Warp" width="76" height="76" />

# Warp

**A simple file transfer app for Windows.**

Copy, move, and sync files with clear progress and automatic worker selection.

[Download Warp](https://getwarp-app.pages.dev/) · [GitHub Releases](https://github.com/alvindemesadev/warp/releases) · [Report an issue](https://github.com/alvindemesadev/warp/issues)

[![Version](https://img.shields.io/badge/Version-2.0.2-339dff.svg)](https://github.com/alvindemesadev/warp/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-30d158.svg)](LICENSE)
[![CI](https://github.com/alvindemesadev/warp/actions/workflows/ci.yml/badge.svg)](https://github.com/alvindemesadev/warp/actions/workflows/ci.yml)

</div>

## Download

Download the latest Windows 10 or 11 64-bit installer from the [website](https://getwarp-app.pages.dev/) or [GitHub Releases](https://github.com/alvindemesadev/warp/releases/latest).

| File                       | Size        | Description                     |
| -------------------------- | ----------- | ------------------------------- |
| `Warp_2.0.2_x64-setup.exe` | See release | Windows installer (recommended) |
| `Warp_2.0.2_x64_en-US.msi` | See release | MSI installer                   |

The installers are not Authenticode-signed, so Windows SmartScreen may show a warning. Release update artifacts have a separate signature that Warp checks before installing an in-app update.

## Features

- **Copy, Move, and Sync:** choose how files are placed in the destination and how existing files are handled.
- **Automatic workers:** Warp selects transfer concurrency based on the job and available storage information.
- **Live progress:** follow progress, speed, current files, and estimated time remaining. Pause or cancel a transfer when needed.
- **Verify:** optionally compare file contents with SHA-256 after eligible copy and sync transfers. Verification requires extra disk reads and time.
- **Skip junk:** optionally exclude common temporary files and folders, including `*.tmp`, `*.log`, `node_modules`, `.git`, `__pycache__`, `.DS_Store`, and `Thumbs.db`.
- **File Explorer integration:** use Paste with Warp, Open in Warp, or Send to Warp from Explorer. Paste with Warp uses a compact progress window.
- **Other tools:** recent transfers, light and dark themes, notifications, and in-app updates.

## Use Warp

1. Choose a source and destination by dropping folders or using Browse.
2. Choose **Copy**, **Move**, or **Sync**.
3. Choose whether to place the source inside a folder or merge its contents. Set the existing-file behavior where available.
4. Optionally enable **Verify** or **Skip junk**.
5. Start the transfer and review the result.

**Sync can delete files that exist only in the destination.** Review the paths and confirmation before continuing. Move removes source files as part of the operation. Keep backups of important data; undo and temporary sync backups are limited and are not a substitute for a backup.

### File Explorer

After installation, copy or cut files in Explorer, open the destination folder, then right-click its background and choose **Paste with Warp**. On Windows 11, the entry may be under **Show more options**. Use **Open in Warp** or **Send to > Warp** to select source items without starting a paste.

These are Warp-specific menu entries; standard Windows Copy, Cut, and Paste remain Explorer operations. Installed Warp registers entries for the current user. Portable mode does not register them.

### Portable mode

Run `Warp.exe --portable` to use portable mode. Self-update is disabled in this mode. App-managed temporary files are kept under `%TEMP%`; logs and transfer recovery data can also be stored there.

## Development

Warp uses Tauri 2 and Rust for the desktop backend, and SvelteKit, Svelte 5, and TypeScript for the interface. It uses native Windows file operations and robocopy according to the transfer.

Requirements:

- Windows 10 or 11, 64-bit.
- Node.js 24 and npm, matching CI.
- Rust stable with the `x86_64-pc-windows-msvc` toolchain.
- Visual Studio 2022 Build Tools with the C++ workload and Windows SDK.
- WebView2 Runtime. The installer includes a bootstrapper that may need an internet connection.

```powershell
git clone https://github.com/alvindemesadev/warp.git
cd warp
npm ci
npm run tauri -- dev
```

The Tauri development command starts the configured Vite server. For the frontend alone, run `npm run dev`. See [CONTRIBUTING.md](CONTRIBUTING.md) for checks and project layout.

To build local Windows bundles:

```powershell
npm run build:win
```

The EXE and MSI are written under `src-tauri/target/release/bundle/nsis/` and `src-tauri/target/release/bundle/msi/`. Updater signatures require the configured signing key; see the contributing guide before preparing a release.

## Troubleshooting

- **Explorer entries are missing:** restart Warp, then check the folder background's context menu. On Windows 11, choose **Show more options**. Portable mode does not register these entries.
- **The window is blank:** ensure the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) is installed, then relaunch Warp.
- **A transfer fails:** check permissions, available space, and whether files are in use. Diagnostic logs are stored in `%TEMP%\warp.log`; review them for sensitive information before sharing.
- **A transfer seems to stall before progress appears:** large folder trees may take time to scan before transfer totals are known.

## Documentation and security

- [Contributing](CONTRIBUTING.md)
- [Security policy](SECURITY.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Technical whitepaper](docs/WHITEPAPER.md)

## License

[MIT](LICENSE).
