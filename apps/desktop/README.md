# ArchSeam Desktop App

The ArchSeam desktop app is a standalone Tauri v2 application for visually exploring repository architecture. It connects directly to the ArchSeam core and adapter crates to scan projects and renders interactive layered graphs using React Flow and ELKjs, with collapsible domain clusters, a node inspector, and a Git diff overlay.

The desktop Rust package keeps its own Cargo workspace configuration so root Cargo workspace checks remain headless-safe on machines without desktop webview libraries.

## Prerequisites

All platforms require:

- Node.js 18 or newer with npm.
- Rust stable toolchain installed through rustup.

Platform-specific Tauri v2 requirements:

- **macOS:** Xcode Command Line Tools, which provide the native compiler and WKWebView support.
- **Linux:** WebKitGTK 4.1 development libraries, GTK 3, libsoup, and system build tools from your distribution package manager.
- **Windows:** Microsoft Edge WebView2 Runtime and the C++ build tools from Visual Studio Build Tools.

## Setup

Install frontend dependencies from the desktop app directory on macOS, Linux, or Windows.

```bash
cd apps/desktop
npm install
```

## Development

Start the Vite frontend development server on its own:

```bash
npm run dev
```

Launch the full Tauri desktop window in development mode:

```bash
npm run tauri dev
```

## Checks and Tests

Run TypeScript type checking without emitting files:

```bash
npm run typecheck
```

Run the frontend test suite with Vitest:

```bash
npm run test
```

Install the Playwright Chromium and WebKit browsers before running end-to-end tests:

```bash
npx playwright install chromium webkit
```

On Linux, install the required browser system libraries once if they are missing:

```bash
npx playwright install-deps chromium webkit
```

Run the Playwright end-to-end test suite against both Chromium and WebKit using mocked desktop bridge responses:

```bash
npm run test:e2e
```

To run only one browser engine locally, pass the project flag on macOS, Linux, or Windows:

```bash
npx playwright test --project=chromium
```

Check the standalone Rust backend crate from `apps/desktop/src-tauri`:

```bash
cargo check --manifest-path src-tauri/Cargo.toml
```

## Building

Build the frontend bundle with Vite:

```bash
npm run build
```

Preview the built frontend bundle locally:

```bash
npm run preview
```

Build the native Tauri desktop application bundle for your current platform:

```bash
npm run tauri build
```

## Linux Wayland and WebKitGTK Note

On Linux, the desktop binary automatically sets the `WEBKIT_DISABLE_DMABUF_RENDERER` environment variable to `1` at startup when it is not already defined. This works around WebKitGTK DMABUF DMA and memory-pressure crashes observed on Linux Wayland, such as on Intel i915 graphics.

To test or override that behavior, set the variable explicitly before launching the app.

```bash
WEBKIT_DISABLE_DMABUF_RENDERER=0 npm run tauri dev
```

On Windows release builds, the desktop binary uses the Windows GUI subsystem so no extra console window opens alongside the app.

## Related Documentation

- See the [workspace README](../../README.md) for overall repository layout, CLI subcommands, and Rust workspace tests.
- See the [MCP server guide](../../crates/archseam-mcp/README.md) for connecting local AI coding agents over standard input and output.
