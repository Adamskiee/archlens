import { isValidElement, type ReactElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { PrReviewResult, PullRequestSummary } from '../api/tauri';

const mockListGitHubPrs = vi.fn<() => Promise<PullRequestSummary[]>>();
const mockLoadGitHubPrReview = vi.fn<(prNumber: number) => Promise<PrReviewResult>>();
const mockGetPrReviewMarkdown = vi.fn<(prNumber: number) => Promise<string>>();
const mockPostGitHubPrComment = vi.fn<(prNumber: number, body: string) => Promise<string>>();
const mockWriteText = vi.fn<(text: string) => Promise<void>>();

vi.mock('../api/tauri', () => ({
  listGitHubPrs: () => mockListGitHubPrs(),
  loadGitHubPrReview: (prNumber: number) => mockLoadGitHubPrReview(prNumber),
  getPrReviewMarkdown: (prNumber: number) => mockGetPrReviewMarkdown(prNumber),
  postGitHubPrComment: (prNumber: number, body: string) => mockPostGitHubPrComment(prNumber, body),
}));

vi.mock('@tauri-apps/plugin-clipboard-manager', () => ({
  writeText: (text: string) => mockWriteText(text),
}));

function makePr(overrides?: Partial<PullRequestSummary>): PullRequestSummary {
  return {
    number: 42,
    title: 'Refactor checkout locking',
    author: 'octocat',
    state: 'OPEN',
    base_ref: 'main',
    head_ref: 'feat/checkout-lock',
    base_sha: '1111111',
    head_sha: '2222222',
    url: 'https://github.com/org/repo/pull/42',
    is_draft: false,
    ...overrides,
  };
}

function makeReview(overrides?: Partial<PrReviewResult>): PrReviewResult {
  return {
    pr: makePr(),
    merge_base: 'abcdef1234567',
    overlay: {
      base_ref: 'main',
      diff_mode: 'merge_base',
      merge_base: 'abcdef1234567',
      changed_files: {},
      added_node_ids: ['n1'],
      modified_node_ids: ['n2', 'n3'],
      impacted_node_ids: ['n4', 'n5', 'n6', 'n7'],
      removed_files: ['app/OldService.php'],
      deleted_node_ids: ['del:app/OldService.php'],
      deleted_nodes: [
        {
          id: 'del:app/OldService.php',
          file: 'app/OldService.php',
          label: 'OldService',
          domain: 'checkout',
        },
      ],
      summary: {
        added_nodes: 1,
        modified_nodes: 2,
        impacted_nodes: 4,
        changed_files: 3,
        removed_files: 1,
        deleted_nodes: 1,
      },
      cluster_counts: {},
    },
    cluster_counts: {},
    diff: {
      nodes: { added: [], removed: [], modified: [] },
      edges: { added: [], removed: [], modified: [] },
      summary: {
        added_nodes: 1,
        removed_nodes: 1,
        modified_nodes: 2,
        added_edges: 0,
        removed_edges: 0,
        modified_edges: 0,
        by_layer: {},
        by_domain: {},
        by_edge_kind: {},
      },
    },
    alerts: [
      {
        id: 'alert-1',
        kind: 'lost_signal',
        severity: 'critical',
        title: 'Lost row lock',
        message: 'Removed lockForUpdate in OrderService',
        node_ids: ['orders:OrderService'],
        signal_field: 'uses_row_lock',
      },
    ],
    alert_counts: {
      total: 1,
      critical: 1,
      warning: 0,
      lost_signals: 1,
      new_cycles: 0,
      cross_domain_edges: 0,
    },
    base_diagnostics: [],
    head_diagnostics: [],
    ...overrides,
  };
}

function collectText(node: ReactNode): string {
  if (typeof node === 'string' || typeof node === 'number') {
    return String(node);
  }
  if (Array.isArray(node)) {
    return node.map(collectText).join('');
  }
  if (isValidElement<{ children?: ReactNode }>(node)) {
    return collectText(node.props.children);
  }
  return '';
}

function findElement(
  node: ReactNode,
  predicate: (el: ReactElement<Record<string, unknown>>) => boolean,
): ReactElement<Record<string, unknown>> | null {
  if (Array.isArray(node)) {
    for (const child of node) {
      const found = findElement(child, predicate);
      if (found) {
        return found;
      }
    }
    return null;
  }
  if (isValidElement<Record<string, unknown>>(node)) {
    if (predicate(node)) {
      return node;
    }
    return findElement(node.props.children as ReactNode, predicate);
  }
  return null;
}

function findButtonByText(node: ReactNode, text: string): ReactElement<Record<string, unknown>> {
  const btn = findElement(
    node,
    (el) => el.type === 'button' && collectText(el.props.children as ReactNode).includes(text),
  );
  if (!btn) {
    throw new Error(`Could not find button containing "${text}"`);
  }
  return btn;
}

/**
 * Loads PrReviewPanel with controlled hook state so tests can render and invoke
 * handlers directly inside Vitest's node environment.
 *
 * useState order in PrReviewPanel:
 * 0: prs, 1: loadingList, 2: listError, 3: loadingPrNumber, 4: loadError,
 * 5: copyStatus, 6: actionError,
 * 7: previewOpen, 8: previewBody, 9: previewLoading, 10: posting, 11: commentUrl
 */
async function loadPanelWithState(overrides: Record<number, unknown> = {}) {
  vi.resetModules();
  const stateValues = new Map<number, unknown>();
  const setters = new Map<number, ReturnType<typeof vi.fn>>();

  const makeSetter = (idx: number) => {
    const existing = setters.get(idx);
    if (existing) {
      return existing;
    }
    const setter = vi.fn((val: unknown) => {
      const prev = stateValues.get(idx);
      stateValues.set(idx, typeof val === 'function' ? (val as (p: unknown) => unknown)(prev) : val);
    });
    setters.set(idx, setter);
    return setter;
  };

  vi.doMock('react', async () => {
    const actual = await vi.importActual<typeof import('react')>('react');
    let stateIndex = 0;
    return {
      ...actual,
      useState: (initial: unknown) => {
        const idx = stateIndex++;
        if (!stateValues.has(idx)) {
          stateValues.set(idx, idx in overrides ? overrides[idx] : initial);
        }
        return [stateValues.get(idx), makeSetter(idx)];
      },
      useEffect: () => {},
      useCallback: <T extends (...args: never[]) => unknown>(fn: T) => fn,
      useRef: <T,>(initial: T) => ({ current: initial }),
    };
  });

  const mod = await import('./PrReviewPanel');

  const renderTree = (props: Parameters<typeof mod.PrReviewPanel>[0]) => {
    // Reset stateIndex per render by re-mocking? We track index inside closure via fresh mock.
    return mod.PrReviewPanel(props);
  };

  return {
    PrReviewPanel: mod.PrReviewPanel,
    renderTree,
    stateValues,
    getState: (idx: number) => stateValues.get(idx),
  };
}

describe('PrReviewPanel', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.doUnmock('react');
  });

  it('prompts to open a project first when no project is loaded', async () => {
    const { PrReviewPanel } = await loadPanelWithState();
    const html = renderToStaticMarkup(
      <PrReviewPanel
        projectLoaded={false}
        activePrReview={null}
        onLoadPrReview={vi.fn()}
        onExitPrReview={vi.fn()}
      />,
    );
    expect(html).toContain('Open a project folder first to review GitHub pull requests.');
  });

  it('renders loading state while listGitHubPrs is pending', async () => {
    mockListGitHubPrs.mockReturnValue(new Promise(() => {}));
    const { PrReviewPanel } = await loadPanelWithState({ 1: true });
    const html = renderToStaticMarkup(
      <PrReviewPanel
        projectLoaded
        activePrReview={null}
        onLoadPrReview={vi.fn()}
        onExitPrReview={vi.fn()}
      />,
    );
    expect(html).toContain('Loading open pull requests...');
  });

  it('renders empty state with Refresh button when listGitHubPrs returns []', async () => {
    mockListGitHubPrs.mockResolvedValue([]);
    const { PrReviewPanel } = await loadPanelWithState({ 0: [], 1: false, 2: null });
    const html = renderToStaticMarkup(
      <PrReviewPanel
        projectLoaded
        activePrReview={null}
        onLoadPrReview={vi.fn()}
        onExitPrReview={vi.fn()}
      />,
    );
    expect(html).toContain('No open pull requests');
    expect(html).toContain('Refresh');
  });

  it('renders actionable error banner with Retry button when listGitHubPrs rejects', async () => {
    mockListGitHubPrs.mockResolvedValue([]);
    const { PrReviewPanel } = await loadPanelWithState({
      1: false,
      2: 'GitHub CLI (`gh`) is not authenticated. Run `gh auth login` and try again.',
    });
    const tree = PrReviewPanel({
      projectLoaded: true,
      activePrReview: null,
      onLoadPrReview: vi.fn(),
      onExitPrReview: vi.fn(),
    });
    const html = renderToStaticMarkup(tree);
    expect(html).toContain('gh auth login');
    expect(html).toContain('Retry');

    const retryBtn = findButtonByText(tree, 'Retry');
    (retryBtn.props.onClick as () => void)();
    expect(mockListGitHubPrs).toHaveBeenCalledTimes(1);
  });

  it('selecting a PR calls loadGitHubPrReview and invokes onLoadPrReview', async () => {
    const pr = makePr({ is_draft: true });
    const review = makeReview({ pr });
    const onLoadPrReview = vi.fn();
    mockLoadGitHubPrReview.mockResolvedValue(review);

    const { PrReviewPanel } = await loadPanelWithState({
      0: [pr],
      1: false,
      2: null,
    });
    const tree = PrReviewPanel({
      projectLoaded: true,
      activePrReview: null,
      onLoadPrReview,
      onExitPrReview: vi.fn(),
    });
    const html = renderToStaticMarkup(tree);
    expect(html).toContain('#42');
    expect(html).toContain('Refactor checkout locking');
    expect(html).toContain('octocat');
    expect(html).toContain('feat/checkout-lock -&gt; main');
    expect(html).toContain('Draft');

    const prBtn = findButtonByText(tree, '#42');
    await (prBtn.props.onClick as () => Promise<void>)();
    await Promise.resolve();

    expect(mockLoadGitHubPrReview).toHaveBeenCalledWith(42);
    expect(onLoadPrReview).toHaveBeenCalledWith(review);
  });

  it('renders active PR view with counts, alerts, and removed files', async () => {
    const review = makeReview();
    const { PrReviewPanel } = await loadPanelWithState();
    const html = renderToStaticMarkup(
      <PrReviewPanel
        projectLoaded
        activePrReview={review}
        onLoadPrReview={vi.fn()}
        onExitPrReview={vi.fn()}
      />,
    );
    expect(html).toContain('#42 Refactor checkout locking');
    expect(html).toContain('feat/checkout-lock -&gt; main');
    expect(html).toContain('+1 added');
    expect(html).toContain('~2 modified');
    expect(html).toContain('−1 deleted');
    expect(html).toContain('!4 impacted');
    expect(html).toContain('1 lost signal');
    expect(html).toContain('1 removed file vs main');
  });

  it('Copy Markdown fetches markdown and writes it to the clipboard', async () => {
    const review = makeReview();
    mockGetPrReviewMarkdown.mockResolvedValue('## ArchSeam PR Review — #42');
    mockWriteText.mockResolvedValue();

    const { PrReviewPanel, getState } = await loadPanelWithState();
    const tree = PrReviewPanel({
      projectLoaded: true,
      activePrReview: review,
      onLoadPrReview: vi.fn(),
      onExitPrReview: vi.fn(),
    });
    const copyBtn = findButtonByText(tree, 'Copy Markdown');
    await (copyBtn.props.onClick as () => Promise<void>)();
    await Promise.resolve();

    expect(mockGetPrReviewMarkdown).toHaveBeenCalledWith(42);
    expect(mockWriteText).toHaveBeenCalledWith('## ArchSeam PR Review — #42');
    expect(getState(5)).toBe('copied');
  });

  it('Post Comment to PR opens inline preview and posts only on Confirm Post', async () => {
    const review = makeReview();
    const markdown = '## Review Body\n\nLooks good.';
    const postedUrl = 'https://github.com/org/repo/pull/42#issuecomment-123';
    mockGetPrReviewMarkdown.mockResolvedValue(markdown);
    mockPostGitHubPrComment.mockResolvedValue(postedUrl);

    // First click opens inline preview without calling postGitHubPrComment.
    const first = await loadPanelWithState();
    const tree1 = first.PrReviewPanel({
      projectLoaded: true,
      activePrReview: review,
      onLoadPrReview: vi.fn(),
      onExitPrReview: vi.fn(),
    });
    const openPreviewBtn = findButtonByText(tree1, 'Post Comment to PR…');
    await (openPreviewBtn.props.onClick as () => Promise<void>)();
    await Promise.resolve();

    expect(mockGetPrReviewMarkdown).toHaveBeenCalledWith(42);
    expect(mockPostGitHubPrComment).not.toHaveBeenCalled();
    expect(first.getState(7)).toBe(true);
    expect(first.getState(8)).toBe(markdown);

    // Render with preview open and click Confirm Post.
    const second = await loadPanelWithState({
      7: true,
      8: markdown,
    });
    const tree2 = second.PrReviewPanel({
      projectLoaded: true,
      activePrReview: review,
      onLoadPrReview: vi.fn(),
      onExitPrReview: vi.fn(),
    });
    const previewHtml = renderToStaticMarkup(tree2);
    expect(previewHtml).toContain('Preview comment for PR #42');
    expect(previewHtml).toContain('Cancel');
    expect(previewHtml).toContain('Confirm Post');

    const confirmBtn = findButtonByText(tree2, 'Confirm Post');
    await (confirmBtn.props.onClick as () => Promise<void>)();
    await Promise.resolve();

    expect(mockPostGitHubPrComment).toHaveBeenCalledWith(42, markdown);
    expect(second.getState(11)).toBe(postedUrl);

    // Render with posted URL present.
    const third = await loadPanelWithState({
      11: postedUrl,
    });
    const urlHtml = renderToStaticMarkup(
      <third.PrReviewPanel
        projectLoaded
        activePrReview={review}
        onLoadPrReview={vi.fn()}
        onExitPrReview={vi.fn()}
      />,
    );
    expect(urlHtml).toContain(postedUrl);
  });

  it('Exit PR Review calls onExitPrReview', async () => {
    const review = makeReview();
    const onExitPrReview = vi.fn();
    const { PrReviewPanel } = await loadPanelWithState();
    const tree = PrReviewPanel({
      projectLoaded: true,
      activePrReview: review,
      onLoadPrReview: vi.fn(),
      onExitPrReview,
    });
    const exitBtn = findButtonByText(tree, 'Exit PR Review');
    (exitBtn.props.onClick as () => void)();
    expect(onExitPrReview).toHaveBeenCalledTimes(1);
  });
});
