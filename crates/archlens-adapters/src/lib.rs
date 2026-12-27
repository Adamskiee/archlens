use std::path::Path;

use archlens_core::ArchGraph;

/// Contract implemented by every language or framework adapter
/// (e.g., Laravel, TypeScript/React, Django, Rails, Go).
pub trait Adapter {
    /// Short identifier for this adapter (e.g., "laravel").
    fn name(&self) -> &'static str;

    /// Returns true when the repository root matches this adapter.
    fn supports(&self, project_root: &Path) -> bool;

    /// Scans the repository and returns its normalized architecture graph.
    fn scan(&self, project_root: &Path) -> Result<ArchGraph, String>;

    /// Relative directories that file watchers should monitor for incremental rescans.
    fn watch_paths(&self) -> &'static [&'static str];
}
