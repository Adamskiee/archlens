import type { WatchActivity } from '../api/tauri';

export const MAX_WATCH_ACTIVITY_ENTRIES = 10;
export const WATCH_PULSE_DURATION_MS = 8_000;

/** Records a new watch activity batch at the front of the list, capped at `maxEntries`. */
export function recordWatchActivity(
  entries: readonly WatchActivity[],
  activity: WatchActivity | null | undefined,
  maxEntries: number = MAX_WATCH_ACTIVITY_ENTRIES,
): WatchActivity[] {
  if (!activity || activity.changes.length === 0 || maxEntries <= 0) {
    return [...entries];
  }
  return [activity, ...entries].slice(0, maxEntries);
}

/** Formats a compact relative age string such as `just now`, `12s ago`, `3m ago`, or `2h ago`. */
export function formatRelativeAge(timestampMs: number, nowMs: number = Date.now()): string {
  const diffSeconds = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSeconds < 2) {
    return 'just now';
  }
  if (diffSeconds < 60) {
    return `${diffSeconds}s ago`;
  }
  const diffMinutes = Math.floor(diffSeconds / 60);
  if (diffMinutes < 60) {
    return `${diffMinutes}m ago`;
  }
  const diffHours = Math.floor(diffMinutes / 60);
  return `${diffHours}h ago`;
}

/** Formats a single watch activity batch into a concise summary string. */
export function formatWatchActivitySummary(
  activity: WatchActivity,
  nowMs: number = Date.now(),
): string {
  const age = formatRelativeAge(activity.timestamp_ms, nowMs);
  const first = activity.changes[0];
  let changeText: string;

  if (!first) {
    changeText = 'No node changes';
  } else if (activity.changes.length === 1) {
    changeText = `${first.label} ${first.change}`;
  } else {
    const remaining = activity.changes.length - 1;
    changeText = `${first.label} ${first.change} (+${remaining} more)`;
  }

  if (activity.impacted_count > 0) {
    const noun = activity.impacted_count === 1 ? 'dependent' : 'dependents';
    return `${age}: ${changeText} · ${activity.impacted_count} ${noun} impacted`;
  }
  return `${age}: ${changeText}`;
}

/** Adds added and modified node IDs from a watch activity batch into the pulse expiration map. */
export function recordPulsingNodes(
  current: Readonly<Record<string, number>>,
  activity: WatchActivity | null | undefined,
  nowMs: number = Date.now(),
  durationMs: number = WATCH_PULSE_DURATION_MS,
): Record<string, number> {
  const next = pruneExpiredPulses(current, nowMs);
  if (!activity) {
    return next;
  }
  const expiresAt = nowMs + durationMs;
  for (const entry of activity.changes) {
    if (entry.change !== 'removed') {
      next[entry.id] = expiresAt;
    }
  }
  return next;
}

/** Removes pulsing node entries whose expiration timestamp has passed. */
export function pruneExpiredPulses(
  current: Readonly<Record<string, number>>,
  nowMs: number = Date.now(),
): Record<string, number> {
  const next: Record<string, number> = {};
  for (const [nodeId, expiresAt] of Object.entries(current)) {
    if (expiresAt > nowMs) {
      next[nodeId] = expiresAt;
    }
  }
  return next;
}

/**
 * Returns the set of node IDs that should currently show the recently-modified indicator.
 * When `prefersReducedMotion` is true, returns an empty set so animated pulse classes are skipped.
 */
export function getActivePulsingNodeIds(
  pulses: Readonly<Record<string, number>>,
  nowMs: number = Date.now(),
  prefersReducedMotion: boolean = false,
): Set<string> {
  const active = new Set<string>();
  if (prefersReducedMotion) {
    return active;
  }
  for (const [nodeId, expiresAt] of Object.entries(pulses)) {
    if (expiresAt > nowMs) {
      active.add(nodeId);
    }
  }
  return active;
}
