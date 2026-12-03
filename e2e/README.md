# E2E

- `npx playwright test` → 11 UI scenarios in `tauri.spec.ts` (Tauri IPC mocked in `support/tauri-mock.ts`) plus the a11y spec in `a11y.spec.ts`.
- `cargo test --lib -- --include-ignored` → real robocopy integration (`src-tauri/src/lib.rs:520`) and perf smokes.
- `cargo test --lib parser -- --nocapture` → parser proptests (500+ cases).
- `npm run test:coverage` → ~90% lines (threshold 70%).

The Playwright scenarios drive the real Svelte UI against `npm run dev` with a small IPC shim, so they need no `tauri-driver`. They verify UI flows and the commands/arguments sent to the backend. Real filesystem behaviour (scan, copy, move, sync deletes, verify) stays in the Rust `real_robocopy` suite on Windows.
