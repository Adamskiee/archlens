fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");

    match cmd {
        "version" | "--version" | "-V" => {
            println!("archlens {}", env!("CARGO_PKG_VERSION"));
        }
        _ => {
            println!(
                "ArchLens v{} — Framework-Aware Architecture Explorer",
                env!("CARGO_PKG_VERSION")
            );
            println!();
            println!("Rust workspace scaffold is ready (Milestone 1).");
            println!("Planned commands: scan, impact, feature, context, watch, mcp");
            println!();
            println!("For full Laravel scanning today, use the working reference scanner:");
            println!("  reference/php-laravel/bin/archlens --help");
        }
    }
}
