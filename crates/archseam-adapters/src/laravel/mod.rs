use std::path::Path;

use crate::walk::walk_files;
use crate::{Adapter, FileFacts, FileInput, ScanError};

pub(crate) mod migrations;
pub(crate) mod php;
pub(crate) mod routes;

const WATCH_PATHS: &[&str] = &[
    "app",
    "routes",
    "database/migrations",
    "database/seeders",
    "database/factories",
];

/// Static Tree-sitter adapter for PHP/Laravel applications.
pub struct LaravelAdapter;

impl Adapter for LaravelAdapter {
    fn name(&self) -> &'static str {
        "laravel"
    }

    fn supports(&self, project_root: &Path) -> bool {
        if project_root.join("artisan").is_file() {
            return true;
        }
        let Ok(raw) = std::fs::read_to_string(project_root.join("composer.json")) else {
            return false;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return false;
        };
        let requires_laravel = |section: &str| {
            json.get(section)
                .and_then(serde_json::Value::as_object)
                .is_some_and(|map| map.contains_key("laravel/framework"))
        };
        requires_laravel("require") || requires_laravel("require-dev")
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
    use archseam_core::Layer;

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
    fn supports_requires_artisan_or_laravel_framework_dependency() {
        let base =
            std::env::temp_dir().join(format!("archseam-laravel-supports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("create temp dir");

        assert!(!LaravelAdapter.supports(&base));

        // Plain PHP composer.json without laravel/framework must return false.
        std::fs::write(
            base.join("composer.json"),
            r#"{"name":"vendor/plain-php","require":{"php":"^8.2"}}"#,
        )
        .expect("write plain composer.json");
        assert!(!LaravelAdapter.supports(&base));

        // composer.json requiring laravel/framework must return true.
        std::fs::write(
            base.join("composer.json"),
            r#"{"name":"vendor/laravel-app","require":{"laravel/framework":"^11.0"}}"#,
        )
        .expect("write laravel composer.json");
        assert!(LaravelAdapter.supports(&base));

        // artisan file alone must return true.
        std::fs::remove_file(base.join("composer.json")).expect("remove composer.json");
        std::fs::write(base.join("artisan"), "<?php\n").expect("write artisan");
        assert!(LaravelAdapter.supports(&base));

        let _ = std::fs::remove_dir_all(&base);
    }
}
