use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::ScanError;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "vendor",
    "node_modules",
    "storage",
    "bootstrap/cache",
    "dist",
    "build",
    "target",
];

/// Walks `subdirs` under `root` and returns sorted relative POSIX paths matching `extensions`.
pub fn walk_files(
    root: &Path,
    subdirs: &[&str],
    extensions: &[&str],
    excluded_suffixes: &[&str],
) -> Result<Vec<String>, ScanError> {
    let mut found = BTreeSet::new();
    for subdir in subdirs {
        let start = if subdir.is_empty() || *subdir == "." {
            root.to_path_buf()
        } else {
            root.join(subdir)
        };
        let is_safe_dir = if subdir.is_empty() || *subdir == "." {
            start.is_dir()
        } else {
            fs::symlink_metadata(&start)
                .map(|meta| meta.file_type().is_dir())
                .unwrap_or(false)
        };
        if !is_safe_dir {
            continue;
        }
        visit_dir(root, &start, extensions, excluded_suffixes, &mut found)?;
    }
    Ok(found.into_iter().collect())
}

/// Returns `true` if any file matching `extensions` (and not `excluded_suffixes`) exists under `subdirs`.
pub(crate) fn has_matching_file(
    root: &Path,
    subdirs: &[&str],
    extensions: &[&str],
    excluded_suffixes: &[&str],
) -> bool {
    for subdir in subdirs {
        let start = if subdir.is_empty() || *subdir == "." {
            root.to_path_buf()
        } else {
            root.join(subdir)
        };
        let is_safe_dir = if subdir.is_empty() || *subdir == "." {
            start.is_dir()
        } else {
            fs::symlink_metadata(&start)
                .map(|meta| meta.file_type().is_dir())
                .unwrap_or(false)
        };
        if !is_safe_dir {
            continue;
        }
        if dir_has_matching_file(root, &start, extensions, excluded_suffixes) {
            return true;
        }
    }
    false
}

fn dir_has_matching_file(
    root: &Path,
    dir: &Path,
    extensions: &[&str],
    excluded_suffixes: &[&str],
) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let rel_posix = rel.to_string_lossy().replace('\\', "/");

        if file_type.is_dir() {
            if !should_skip_dir(&rel_posix)
                && dir_has_matching_file(root, &path, extensions, excluded_suffixes)
            {
                return true;
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        if excluded_suffixes
            .iter()
            .any(|suffix| rel_posix.ends_with(suffix))
        {
            continue;
        }
        let matches_ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                extensions
                    .iter()
                    .any(|wanted| ext.eq_ignore_ascii_case(wanted))
            });
        if matches_ext {
            return true;
        }
    }
    false
}

fn should_skip_dir(rel_posix: &str) -> bool {
    SKIP_DIRS.iter().any(|skip| {
        rel_posix == *skip
            || rel_posix.starts_with(&format!("{skip}/"))
            || rel_posix.ends_with(&format!("/{skip}"))
            || rel_posix.contains(&format!("/{skip}/"))
    })
}

