use std::path::Path;

use crate::walk::walk_files;
use crate::{Adapter, FileFacts, FileInput, ScanError};

pub(crate) mod migrations;
pub(crate) mod php;
pub(crate) mod routes;

const WATCH_PATHS: &[&str] = &["app", "routes", "database/migrations"];

/// Static Tree-sitter adapter for PHP/Laravel applications.
pub struct LaravelAdapter;

impl Adapter for LaravelAdapter {
    fn name(&self) -> &'static str {
        "laravel"
    }

    fn supports(&self, project_root: &Path) -> bool {
        project_root.join("artisan").is_file() || project_root.join("composer.json").is_file()
    }

    fn watch_paths(&self) -> &'static [&'static str] {
        WATCH_PATHS
    }

    fn discover_files(&self, project_root: &Path) -> Result<Vec<String>, ScanError> {
        walk_files(project_root, WATCH_PATHS, &["php"], &[])
    }

    fn extract_file(&self, _project_root: &Path, file: &FileInput) -> Result<FileFacts, ScanError> {
        if file.path.starts_with("database/migrations/") {
            migrations::extract_migrations(file)
        } else if file.path.starts_with("routes/") {
            routes::extract_routes(file)
        } else {
            php::extract_php(file)
        }
    }
}
