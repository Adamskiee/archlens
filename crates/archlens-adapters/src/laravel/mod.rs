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
            let mut route_facts = routes::extract_routes(file)?;
            let (tree, _) = php::parse_php(&file.path, &file.content)?;
            if php::has_type_declaration(tree.root_node()) {
                let php_facts = php::extract_php(file)?;
                merge_file_facts(&mut route_facts, php_facts);
            }
            Ok(route_facts)
        } else {
            php::extract_php(file)
        }
    }
}

fn merge_file_facts(dst: &mut FileFacts, src: FileFacts) {
    dst.nodes.extend(src.nodes);
    dst.edges.extend(src.edges);
    dst.link_refs.extend(src.link_refs);
    for diag in src.diagnostics {
        let already_present = dst.diagnostics.iter().any(|existing| {
            existing.severity == diag.severity
                && existing.adapter == diag.adapter
                && existing.path == diag.path
                && existing.message == diag.message
        });
        if !already_present {
            dst.diagnostics.push(diag);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute_content_hash;
    use archlens_core::Layer;

    #[test]
    fn route_file_with_class_declaration_extracts_both_routes_and_classes() {
        let src = r#"<?php
use Illuminate\Support\Facades\Route;

class InlineRouteController
{
    public function index()
    {
        return null;
    }
}

Route::get('/inline', [InlineRouteController::class, 'index']);
"#;
        let file = FileInput {
            path: "routes/web.php".to_string(),
            content: src.to_string(),
            content_hash: compute_content_hash(src),
        };

        let facts = LaravelAdapter
            .extract_file(Path::new("."), &file)
            .expect("extract route file with class");

        assert!(facts
            .nodes
            .iter()
            .any(|n| n.id == "route:GET /inline" && n.layer == Layer::Route));
        assert!(facts
            .nodes
            .iter()
            .any(|n| n.id == "class:InlineRouteController" && n.layer == Layer::Controller));
    }

    #[test]
    fn route_file_with_class_and_syntax_error_deduplicates_warning() {
        let src = r#"<?php
use Illuminate\Support\Facades\Route;

class BrokenRouteController {
    public function (
}

Route::get('/broken', [BrokenRouteController::class, 'index']);
"#;
        let file = FileInput {
            path: "routes/web.php".to_string(),
            content: src.to_string(),
            content_hash: compute_content_hash(src),
        };

        let facts = LaravelAdapter
            .extract_file(Path::new("."), &file)
            .expect("extract malformed route file with class");

        assert_eq!(facts.diagnostics.len(), 1);
    }

    #[test]
    fn supports_returns_false_for_empty_dir_and_true_for_non_laravel_composer_json() {
        let base =
            std::env::temp_dir().join(format!("archlens-laravel-supports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp dir");

        assert!(!LaravelAdapter.supports(&base));

        // Current behavior: any composer.json triggers LaravelAdapter::supports()
        // even when it does not require laravel/framework or have an artisan file.
        std::fs::write(
            base.join("composer.json"),
            r#"{"name":"vendor/plain-php","require":{"php":"^8.2"}}"#,
        )
        .expect("write composer.json");
        assert!(LaravelAdapter.supports(&base));

        let _ = std::fs::remove_dir_all(&base);
    }
}
