import { readFileSync } from 'node:fs';

const FIXTURE_PATH = new URL('./fixtures/sample-workspace.json', import.meta.url);
const RAW_FIXTURE = JSON.parse(readFileSync(FIXTURE_PATH, 'utf8'));

const ORDER_SERVICE_ID = 'class:App\\Domains\\Orders\\OrderCheckoutService';
const ORDER_CONTROLLER_ID = 'class:App\\Http\\Controllers\\OrderController';
const BILLING_CHARGE_ID = 'class:App\\Domains\\Billing\\PaymentChargeService';
const INVENTORY_SERVICE_ID = 'class:App\\Domains\\Inventory\\StockReservationService';
const NOTIFICATIONS_LISTENER_ID = 'class:App\\Listeners\\OrderConfirmationListener';

export const SAMPLE_PROJECT_ROOT = RAW_FIXTURE.project_summary.project_root;

export const SAMPLE_PROJECT_SUMMARY = RAW_FIXTURE.project_summary;

export const SAMPLE_COLLAPSED_VIEW = RAW_FIXTURE.collapsed_view;

export const SAMPLE_CLUSTERS = RAW_FIXTURE.collapsed_view.clusters.map(
  ({ expanded: _expanded, ...cluster }) => cluster,
);

export const SAMPLE_NODES = RAW_FIXTURE.graph.nodes.map((node) => ({
  ...node,
  parent_cluster_id: RAW_FIXTURE.node_details[node.id]?.parent_cluster_id ?? '',
  symbols: node.symbols ?? [],
}));

export const SAMPLE_EDGES = RAW_FIXTURE.graph.edges;

export const SAMPLE_NODE_DETAILS = RAW_FIXTURE.node_details;

export const SAMPLE_DIAGNOSTICS = RAW_FIXTURE.diagnostics;

export const SAMPLE_SOURCE_SNIPPETS = RAW_FIXTURE.source_snippets;

export const SAMPLE_WORKTREES = [
  {
    path: SAMPLE_PROJECT_ROOT,
    branch: 'main',
    is_current: true,
    is_main: true,
    dirty_count: 2,
    is_bare: false,
    is_detached: false,
  },
  {
    path: '/workspace/acme-commerce-refunds',
    branch: 'feat/partial-refunds',
    is_current: false,
    is_main: false,
    dirty_count: 0,
    is_bare: false,
    is_detached: false,
  },
];

export const SAMPLE_GIT_DIFF_OVERLAY = {
  base_ref: 'main',
  diff_mode: 'uncommitted',
  merge_base: 'a1b2c3d4',
  changed_files: {
    'app/Domains/Orders/OrderCheckoutService.php': 'modified',
    'app/Domains/Billing/PaymentChargeService.php': 'modified',
  },
  added_node_ids: [],
  modified_node_ids: [ORDER_SERVICE_ID, BILLING_CHARGE_ID],
  impacted_node_ids: [ORDER_CONTROLLER_ID, INVENTORY_SERVICE_ID, NOTIFICATIONS_LISTENER_ID],
  removed_files: [],
  deleted_node_ids: [],
  deleted_nodes: [],
  node_diff_spans: {
    [ORDER_SERVICE_ID]: {
      changed_methods: ['placeOrder'],
      outside_method_lines: [],
      has_outside_method_changes: false,
    },
    [BILLING_CHARGE_ID]: {
      changed_methods: ['capture'],
      outside_method_lines: [],
      has_outside_method_changes: false,
    },
  },
  summary: {
    added_nodes: 0,
    modified_nodes: 2,
    impacted_nodes: 3,
    changed_files: 2,
    removed_files: 0,
    deleted_nodes: 0,
  },
  cluster_counts: {
    'domain:orders': { added: 0, modified: 1, impacted: 1 },
    'domain:billing': { added: 0, modified: 1, impacted: 0 },
    'domain:inventory': { added: 0, modified: 0, impacted: 1 },
    'domain:notifications': { added: 0, modified: 0, impacted: 1 },
  },
};

export const SAMPLE_STRUCTURAL_DIFF = {
  base_ref: 'main',
  diff_mode: 'uncommitted',
  merge_base: 'a1b2c3d4',
  diff: {
    nodes: { added: [], removed: [], modified: [] },
    edges: { added: [], removed: [], modified: [] },
    summary: {
      added_nodes: 0,
      removed_nodes: 0,
      modified_nodes: 2,
      added_edges: 0,
      removed_edges: 0,
      modified_edges: 0,
      by_layer: { service: { added: 0, removed: 0, modified: 2 } },
      by_domain: {
        Orders: { added: 0, removed: 0, modified: 1 },
        Billing: { added: 0, removed: 0, modified: 1 },
      },
      by_edge_kind: {},
    },
  },
  alerts: [
    {
      id: 'alert:cross-domain:orders-billing',
      kind: 'cross_domain_edge',
      severity: 'warning',
      title: 'Cross-domain call in Orders -> Billing',
      message:
        'OrderCheckoutService::placeOrder depends on PaymentChargeService inside transaction.',
      node_ids: [ORDER_SERVICE_ID, BILLING_CHARGE_ID],
      edge_refs: [`${ORDER_SERVICE_ID}->${BILLING_CHARGE_ID}`],
      signal_field: null,
    },
  ],
  alert_counts: {
    total: 1,
    critical: 0,
    warning: 1,
    lost_signals: 0,
    new_cycles: 0,
    cross_domain_edges: 1,
  },
  base_diagnostics: [],
};

export const SAMPLE_GIT_DIFF_HUNKS = {
  'app/Domains/Orders/OrderCheckoutService.php': [
    '@@ -19,8 +19,10 @@ final class OrderCheckoutService',
    '     public function placeOrder(Order $order): Order',
    '     {',
    '         return DB::transaction(function () use ($order) {',
    '+            $this->stock->reserve($order);',
    '             $order = Order::query()->lockForUpdate()->findOrFail($order->id);',
    '             $this->payments->authorize($order);',
  ].join('\n'),
};

export function createSampleMockData() {
  return {
    projectSummary: SAMPLE_PROJECT_SUMMARY,
    collapsedView: SAMPLE_COLLAPSED_VIEW,
    clusters: SAMPLE_CLUSTERS,
    nodes: SAMPLE_NODES,
    edges: SAMPLE_EDGES,
    nodeDetails: SAMPLE_NODE_DETAILS,
    diagnostics: SAMPLE_DIAGNOSTICS,
    worktrees: SAMPLE_WORKTREES,
    gitDiffOverlay: SAMPLE_GIT_DIFF_OVERLAY,
    structuralDiff: SAMPLE_STRUCTURAL_DIFF,
    sourceSnippets: SAMPLE_SOURCE_SNIPPETS,
    gitDiffHunks: SAMPLE_GIT_DIFF_HUNKS,
  };
}
