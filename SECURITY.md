# Security policy

## Report a vulnerability

Please report suspected vulnerabilities privately to **alvindemesa.dev@gmail.com**. Do not publish a sensitive report in a public issue. Include the affected version, a description of the impact, and safe steps to reproduce it. Avoid sending real private files, credentials, or signing keys.

The project will review reports as resources allow. No fixed response or remediation deadline is guaranteed.

## Versions

Please reproduce the issue on the [latest release](https://github.com/alvindemesadev/warp/releases/latest) when practical. Older releases may not receive fixes.

## Areas of interest

Reports involving filesystem operations, path validation, Explorer integration, transfer cancellation, updater verification, logging, or Tauri permissions are welcome. Include the Windows version and relevant configuration when they help reproduce the issue.

Sync can delete files present only in the destination, and Move removes source files. Warp asks for confirmation before Sync, but temporary recovery data is limited. Keep independent backups of important files.

## Updates and installer signing

Warp's updater obtains its update manifest from GitHub Releases and verifies the downloaded installer using the public key configured in `src-tauri/tauri.conf.json`. The release private key must stay secret and must not be committed to the repository.

Updater signatures and Windows Authenticode signatures serve different purposes. The published Windows installers are not currently Authenticode-signed, so SmartScreen may show a warning. A signature check does not replace downloading releases from a trusted source or reviewing a security warning.

## Local data

Warp writes diagnostic logs to `%TEMP%\warp.log` and may keep temporary recovery data under `%TEMP%\.warp-trash`. Some structured log fields hash paths, but log messages and recovery data can still contain sensitive information. Inspect and redact files before sharing a report.
