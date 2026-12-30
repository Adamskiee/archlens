import { describe, expect, it } from 'vitest';
import type { WatchActivity } from '../api/tauri';
import {
  formatRelativeAge,
  formatWatchActivitySummary,
  getActivePulsingNodeIds,
  MAX_WATCH_ACTIVITY_ENTRIES,
  pruneExpiredPulses,
  recordPulsingNodes,
  recordWatchActivity,
  WATCH_PULSE_DURATION_MS,
} from './watchActivity';

function makeActivity(
  overrides: Partial<WatchActivity> = {},
): WatchActivity {
  return {
    timestamp_ms: 1_000_000,
    changes: [{ id: 'action:CreateOrder', label: 'CreateOrder', change: 'modified' }],
    impacted_count: 3,
    impacted_node_ids: ['route:POST /orders', 'controller:OrderController', 'page:Checkout'],
    ...overrides,
  };
}

describe('watchActivity helpers', () => {
  it('prepends new activity batches and caps list at MAX_WATCH_ACTIVITY_ENTRIES', () => {
    let entries: WatchActivity[] = [];
    for (let i = 0; i < MAX_WATCH_ACTIVITY_ENTRIES + 4; i += 1) {
      entries = recordWatchActivity(
        entries,
        makeActivity({
          timestamp_ms: 1000 + i,
          changes: [{ id: `node:${i}`, label: `Node${i}`, change: 'modified' }],
        }),
      );
    }

    expect(entries).toHaveLength(MAX_WATCH_ACTIVITY_ENTRIES);
    expect(entries[0].changes[0].id).toBe(`node:${MAX_WATCH_ACTIVITY_ENTRIES + 3}`);
    expect(entries[entries.length - 1].changes[0].id).toBe('node:4');
  });

  it('ignores null, undefined, and empty activity batches', () => {
    const initial = [makeActivity()];
    expect(recordWatchActivity(initial, null)).toEqual(initial);
    expect(recordWatchActivity(initial, undefined)).toEqual(initial);
    expect(recordWatchActivity(initial, makeActivity({ changes: [] }))).toEqual(initial);
  });

  it('formats relative ages and activity summaries clearly', () => {
    const now = 1_012_000;
    expect(formatRelativeAge(now - 500, now)).toBe('just now');
    expect(formatRelativeAge(now - 12_000, now)).toBe('12s ago');
    expect(formatRelativeAge(now - 180_000, now)).toBe('3m ago');
    expect(formatRelativeAge(now - 7_200_000, now)).toBe('2h ago');

    expect(formatWatchActivitySummary(makeActivity({ timestamp_ms: now - 12_000 }), now)).toBe(
      '12s ago: CreateOrder modified · 3 dependents impacted',
    );

    const singleDependent = makeActivity({
      timestamp_ms: now - 5_000,
      impacted_count: 1,
      changes: [{ id: 'model:Order', label: 'Order', change: 'added' }],
    });
    expect(formatWatchActivitySummary(singleDependent, now)).toBe(
      '5s ago: Order added · 1 dependent impacted',
    );

    const multipleChangesNoImpact = makeActivity({
      timestamp_ms: now - 10_000,
      impacted_count: 0,
      changes: [
        { id: 'action:Pay', label: 'Pay', change: 'modified' },
        { id: 'job:OldSync', label: 'OldSync', change: 'removed' },
      ],
    });
    expect(formatWatchActivitySummary(multipleChangesNoImpact, now)).toBe(
      '10s ago: Pay modified (+1 more)',
    );
  });

  it('tracks pulsing nodes for added/modified only and expires them after window', () => {
    const now = 50_000;
    const activity = makeActivity({
      changes: [
        { id: 'action:CreateOrder', label: 'CreateOrder', change: 'modified' },
        { id: 'event:OrderCreated', label: 'OrderCreated', change: 'added' },
        { id: 'job:LegacySync', label: 'LegacySync', change: 'removed' },
      ],
    });

    const pulses = recordPulsingNodes({}, activity, now);
    expect(pulses).toEqual({
      'action:CreateOrder': now + WATCH_PULSE_DURATION_MS,
      'event:OrderCreated': now + WATCH_PULSE_DURATION_MS,
    });

    const activeMidWindow = getActivePulsingNodeIds(pulses, now + 2_000, false);
    expect(Array.from(activeMidWindow)).toEqual(['action:CreateOrder', 'event:OrderCreated']);

    const afterExpiry = pruneExpiredPulses(pulses, now + WATCH_PULSE_DURATION_MS);
    expect(afterExpiry).toEqual({});
    expect(getActivePulsingNodeIds(pulses, now + WATCH_PULSE_DURATION_MS, false).size).toBe(0);
  });

  it('skips pulsing node IDs when prefersReducedMotion is true', () => {
    const now = 10_000;
    const pulses = recordPulsingNodes({}, makeActivity(), now);
    const active = getActivePulsingNodeIds(pulses, now + 500, true);
    expect(active.size).toBe(0);
  });
});
