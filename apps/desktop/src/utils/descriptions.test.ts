import { describe, expect, it } from 'vitest';
import {
  EDGE_KIND_DESCRIPTIONS,
  INFERRED_EDGE_META,
  getEdgeKindMeta,
  getStructuralAlertMeta,
} from './descriptions';

const ALL_CORE_EDGE_KINDS = [
  'route_action',
  'type_hint',
  'dispatches_event',
  'handles_event',
  'dispatches_job',
  'reads',
  'writes',
  'calls',
  'imports',
  'extends',
  'implements',
] as const;

describe('descriptions', () => {
  it('provides human-readable labels and descriptions for every core edge kind', () => {
    for (const kind of ALL_CORE_EDGE_KINDS) {
      const meta = getEdgeKindMeta(kind);
      expect(EDGE_KIND_DESCRIPTIONS[kind]).toBeDefined();
      expect(meta.label).not.toContain('_');
      expect(meta.description.length).toBeGreaterThan(20);
    }
    expect(INFERRED_EDGE_META.label).toBe('Inferred');
    expect(INFERRED_EDGE_META.description).toMatch(/heuristic|indirect/i);
  });

  it('formats unknown custom edge kinds gracefully', () => {
    const custom = getEdgeKindMeta('custom_bridge');
    expect(custom.label).toBe('Custom Bridge');
    expect(custom.description.length).toBeGreaterThan(10);
  });

  it('provides industry-standard guidance for every structural alert category', () => {
    expect(getStructuralAlertMeta('new_cycle').whyItMatters).toMatch(/circular dependency|DAG|cycle/i);
    expect(getStructuralAlertMeta('cross_domain_edge').summary).toMatch(/bounded|domain|coupling/i);
    expect(getStructuralAlertMeta('lost_signal').summary).toMatch(/guard|transaction|safety/i);
    expect(getStructuralAlertMeta('edges').summary).toMatch(/added|removed/i);
    expect(getStructuralAlertMeta('all').summary.length).toBeGreaterThan(15);
  });
});
