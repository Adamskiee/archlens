# ArchLens

ArchLens is a framework-aware architecture and dependency explorer built for both human code review and AI coding agents. It maps repositories into a unified graph so developers can inspect architecture visually and AI agents can query exact impact and context packets before changing code.

## Architecture Direction

ArchLens is structured as a Rust workspace with a planned Tauri v2 desktop application:

- `crates/archlens-core` holds the framework-agnostic graph model, method-aware impact analysis, runtime signals, and Markdown context packet generator.
- `crates/archlens-adapters` defines the adapter contract for language and framework scanners such as Laravel, TypeScript, React, Django, Rails, and Go.
- `crates/archlens-cli` provides the command-line frontend.
- `crates/archlens-mcp` is reserved for the Model Context Protocol server so AI coding agents can query graphs directly.
- `apps/desktop` is reserved for the Tauri v2 desktop app using ELKjs and React Flow.
- `reference/php-laravel` preserves the working PHP and Laravel scanner while Rust adapters reach parity.

## Roadmap

1. **Milestone 1:** Rust workspace scaffold, core graph model, method-aware impact engine, Markdown context renderer, and public repository setup.
2. **Milestone 2:** Tree-sitter parsing, SQLite incremental indexing, Laravel and TypeScript adapters, and the stdio MCP server.
3. **Milestone 3:** Tauri v2 desktop app with collapsible domain clusters, node inspector, and Git branch diff overlays.

## Requirements

### Rust Workspace

- Rust stable toolchain installed via rustup is recommended for Milestones 2 and 3.
- Milestone 1 compiles with Rust 1.75 or newer using serde and serde_json.

### Desktop App in Milestone 3

- Node.js 18 or newer
- Platform webview libraries required by Tauri v2 on macOS, Windows, or Linux

### Working PHP Reference Scanner

- PHP 8.2 or newer
- Node.js 18 or newer on macOS and Windows, or Node.js 19.1 or newer on Linux for live recursive watching and the browser viewer
- Graphviz for SVG output

> **Security note:** Scanning loads and executes PHP code from the target repository, including `vendor/autoload.php` and `bootstrap/app.php`. Run the PHP reference scanner only on trusted repositories.

## Running Tests

### Rust Core

```bash
cargo test
```

### PHP Reference Scanner

```bash
composer install --working-dir=reference/php-laravel
composer test --working-dir=reference/php-laravel
```

## Using the Reference Laravel Scanner Today

Clone this repository and link the working PHP scanner onto your PATH while Rust adapters are built.

### macOS and Linux

```bash
ln -s ~/tools/archlens/reference/php-laravel/bin/archlens ~/.local/bin/laravel-arch
```

### Windows

Run the scanner from Git Bash or WSL using the same script under `reference/php-laravel/bin/archlens`.

## License

MIT. See [LICENSE](LICENSE).
