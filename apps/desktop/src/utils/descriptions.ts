export type StructuralAlertCategory =
  | 'all'
  | 'lost_signal'
  | 'new_cycle'
  | 'cross_domain_edge'
  | 'edges';

export interface EdgeKindMeta {
  label: string;
  description: string;
}

export interface StructuralAlertMeta {
  label: string;
  summary: string;
  whyItMatters: string;
}

export const EDGE_KIND_DESCRIPTIONS: Record<string, EdgeKindMeta> = {
  route_action: {
    label: 'Route Action',
    description: 'HTTP route mapping an incoming URL endpoint to its controller or handler.',
  },
  type_hint: {
    label: 'Type Hint',
    description: 'Static type reference in a parameter, return value, or property declaration.',
  },
  dispatches_event: {
    label: 'Dispatches Event',
    description: 'Publish/subscribe link where a component emits a domain or application event.',
  },
  handles_event: {
    label: 'Handles Event',
    description: 'Subscriber or listener that reacts when a matching event is emitted.',
  },
  dispatches_job: {
    label: 'Dispatches Job',
    description: 'Asynchronous link that enqueues a background job or worker task.',
  },
  reads: {
    label: 'Reads',
    description: 'Data-access dependency where a component queries or loads a record or table.',
  },
  writes: {
    label: 'Writes',
    description: 'State-mutation dependency where a component inserts, updates, or deletes data.',
  },
  calls: {
    label: 'Calls',
    description: 'Direct function or method invocation between two components.',
  },
  imports: {
    label: 'Imports',
    description: 'Module-level import or dependency declaration bringing another unit into scope.',
  },
  extends: {
    label: 'Extends',
    description: 'Class inheritance relationship where a subtype inherits behavior from a base class.',
  },
  implements: {
    label: 'Implements',
    description: 'Contract fulfillment where a class implements an interface or abstract protocol.',
  },
};

export const INFERRED_EDGE_META: EdgeKindMeta = {
  label: 'Inferred',
  description:
    'Heuristic or indirect relationship detected from conventions rather than explicit syntax.',
};

function humanizeKind(kind: string): string {
  return kind
    .replace(/[_-]+/g, ' ')
    .trim()
    .replace(/\b\w/g, (ch) => ch.toUpperCase());
}

/** Returns a human-readable label and plain-language description for a graph edge kind. */
export function getEdgeKindMeta(kind: string): EdgeKindMeta {
  const known = EDGE_KIND_DESCRIPTIONS[kind];
  if (known) {
    return known;
  }
  const label = humanizeKind(kind) || kind;
  return {
    label,
    description: `Dependency relationship of type ${label} between two components.`,
  };
}

export const STRUCTURAL_ALERT_DESCRIPTIONS: Record<StructuralAlertCategory, StructuralAlertMeta> = {
  all: {
    label: 'All',
    summary: 'Shows every architectural regression and edge change detected against the base ref.',
    whyItMatters: 'Helps reviewers catch hidden structural risk before merging.',
  },
  lost_signal: {
    label: 'Lost Signal',
    summary:
      'Flags a removed runtime safety guard such as a database transaction, row lock, lifecycle hook, or after-commit callback.',
    whyItMatters: 'Dropping concurrency or transaction guards can cause race conditions or partial writes.',
  },
  new_cycle: {
    label: 'New Cycle',
    summary:
      'Detects a new circular dependency where two or more components depend on each other, breaking a Directed Acyclic Graph (DAG).',
    whyItMatters: 'Cycles cause tight coupling, harder unit testing, and cascading change risk.',
  },
  cross_domain_edge: {
    label: 'Cross-Domain',
    summary:
      'Reports a new dependency crossing between separate business domains or bounded contexts.',
    whyItMatters: 'Unintended cross-domain coupling makes modules harder to evolve or extract independently.',
  },
  edges: {
    label: 'Edges',
    summary: 'Lists added and removed dependency edges between components in this diff.',
    whyItMatters: 'Verifies that wiring changes match the intended design and blast radius.',
  },
};

/** Returns plain-language guidance for a structural diff alert category tab or badge. */
export function getStructuralAlertMeta(tab: StructuralAlertCategory): StructuralAlertMeta {
  return STRUCTURAL_ALERT_DESCRIPTIONS[tab];
}
