use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use archseam_adapters::{scan_workspace, watch_paths, WorkspaceScanOptions};
use archseam_core::{ArchGraph, Confidence};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::{Mutex, RwLock};

use crate::state::{
    project_summary, LoadedWorkspace, WatchActivity, WatchNodeChange, WatchNodeChangeKind,
    WatchUpdatePayload,
};

/// Tauri event emitted after a debounced live file watch incremental rescan completes.
pub const WATCH_UPDATED_EVENT: &str = "archseam://workspace-updated";

/// Trailing quiet window used to coalesce burst file writes before rescanning.
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(250);

/// Maximum reverse-dependency depth inspected when computing Watch activity blast radius.
pub const WATCH_IMPACT_MAX_DEPTH: usize = 3;

const POLL_INTERVAL: Duration = Duration::from_millis(100);

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn outgoing_edge_signature(
    graph: &ArchGraph,
    node_id: &str,
) -> BTreeSet<(String, String, u8, Option<String>, Option<String>)> {
    graph
        .outgoing_edges(node_id)
        .into_iter()
        .map(|edge| {
            let confidence_rank = match edge.confidence {
                Confidence::Detected => 1,
                Confidence::Inferred => 0,
            };
            (
                edge.to.clone(),
                edge.kind.as_str().to_string(),
                confidence_rank,
                edge.label.clone(),
                edge.from_method.clone(),
            )
        })
        .collect()
}

