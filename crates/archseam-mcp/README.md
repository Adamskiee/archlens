# ArchSeam MCP Server

The ArchSeam MCP server lets local AI coding agents query repository architecture graphs over standard input and output. It exposes three read-only tools for impact analysis, feature subgraphs, and Markdown context packets.

Standard output carries only protocol messages. Scan diagnostics and error logs are written strictly to standard error.

## Building

Build the standalone binary from the workspace root on macOS, Linux, or Windows.

```bash
cargo build --release -p archseam-mcp
```

On macOS and Linux, the binary is placed at `target/release/archseam-mcp`. On Windows, the binary is placed at `target/release/archseam-mcp.exe`.

## Running Directly

Start the server against a repository root using the standalone binary.

```bash
archseam-mcp --project /path/to/your/repo
```

Add the `--no-scan` flag to load only from the existing SQLite graph cache without rescanning source files.

You can also start the server through the ArchSeam CLI command once it is built.

```bash
archseam mcp --project /path/to/your/repo
```

## Connecting a Local AI Coding Agent

Add an entry like the following to your agent client configuration file. Replace the command path and project path with locations on your machine. On Windows, use a path ending in `.exe` with escaped backslashes or forward slashes.

```json
{
  "mcpServers": {
    "archseam": {
      "command": "/path/to/archseam-mcp",
      "args": ["--project", "/path/to/your/repo"]
    }
  }
}
```

## Available Read-Only Tools

- Impact analysis finds reverse dependents for nodes matching a search query, sorted deterministically and capped with a truncation summary.
- Feature subgraph returns a bounded neighborhood for a domain name or fallback node query, keeping only edges whose endpoints remain after truncation.
- Context packet returns a Markdown summary for matching nodes, including runtime signals and reverse dependents, or a clear message when nothing matches.

Each tool accepts optional depth and node limits. When omitted, traversal defaults to depth 2 and a maximum of 100 returned hits or nodes.

## More Information

See the [workspace README](../../README.md) for overall repository layout, requirements, and testing instructions.
