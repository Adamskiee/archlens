# ArchSeam

ArchSeam is a framework-aware architecture and dependency explorer built for both human code review and AI coding agents. It maps repositories into a unified graph so developers can inspect architecture visually and AI agents can query exact impact and context packets before changing code.

## Project Structure

ArchSeam ships a Rust workspace, a standalone Tauri v2 desktop application, and a preserved PHP reference scanner:

- `crates/archseam-core` holds the framework-agnostic graph model, method-aware impact analysis, runtime signals, SQLite incremental graph store, and Markdown context packet generator.
- `crates/archseam-adapters` provides the adapter contract along with tree-sitter adapters for Laravel, TypeScript, and Kotlin plus an Inertia page linker.
- `crates/archseam-cli` provides the command-line frontend.
- `crates/archseam-mcp` provides the read-only Model Context Protocol server over standard input and output. See the [MCP server guide](crates/archseam-mcp/README.md) for build and agent setup details.
- `apps/desktop` provides the standalone Tauri v2 desktop application built with React Flow and ELKjs, featuring collapsible domain clusters, a node inspector, and a Git diff overlay. See the [desktop app guide](apps/desktop/README.md) for platform prerequisites and commands.
- `reference/php-laravel` preserves the working PHP and Laravel reference scanner.

## CLI Commands

The ArchSeam command-line tool exposes seven subcommands:

- `scan` scans a project and updates the incremental SQLite graph cache, with options for full rescans and summary or JSON output.
- `impact` reports reverse dependents for nodes matching a query in text or JSON format.
- `feature` isolates a feature or domain subgraph in text or JSON format.
- `context` renders a Markdown architecture context packet for matching nodes.
- `watch` monitors repository source directories and rescans incrementally on file changes.
- `mcp` runs the read-only ArchSeam MCP server over standard input and output.
- `version` prints the CLI version.

Global options allow setting the target repository root, traversal depth, and cached-only mode without rescanning source files.

## Requirements

### Rust Workspace

- Rust stable toolchain installed through rustup on macOS, Linux, or Windows.

### Desktop App

See the [desktop app guide](apps/desktop/README.md) for Node.js, Rust, and Tauri v2 platform webview prerequisites on macOS, Linux, and Windows.

### Working PHP Reference Scanner

- PHP 8.2 or newer.
- Node.js 18 or newer on macOS and Windows, or Node.js 19.1 or newer on Linux for live recursive watching and the browser viewer.
- Graphviz for SVG output.

> **Security note:** Scanning loads and executes PHP code from the target repository, including `vendor/autoload.php` and `bootstrap/app.php`. Run the PHP reference scanner only on trusted repositories.

## Building and Running

### Build the CLI on macOS, Linux, and Windows

```bash
cargo build --release -p archseam-cli
```

On macOS and Linux, the binary is written to `target/release/archseam`. On Windows, it is written to `target/release/archseam.exe`.

### Run a Scan

On macOS and Linux:

```bash
./target/release/archseam scan --project /path/to/your/repo
```

On Windows PowerShell:

```powershell
.\target\release\archseam.exe scan --project C:\path\to\your\repo
```

### Query Impact, Feature, and Context

On macOS and Linux:

```bash
./target/release/archseam impact Order --project /path/to/your/repo
./target/release/archseam feature orders --project /path/to/your/repo
./target/release/archseam context Order --project /path/to/your/repo
```

On Windows PowerShell:

```powershell
.\target\release\archseam.exe impact Order --project C:\path\to\your\repo
.\target\release\archseam.exe feature orders --project C:\path\to\your\repo
.\target\release\archseam.exe context Order --project C:\path\to\your\repo
```

### MCP Server

For standalone builds, running through the CLI, and connecting local AI coding agents, see the [MCP server guide](crates/archseam-mcp/README.md).

### Desktop App

For installing dependencies, launching development mode, running checks, and building the desktop app, see the [desktop app guide](apps/desktop/README.md).

## Running Tests

### Rust Workspace

Run on macOS, Linux, or Windows:

```bash
cargo test
```

### Desktop App

See the [desktop app guide](apps/desktop/README.md) for frontend typecheck, test, and build commands.

### PHP Reference Scanner

Run on macOS, Linux, or Windows with PHP and Composer installed:

```bash
composer install --working-dir=reference/php-laravel
composer test --working-dir=reference/php-laravel
```

## Using the Reference Laravel Scanner

You can also link the preserved PHP scanner onto your PATH.

### macOS and Linux

```bash
ln -s ~/tools/archseam/reference/php-laravel/bin/archlens ~/.local/bin/laravel-arch
```

### Windows

Run the scanner from Git Bash or WSL using the same script under `reference/php-laravel/bin/archlens`.

## License

MIT. See [LICENSE](LICENSE).