/// Computes added, modified, and removed node deltas plus bounded reverse-impacted nodes
/// between `previous` and `next` graphs. Returns `None` when no node or outgoing edge changed.
pub fn compute_watch_activity(
    previous: &ArchGraph,
    next: &ArchGraph,
    timestamp_ms: u64,
) -> Option<WatchActivity> {
    let mut changes: Vec<WatchNodeChange> = Vec::new();
    let mut next_target_ids: Vec<&str> = Vec::new();
    let mut prev_target_ids: Vec<&str> = Vec::new();

    for next_node in next.nodes() {
        match previous.node(&next_node.id) {
            None => {
                next_target_ids.push(next_node.id.as_str());
                changes.push(WatchNodeChange {
                    id: next_node.id.clone(),
                    label: next_node.label.clone(),
                    change: WatchNodeChangeKind::Added,
                });
            }
            Some(prev_node) => {
                let node_changed = prev_node != next_node
                    || outgoing_edge_signature(previous, &next_node.id)
                        != outgoing_edge_signature(next, &next_node.id);
                if node_changed {
                    next_target_ids.push(next_node.id.as_str());
                    changes.push(WatchNodeChange {
                        id: next_node.id.clone(),
                        label: next_node.label.clone(),
                        change: WatchNodeChangeKind::Modified,
                    });
                }
            }
        }
    }

    for prev_node in previous.nodes() {
        if next.node(&prev_node.id).is_none() {
            prev_target_ids.push(prev_node.id.as_str());
            changes.push(WatchNodeChange {
                id: prev_node.id.clone(),
                label: prev_node.label.clone(),
                change: WatchNodeChangeKind::Removed,
            });
        }
    }

    if changes.is_empty() {
        return None;
    }

    let changed_ids: BTreeSet<&str> = changes.iter().map(|entry| entry.id.as_str()).collect();
    let mut impacted_set: BTreeSet<String> = BTreeSet::new();

    if !next_target_ids.is_empty() {
        for hits in next.impact(&next_target_ids, WATCH_IMPACT_MAX_DEPTH).into_values() {
            for hit in hits {
                if !changed_ids.contains(hit.node_id.as_str()) {
                    impacted_set.insert(hit.node_id);
                }
            }
        }
    }

    if !prev_target_ids.is_empty() {
        for hits in previous
            .impact(&prev_target_ids, WATCH_IMPACT_MAX_DEPTH)
            .into_values()
        {
            for hit in hits {
                if !changed_ids.contains(hit.node_id.as_str()) {
                    impacted_set.insert(hit.node_id);
                }
            }
        }
    }

    let impacted_node_ids: Vec<String> = impacted_set.into_iter().collect();
    let impacted_count = impacted_node_ids.len();

    Some(WatchActivity {
        timestamp_ms,
        changes,
        impacted_count,
        impacted_node_ids,
    })
}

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
    on_update: &(dyn Fn(WatchUpdatePayload) + Send),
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

    let activity = {
        let mut ws = workspace.blocking_write();
        if let Some(current) = ws
            .as_ref()
            .filter(|current| current.project_root == project_root)
        {
            let delta = compute_watch_activity(&current.graph, &loaded.graph, now_epoch_ms());
            *ws = Some(loaded);
            Some(delta)
        } else {
            None
        }
    };

    if let Some(activity) = activity {
        if !stop_flag.load(Ordering::SeqCst) {
            on_update(WatchUpdatePayload { summary, activity });
        }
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
    F: Fn(WatchUpdatePayload) + Send + 'static,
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

    fn test_node(id: &str, label: &str, layer: archseam_core::Layer, line: u32) -> archseam_core::Node {
        archseam_core::Node {
            id: id.into(),
            label: label.into(),
            layer,
            domain: Some("Orders".into()),
            file: Some(format!("app/{label}.php")),
            line: Some(line),
            signals: archseam_core::RuntimeSignals::default(),
            symbols: Vec::new(),
        }
    }

    fn test_edge(from: &str, to: &str, kind: archseam_core::EdgeKind) -> archseam_core::Edge {
        archseam_core::Edge {
            from: from.into(),
            to: to.into(),
            kind,
            confidence: Confidence::Detected,
            label: None,
            from_method: None,
            file: None,
            line: None,
        }
    }

    #[test]
    fn compute_watch_activity_returns_none_for_identical_graphs() {
        let mut graph = ArchGraph::new();
        graph.add_node(test_node("action:CreateOrder", "CreateOrder", archseam_core::Layer::Action, 10));
        graph.add_node(test_node("model:Order", "Order", archseam_core::Layer::Model, 5));
        graph.add_edge(test_edge(
            "action:CreateOrder",
            "model:Order",
            archseam_core::EdgeKind::Writes,
        ));

        let activity = compute_watch_activity(&graph, &graph, 1234);
        assert!(activity.is_none());
    }

    #[test]
    fn compute_watch_activity_detects_added_modified_removed_and_impacted_nodes() {
        use archseam_core::{EdgeKind, Layer};

        let mut prev = ArchGraph::new();
        prev.add_node(test_node("route:POST /orders", "POST /orders", Layer::Route, 1));
        prev.add_node(test_node("controller:OrderController", "OrderController", Layer::Controller, 10));
        prev.add_node(test_node("action:CreateOrder", "CreateOrder", Layer::Action, 20));
        prev.add_node(test_node("model:Order", "Order", Layer::Model, 30));
        prev.add_node(test_node("job:LegacySync", "LegacySync", Layer::Job, 40));
        prev.add_edge(test_edge("route:POST /orders", "controller:OrderController", EdgeKind::RouteAction));
        prev.add_edge(test_edge("controller:OrderController", "action:CreateOrder", EdgeKind::Calls));
        prev.add_edge(test_edge("action:CreateOrder", "model:Order", EdgeKind::Writes));

        let mut next = ArchGraph::new();
        next.add_node(test_node("route:POST /orders", "POST /orders", Layer::Route, 1));
        next.add_node(test_node("controller:OrderController", "OrderController", Layer::Controller, 10));
        // Modified via line change
        next.add_node(test_node("action:CreateOrder", "CreateOrder", Layer::Action, 25));
        next.add_node(test_node("model:Order", "Order", Layer::Model, 30));
        // Added node
        next.add_node(test_node("event:OrderCreated", "OrderCreated", Layer::Event, 50));
        // Removed: job:LegacySync
        next.add_edge(test_edge("route:POST /orders", "controller:OrderController", EdgeKind::RouteAction));
        next.add_edge(test_edge("controller:OrderController", "action:CreateOrder", EdgeKind::Calls));
        next.add_edge(test_edge("action:CreateOrder", "model:Order", EdgeKind::Writes));
        next.add_edge(test_edge("action:CreateOrder", "event:OrderCreated", EdgeKind::DispatchesEvent));

        let activity = compute_watch_activity(&prev, &next, 9999)
            .expect("expected watch activity delta");
        assert_eq!(activity.timestamp_ms, 9999);
        assert_eq!(
            activity.changes,
            vec![
                WatchNodeChange {
                    id: "action:CreateOrder".into(),
                    label: "CreateOrder".into(),
                    change: WatchNodeChangeKind::Modified,
                },
                WatchNodeChange {
                    id: "event:OrderCreated".into(),
                    label: "OrderCreated".into(),
                    change: WatchNodeChangeKind::Added,
                },
                WatchNodeChange {
                    id: "job:LegacySync".into(),
                    label: "LegacySync".into(),
                    change: WatchNodeChangeKind::Removed,
                },
            ]
        );
        // Reverse dependents of CreateOrder (Controller, Route) excluding changed nodes themselves
        assert_eq!(activity.impacted_count, 2);
        assert_eq!(
            activity.impacted_node_ids,
            vec![
                "controller:OrderController".to_string(),
                "route:POST /orders".to_string(),
            ]
        );
    }

    #[test]
    fn compute_watch_activity_marks_node_modified_when_outgoing_edge_changes() {
        use archseam_core::{EdgeKind, Layer};

        let mut prev = ArchGraph::new();
        prev.add_node(test_node("action:Pay", "Pay", Layer::Action, 10));
        prev.add_node(test_node("model:Payment", "Payment", Layer::Model, 20));
        prev.add_edge(test_edge("action:Pay", "model:Payment", EdgeKind::Reads));

        let mut next = ArchGraph::new();
        next.add_node(test_node("action:Pay", "Pay", Layer::Action, 10));
        next.add_node(test_node("model:Payment", "Payment", Layer::Model, 20));
        next.add_edge(test_edge("action:Pay", "model:Payment", EdgeKind::Writes));

        let activity = compute_watch_activity(&prev, &next, 42)
            .expect("outgoing edge kind change should mark source node modified");
        assert_eq!(activity.changes.len(), 1);
        assert_eq!(activity.changes[0].id, "action:Pay");
        assert_eq!(activity.changes[0].change, WatchNodeChangeKind::Modified);
        assert_eq!(activity.impacted_count, 0);
    }
}
