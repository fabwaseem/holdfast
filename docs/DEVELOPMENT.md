# Development

You need Node 24, pnpm, Rust 1.95 or later and [Tauri's requirements](https://tauri.app/start/prerequisites/) for your system.

```
pnpm install
pnpm tauri dev       # port 1439
```

## Checks

```
pnpm lint
pnpm typecheck
pnpm test
pnpm headers         # each source file has its copyright lines
pnpm notices         # licences of everything shipped, and THIRD-PARTY-NOTICES.txt
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

`pnpm notices` stops when a licence isn't known to be compatible with AGPL-3.0-only. Run it after changing a dependency.

## Tests in the real app

`pnpm e2e` drives the running app through its debugging port, 9339. It only works on Windows, because WebView2 offers that port and the web views of the other systems don't.

These tests use generated files in `.fixtures`, their own data folder and password entries named "Holdfast (test data)". Setting `HOLDFAST_DATA_DIR` does the same for a run by hand. A test run never registers anything with the system.

## Programs used only for testing

`pnpm get-tools` downloads the Windows versions of these from their makers into `.tools` and checks their published SHA-256. They aren't part of Holdfast. Without them the restic comparison and the server tests are skipped or fail with a message.

| Program | Version | Licence | Used for |
|---|---|---|---|
| [restic](https://github.com/restic/restic) | 0.20.0 | BSD 2-Clause | Checking the format in both directions |
| [rclone](https://rclone.org) | 1.76.1 | MIT | Local SFTP and S3 servers |

`scripts/verify-format.mjs` is an independent check of the format. It decodes a repository from the published description, sharing no code with Holdfast.