fn visit_dir(
    root: &Path,
    dir: &Path,
    extensions: &[&str],
    excluded_suffixes: &[&str],
    found: &mut BTreeSet<String>,
) -> Result<(), ScanError> {
    let entries = fs::read_dir(dir).map_err(|err| ScanError::Io {
        path: Some(dir.display().to_string()),
        message: err.to_string(),
    })?;

    for entry in entries {
        let entry = entry.map_err(|err| ScanError::Io {
            path: Some(dir.display().to_string()),
            message: err.to_string(),
        })?;
        let file_type = entry.file_type().map_err(|err| ScanError::Io {
            path: Some(entry.path().display().to_string()),
            message: err.to_string(),
        })?;
        if file_type.is_symlink() {
            continue;
        }

        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap_or(&path);
        let rel_posix = rel.to_string_lossy().replace('\\', "/");

        if file_type.is_dir() {
            if !should_skip_dir(&rel_posix) {
                visit_dir(root, &path, extensions, excluded_suffixes, found)?;
            }
            continue;
        }

        if !file_type.is_file() {
            continue;
        }

        if excluded_suffixes
            .iter()
            .any(|suffix| rel_posix.ends_with(suffix))
        {
            continue;
        }

        let matches_ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                extensions
                    .iter()
                    .any(|wanted| ext.eq_ignore_ascii_case(wanted))
            });

        if matches_ext {
            found.insert(rel_posix);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock drift")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "archseam-walk-{prefix}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn write(&self, rel: &str, content: &str) {
            let target = self.path.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("create parent dir");
            }
            fs::write(target, content).expect("write temp file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn walks_matching_extensions_sorted_with_posix_paths() {
        let temp = TempDir::new("ext-posix");
        temp.write("app/Models/User.php", "<?php");
        temp.write("app/Http/Controllers/HomeController.PHP", "<?php");
        temp.write("app/README.md", "# ignore");
        temp.write("routes/web.php", "<?php");
        temp.write("routes/notes.txt", "ignore");

        let files = walk_files(&temp.path, &["routes", "app", "missing"], &["php"], &[])
            .expect("walk succeeds");

        assert_eq!(
            files,
            vec![
                "app/Http/Controllers/HomeController.PHP",
                "app/Models/User.php",
                "routes/web.php",
            ]
        );
        assert!(files.iter().all(|p| !p.contains('\\')));
    }

    #[test]
    fn skips_all_ignored_directories_including_nested() {
        let temp = TempDir::new("skip-dirs");
        // Kept files
        temp.write("app/Models/Post.php", "<?php");
        temp.write("bootstrap/app.php", "<?php");
        temp.write("app/vendor_custom/Helper.php", "<?php");

        // Ignored top-level and nested directories
        temp.write(".git/hooks/pre-commit.php", "<?php");
        temp.write("vendor/laravel/framework/App.php", "<?php");
        temp.write("node_modules/pkg/index.ts", "export {};");
        temp.write("storage/framework/views/compiled.php", "<?php");
        temp.write("bootstrap/cache/packages.php", "<?php");
        temp.write("dist/app.ts", "export {};");
        temp.write("build/app.ts", "export {};");
        temp.write("target/debug/gen.ts", "export {};");
        temp.write("resources/js/node_modules/dep/index.ts", "export {};");
        temp.write("app/vendor/nested.php", "<?php");
        temp.write("app/dist/out.ts", "export {};");
        temp.write("app/build/out.ts", "export {};");
        temp.write("app/target/out.ts", "export {};");
        temp.write("app/storage/tmp.php", "<?php");
        temp.write("app/.git/config.php", "<?php");

        let files = walk_files(&temp.path, &["."], &["php", "ts"], &[]).expect("walk succeeds");

        assert_eq!(
            files,
            vec![
                "app/Models/Post.php",
                "app/vendor_custom/Helper.php",
                "bootstrap/app.php",
            ]
        );
    }

    #[test]
    fn filters_excluded_suffixes_such_as_declaration_files() {
        let temp = TempDir::new("excluded-suffixes");
        temp.write("resources/js/app.ts", "export const x = 1;");
        temp.write("resources/js/types.d.ts", "export type X = string;");
        temp.write(
            "resources/js/components/Button.tsx",
            "export function Button() {}",
        );
        temp.write(
            "resources/js/components/Button.stories.tsx",
            "export default {};",
        );

        let files = walk_files(
            &temp.path,
            &["resources/js"],
            &["ts", "tsx"],
            &[".d.ts", ".stories.tsx"],
        )
        .expect("walk succeeds");

        assert_eq!(
            files,
            vec!["resources/js/app.ts", "resources/js/components/Button.tsx",]
        );
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinks_including_circular_directories() {
        use std::os::unix::fs::symlink;

        let temp = TempDir::new("symlinks");
        temp.write("app/Models/User.php", "<?php");

        let outside = TempDir::new("outside");
        outside.write("Secret.php", "<?php");

        // Symlinked file inside app/
        symlink(
            outside.path.join("Secret.php"),
            temp.path.join("app/SecretLink.php"),
        )
        .expect("create file symlink");
        // Circular directory symlink inside app/
        symlink(temp.path.join("app"), temp.path.join("app/loop"))
            .expect("create circular dir symlink");
        // Top-level symlinked subdir escaping root
        symlink(&outside.path, temp.path.join("routes")).expect("create subdir symlink");

        let files = walk_files(&temp.path, &["app", "routes"], &["php"], &[])
            .expect("walk skips symlinks without recursing");

        assert_eq!(files, vec!["app/Models/User.php"]);
    }
}
