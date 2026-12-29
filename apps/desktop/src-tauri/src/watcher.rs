use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use archseam_adapters::{scan_workspace, watch_paths, WorkspaceScanOptions};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{Mutex, RwLock};

use crate::state::{project_summary, LoadedWorkspace, ProjectSummary};

/// Tauri event emitted after a debounced live file watch incremental rescan completes.
pub const WATCH_UPDATED_EVENT: &str = "archseam://workspace-updated";

/// Trailing quiet window used to coalesce burst file writes before rescanning.
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(250);

const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Returns true for cache or VCS paths that must never trigger a watch rescan.
pub fn is_ignored_watch_path(path: &Path) -> bool {
    path.components().any(|component| {
        matches!(
            component,
            Component::Normal(name) if name == ".archseam" || name == ".archlens" || name == ".git"
        )
    })
}

/// Returns true when a filesystem event represents a relevant non-cache mutation.
pub fn should_rescan_event(event: &Event) -> bool {
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    if event.paths.is_empty() {
        return true;
    }
    event.paths.iter().any(|path| !is_ignored_watch_path(path))
}

/// Active background file watcher handle that stops cleanly when dropped.
pub struct WatchHandle {
    project_root: PathBuf,
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl WatchHandle {
    /// Returns the canonical repository root being watched.
    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Signals the background watcher thread to exit and waits for it to stop.
    pub fn stop(mut self) {
        self.stop_internal();
    }

    fn stop_internal(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WatchHandle {
    fn drop(&mut self) {
        self.stop_internal();
    }
}

fn rescan_and_notify(
    project_root: &Path,
    workspace: &RwLock<Option<LoadedWorkspace>>,
    scan_lock: &Mutex<()>,
    stop_flag: &AtomicBool,
    on_update: &(dyn Fn(ProjectSummary) + Send),
) {
    let _guard = scan_lock.blocking_lock();
    if stop_flag.load(Ordering::SeqCst) {
        return;
    }

    let options = WorkspaceScanOptions {
        no_scan: false,
        force_full: false,
        cache_path: None,
    };
    let scan_result = match scan_workspace(project_root, &options) {
        Ok(result) => result,
        Err(err) => {
            eprintln!("[watch] rescan failed for {}: {err}", project_root.display());
            return;
        }
    };

    if stop_flag.load(Ordering::SeqCst) {
        return;
    }

    let loaded = LoadedWorkspace {
        project_root: project_root.to_path_buf(),
        graph: scan_result.graph,
        diagnostics: scan_result.diagnostics,
        cache_path: scan_result.cache_path,
        from_cache: scan_result.from_cache,
        updated_files: scan_result.updated_files,
        removed_files: scan_result.removed_files,
        reused_files: scan_result.reused_files,
    };
    let summary = project_summary(&loaded);

    let updated = {
        let mut ws = workspace.blocking_write();
        if ws
            .as_ref()
            .is_some_and(|current| current.project_root == project_root)
        {
            *ws = Some(loaded);
            true
        } else {
            false
        }
    };

    if updated && !stop_flag.load(Ordering::SeqCst) {
        on_update(summary);
    }
}

/// Starts a debounced recursive watcher over adapter watch paths for `project_root`.
pub fn start_watcher<F>(
    project_root: PathBuf,
    workspace: Arc<RwLock<Option<LoadedWorkspace>>>,
    scan_lock: Arc<Mutex<()>>,
    on_update: F,
) -> Result<WatchHandle, String>
where
    F: Fn(ProjectSummary) + Send + 'static,
{
    let paths = watch_paths(&project_root);
    let (tx, rx) = mpsc::channel();
    let mut watcher = RecommendedWatcher::new(tx, notify::Config::default())
        .map_err(|err| format!("failed to initialize file watcher: {err}"))?;

    for path in &paths {
        watcher
            .watch(path, RecursiveMode::Recursive)
            .map_err(|err| format!("failed to watch {}: {err}", path.display()))?;
    }

    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop_flag);
    let thread_root = project_root.clone();

    let join_handle = thread::Builder::new()
        .name("archseam-desktop-watch".to_string())
        .spawn(move || {
            // Keep `watcher` alive for the lifetime of this thread.
            let _watcher = watcher;

            while !thread_stop.load(Ordering::SeqCst) {
                match rx.recv_timeout(POLL_INTERVAL) {
                    Ok(Ok(event)) => {
                        if !should_rescan_event(&event) {
                            continue;
                        }
                        let mut deadline = Instant::now() + WATCH_DEBOUNCE;
                        let mut disconnected = false;
                        while !thread_stop.load(Ordering::SeqCst) {
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            if remaining.is_zero() {
                                break;
                            }
                            let wait = remaining.min(POLL_INTERVAL);
                            match rx.recv_timeout(wait) {
                                Ok(Ok(next_event)) => {
                                    if should_rescan_event(&next_event) {
                                        deadline = Instant::now() + WATCH_DEBOUNCE;
                                    }
                                }
                                Ok(Err(err)) => {
                                    eprintln!("[watch] watcher error: {err}");
                                }
                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                    if Instant::now() >= deadline {
                                        break;
                                    }
                                }
                                Err(mpsc::RecvTimeoutError::Disconnected) => {
                                    disconnected = true;
                                    break;
                                }
                            }
                        }

                        if thread_stop.load(Ordering::SeqCst) {
                            break;
                        }

                        rescan_and_notify(
                            &thread_root,
                            &workspace,
                            &scan_lock,
                            &thread_stop,
                            &on_update,
                        );

                        if disconnected {
                            break;
                        }
                    }
                    Ok(Err(err)) => {
                        eprintln!("[watch] watcher error: {err}");
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .map_err(|err| format!("failed to spawn file watcher thread: {err}"))?;

    Ok(WatchHandle {
        project_root,
        stop_flag,
        join_handle: Some(join_handle),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind, RemoveKind};

    #[test]
    fn should_rescan_event_ignores_access_events() {
        let event = Event::new(EventKind::Access(AccessKind::Read))
            .add_path(PathBuf::from("/repo/app/Models/Order.php"));
        assert!(!should_rescan_event(&event));
    }

    #[test]
    fn should_rescan_event_ignores_cache_and_git_paths() {
        let cache_event = Event::new(EventKind::Modify(ModifyKind::Data(
            notify::event::DataChange::Content,
        )))
        .add_path(PathBuf::from("/repo/.archseam/graph.db"));
        assert!(!should_rescan_event(&cache_event));

        let legacy_cache_event = Event::new(EventKind::Create(CreateKind::File))
            .add_path(PathBuf::from("/repo/.archlens/graph.db-wal"));
        assert!(!should_rescan_event(&legacy_cache_event));

        let git_event = Event::new(EventKind::Modify(ModifyKind::Any))
            .add_path(PathBuf::from("/repo/.git/index.lock"));
        assert!(!should_rescan_event(&git_event));
    }

    #[test]
    fn should_rescan_event_accepts_source_mutations_and_mixed_batches() {
        let modify = Event::new(EventKind::Modify(ModifyKind::Data(
            notify::event::DataChange::Content,
        )))
        .add_path(PathBuf::from("/repo/app/Models/Order.php"));
        assert!(should_rescan_event(&modify));

        let remove = Event::new(EventKind::Remove(RemoveKind::File))
            .add_path(PathBuf::from("/repo/src/pages/Orders.tsx"));
        assert!(should_rescan_event(&remove));

        let mixed = Event::new(EventKind::Modify(ModifyKind::Any))
            .add_path(PathBuf::from("/repo/.archseam/graph.db"))
            .add_path(PathBuf::from("/repo/app/Actions/CreateOrder.php"));
        assert!(should_rescan_event(&mixed));

        let pathless = Event::new(EventKind::Any);
        assert!(should_rescan_event(&pathless));
    }
}
