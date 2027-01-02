#!/usr/bin/env node
import { existsSync, mkdirSync, realpathSync, statSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import { createSampleMockData } from './mock-sample-state.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DESKTOP_ROOT = path.resolve(__dirname, '..');
const DEFAULT_OUT = '/tmp/archseam-screenshot-web.png';
const VALID_STATES = new Set(['empty', 'sample', 'expanded', 'inspector', 'diff']);

function parseArgs(argv) {
  const options = {
    url: null,
    state: 'empty',
    width: 1440,
    height: 900,
    waitFor: null,
    waitMs: 500,
    out: DEFAULT_OUT,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--url' && argv[i + 1]) {
      options.url = argv[++i];
    } else if (arg === '--state' && argv[i + 1]) {
      options.state = argv[++i];
    } else if (arg === '--width' && argv[i + 1]) {
      options.width = Number.parseInt(argv[++i], 10);
    } else if (arg === '--height' && argv[i + 1]) {
      options.height = Number.parseInt(argv[++i], 10);
    } else if (arg === '--wait-for' && argv[i + 1]) {
      options.waitFor = argv[++i];
    } else if (arg === '--wait-ms' && argv[i + 1]) {
      options.waitMs = Number.parseInt(argv[++i], 10);
    } else if (arg === '--out' && argv[i + 1]) {
      options.out = path.resolve(argv[++i]);
    } else if (arg === '--help' || arg === '-h') {
      console.log(
        'Usage: screenshot-web.mjs [--state <empty|sample|expanded|inspector|diff>] [--url <url>] [--width <px>] [--height <px>] [--wait-for <selector>] [--wait-ms <ms>] [--out <path>]',
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown or incomplete argument: ${arg}`);
    }
  }

  if (!VALID_STATES.has(options.state)) {
    throw new Error(
      `Invalid --state: ${options.state}. Expected one of: empty, sample, expanded, inspector, diff.`,
    );
  }
  if (!Number.isFinite(options.width) || options.width <= 0) {
    throw new Error(`Invalid --width: ${options.width}`);
  }
  if (!Number.isFinite(options.height) || options.height <= 0) {
    throw new Error(`Invalid --height: ${options.height}`);
  }
  if (!Number.isFinite(options.waitMs) || options.waitMs < 0) {
    throw new Error(`Invalid --wait-ms: ${options.waitMs}`);
  }
  return options;
}

function resolveChromiumExecutable() {
  const override = process.env.CHROME_BIN?.trim();
  if (override) {
    if (!existsSync(override)) {
      throw new Error(
        `Chromium executable specified by CHROME_BIN was not found at ${override}. Set CHROME_BIN to a valid Chromium/Chrome binary or unset it to use Playwright's cached browser.`,
      );
    }
    return override;
  }

  const cached = chromium.executablePath();
  if (cached && existsSync(cached)) {
    return cached;
  }

  throw new Error(
    `Playwright Chromium executable was not found at ${cached || '(unknown path)'}. Install it with "npx playwright-core install chromium" or set CHROME_BIN=/path/to/chromium.`,
  );
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const probe = net.createServer();
    probe.unref();
    probe.on('error', reject);
    probe.listen(0, '127.0.0.1', () => {
      const address = probe.address();
      if (!address || typeof address === 'string') {
        probe.close(() => reject(new Error('Failed to allocate an ephemeral local port.')));
        return;
      }
      const { port } = address;
      probe.close((err) => {
        if (err) {
          reject(err);
        } else {
          resolve(port);
        }
      });
    });
  });
}

async function startTempViteServer() {
  const { createServer } = await import('vite');
  const port = await getFreePort();
  const nodeModulesPath = path.join(DESKTOP_ROOT, 'node_modules');
  const fsAllow = [DESKTOP_ROOT];
  if (existsSync(nodeModulesPath)) {
    const resolved = realpathSync(nodeModulesPath);
    if (resolved !== nodeModulesPath) {
      fsAllow.push(resolved);
    }
  }
  const server = await createServer({
    root: DESKTOP_ROOT,
    configFile: path.join(DESKTOP_ROOT, 'vite.config.ts'),
    logLevel: 'silent',
    server: {
      host: '127.0.0.1',
      port,
      strictPort: true,
      fs: {
        allow: fsAllow,
      },
    },
  });
  await server.listen();
  const address = server.httpServer?.address();
  if (!address || typeof address === 'string') {
    await server.close();
    throw new Error('Failed to determine ephemeral Vite dev server address.');
  }
  return {
    server,
    url: `http://127.0.0.1:${address.port}/`,
  };
}

function buildTauriStubScript({ state, sampleData }) {
  const callbacks = new Map();
  const listeners = new Map();
  let nextCallbackId = 1;
  let nextEventId = 1;

  const isSample = state !== 'empty' && Boolean(sampleData);

  const transformCallback = (callback, once = false) => {
    const id = nextCallbackId++;
    callbacks.set(id, (data) => {
      if (once) {
        callbacks.delete(id);
      }
      if (typeof callback === 'function') {
        callback(data);
      }
    });
    return id;
  };

  const unregisterCallback = (id) => {
    callbacks.delete(id);
  };

  const unregisterListener = (event, id) => {
    const eventListeners = listeners.get(event);
    if (eventListeners) {
      eventListeners.delete(id);
      if (eventListeners.size === 0) {
        listeners.delete(event);
      }
    }
  };

  const emitEvent = (eventName, payload) => {
    const eventListeners = listeners.get(eventName);
    if (!eventListeners) {
      return 0;
    }
    let delivered = 0;
    for (const [id, handlerId] of eventListeners.entries()) {
      const cb = callbacks.get(handlerId);
      if (typeof cb === 'function') {
        cb({ event: eventName, id, payload });
        delivered += 1;
      }
    }
    return delivered;
  };

  const buildClusteredGraph = (expandedList = [], domainFilter = null) => {
    if (!isSample) {
      return {
        clusters: [],
        nodes: [],
        edges: [],
        total_node_count: 0,
        total_edge_count: 0,
      };
    }

    const expandedSet = new Set(Array.isArray(expandedList) ? expandedList : []);
    if (!domainFilter && expandedSet.size === 0 && sampleData.collapsedView) {
      return sampleData.collapsedView;
    }
    const allClusters = sampleData.clusters;
    const allNodes = sampleData.nodes;
    const allEdges = sampleData.edges;
    const nodeById = new Map(allNodes.map((n) => [n.id, n]));

    let activeClusterIds = new Set(allClusters.map((c) => c.id));
    if (domainFilter) {
      const target = allClusters.find(
        (c) => c.label.toLowerCase() === String(domainFilter).toLowerCase(),
      );
      if (target) {
        const connected = new Set([target.id]);
        for (const edge of allEdges) {
          const fromNode = nodeById.get(edge.from);
          const toNode = nodeById.get(edge.to);
          if (!fromNode || !toNode) {
            continue;
          }
          if (fromNode.parent_cluster_id === target.id) {
            connected.add(toNode.parent_cluster_id);
          } else if (toNode.parent_cluster_id === target.id) {
            connected.add(fromNode.parent_cluster_id);
          }
        }
        activeClusterIds = connected;
      }
    }

    const clusters = allClusters
      .filter((c) => activeClusterIds.has(c.id))
      .map((c) => ({ ...c, expanded: expandedSet.has(c.id) }));

    const nodes = allNodes.filter(
      (n) => activeClusterIds.has(n.parent_cluster_id) && expandedSet.has(n.parent_cluster_id),
    );

    const edgeMap = new Map();
    for (const edge of allEdges) {
      const fromNode = nodeById.get(edge.from);
      const toNode = nodeById.get(edge.to);
      if (!fromNode || !toNode) {
        continue;
      }
      if (
        !activeClusterIds.has(fromNode.parent_cluster_id) ||
        !activeClusterIds.has(toNode.parent_cluster_id)
      ) {
        continue;
      }
      const fromKey = expandedSet.has(fromNode.parent_cluster_id)
        ? fromNode.id
        : fromNode.parent_cluster_id;
      const toKey = expandedSet.has(toNode.parent_cluster_id)
        ? toNode.id
        : toNode.parent_cluster_id;
      if (fromKey === toKey) {
        continue;
      }
      const aggId = `${fromKey}->${toKey}`;
      let agg = edgeMap.get(aggId);
      if (!agg) {
        agg = {
          id: aggId,
          from: fromKey,
          to: toKey,
          weight: 0,
          kinds: [],
          confidence: 'detected',
          from_methods: [],
        };
        edgeMap.set(aggId, agg);
      }
      agg.weight += 1;
      if (!agg.kinds.includes(edge.kind)) {
        agg.kinds.push(edge.kind);
      }
      if (edge.confidence === 'inferred') {
        agg.confidence = 'inferred';
      }
      if (edge.from_method && !agg.from_methods.includes(edge.from_method)) {
        agg.from_methods.push(edge.from_method);
      }
    }

    return {
      clusters,
      nodes,
      edges: Array.from(edgeMap.values()),
      total_node_count: allNodes.length,
      total_edge_count: allEdges.length,
    };
  };

  const buildNodeDetails = (nodeId) => {
    if (!isSample) {
      return null;
    }
    if (sampleData.nodeDetails && sampleData.nodeDetails[nodeId]) {
      return sampleData.nodeDetails[nodeId];
    }
    const node = sampleData.nodes.find((n) => n.id === nodeId);
    if (!node) {
      return null;
    }
    const nodeById = new Map(sampleData.nodes.map((n) => [n.id, n]));
    const incoming = [];
    const outgoing = [];
    for (const edge of sampleData.edges) {
      if (edge.to === nodeId) {
        const other = nodeById.get(edge.from);
        if (other) {
          incoming.push({
            from: edge.from,
            to: edge.to,
            other_id: other.id,
            other_label: other.label,
            other_layer: other.layer,
            other_cluster_id: other.parent_cluster_id,
            kind: edge.kind,
            confidence: edge.confidence,
            label: edge.label,
            from_method: edge.from_method,
            file: edge.file,
            line: edge.line,
          });
        }
      }
      if (edge.from === nodeId) {
        const other = nodeById.get(edge.to);
        if (other) {
          outgoing.push({
            from: edge.from,
            to: edge.to,
            other_id: other.id,
            other_label: other.label,
            other_layer: other.layer,
            other_cluster_id: other.parent_cluster_id,
            kind: edge.kind,
            confidence: edge.confidence,
            label: edge.label,
            from_method: edge.from_method,
            file: edge.file,
            line: edge.line,
          });
        }
      }
    }
    return {
      node: {
        id: node.id,
        label: node.label,
        layer: node.layer,
        domain: node.domain,
        file: node.file,
        line: node.line,
        signals: node.signals,
        symbols: node.symbols,
      },
      parent_cluster_id: node.parent_cluster_id,
      abs_file: node.file ? `${sampleData.projectSummary.project_root}/${node.file}` : null,
      incoming,
      outgoing,
    };
  };

  const invoke = async (cmd, args = {}) => {
    switch (cmd) {
      case 'plugin:event|listen': {
        const eventId = nextEventId++;
        const eventName = args?.event ?? '';
        const handlerId = args?.handler;
        if (!listeners.has(eventName)) {
          listeners.set(eventName, new Map());
        }
        listeners.get(eventName).set(eventId, handlerId);
        return eventId;
      }
      case 'plugin:event|unlisten': {
        unregisterListener(args?.event ?? '', args?.eventId);
        return null;
      }
      case 'plugin:event|emit':
      case 'plugin:event|emit_to':
        return null;
      case 'plugin:window|set_title':
      case 'set_recent_projects':
      case 'plugin:clipboard-manager|write_text':
      case 'open_in_ide':
      case 'pick_project_directory':
        return null;
      case 'plugin:clipboard-manager|read_text':
        return '';
      case 'start_watch':
      case 'stop_watch':
        return false;
      case 'open_project':
      case 'switch_worktree':
        return isSample ? sampleData.projectSummary : null;
      case 'get_diagnostics':
        return isSample ? sampleData.diagnostics : [];
      case 'list_worktrees':
        return isSample ? sampleData.worktrees : [];
      case 'search_nodes': {
        if (!isSample) {
          return [];
        }
        const query = String(args?.query ?? '').trim().toLowerCase();
        const limit = Number.isFinite(args?.limit) ? args.limit : 50;
        return sampleData.nodes
          .filter(
            (n) =>
              !query ||
              n.label.toLowerCase().includes(query) ||
              n.layer.toLowerCase().includes(query) ||
              String(n.domain ?? '').toLowerCase().includes(query) ||
              String(n.file ?? '').toLowerCase().includes(query),
          )
          .slice(0, limit)
          .map((n) => ({
            id: n.id,
            label: n.label,
            layer: n.layer,
            parent_cluster_id: n.parent_cluster_id,
            file: n.file,
            line: n.line,
          }));
      }
      case 'get_clustered_graph':
        return buildClusteredGraph(args?.expandedClusters ?? []);
      case 'get_feature_subgraph':
        return buildClusteredGraph(args?.expandedClusters ?? [], args?.name ?? null);
      case 'get_node_details':
        return buildNodeDetails(args?.nodeId);
      case 'get_source_snippet': {
        if (!isSample) {
          return null;
        }
        const relPath = String(args?.relPath ?? '');
        const lines = sampleData.sourceSnippets[relPath] ?? ['// Sample source preview unavailable.'];
        return {
          rel_path: relPath,
          start_line: 1,
          end_line: lines.length,
          total_lines: lines.length,
          focus_line: args?.line ?? null,
          truncated: false,
          lines: lines.map((content, index) => ({ line_number: index + 1, content })),
        };
      }
      case 'get_git_diff_overlay':
        return isSample ? sampleData.gitDiffOverlay : null;
      case 'get_structural_diff':
        return isSample ? sampleData.structuralDiff : null;
      case 'get_git_diff_hunk': {
        if (!isSample) {
          return null;
        }
        const relPath = String(args?.relPath ?? '');
        const diff = sampleData.gitDiffHunks[relPath] ?? '';
        return {
          rel_path: relPath,
          base_ref: args?.baseRef ?? 'main',
          diff,
          line_count: diff ? diff.split('\n').length : 0,
          truncated: false,
        };
      }
      case 'get_impact':
        return { depths: {} };
      case 'trace_downstream_flow':
        return {
          start_id: String(args?.startId ?? ''),
          max_depth: args?.maxDepth ?? 3,
          max_nodes: args?.maxNodes ?? 50,
          truncated: false,
          node_ids: [],
          edges: [],
          levels: {},
          cluster_ids: [],
        };
      case 'find_paths':
        return {
          from_id: String(args?.fromId ?? ''),
          to_id: String(args?.toId ?? ''),
          max_depth: args?.maxDepth ?? 6,
          max_paths: args?.maxPaths ?? 5,
          truncated: false,
          shortest_path: null,
          paths: [],
          node_ids: [],
          cluster_ids: [],
        };
      case 'get_context_markdown':
        return isSample
          ? '# ArchSeam Sample Context\n\nSample workspace: acme-commerce\n'
          : '';
      default:
        return null;
    }
  };

  window.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback,
    unregisterCallback,
    convertFileSrc: (filePath, protocol = 'asset') =>
      `${protocol}://localhost/${encodeURIComponent(String(filePath ?? ''))}`,
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main', windowLabel: 'main' },
    },
    plugins: {
      path: {
        sep: '/',
        delimiter: ':',
      },
    },
  };

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener,
  };

  window.__ARCHSEAM_MOCK_EMIT__ = emitEvent;
  window.__ARCHSEAM_MOCK_HAS_LISTENER__ = (eventName) => {
    const eventListeners = listeners.get(eventName);
    return Boolean(eventListeners && eventListeners.size > 0);
  };

  if (isSample) {
    try {
      window.localStorage.setItem(
        'archseam.recentProjects',
        JSON.stringify([sampleData.projectSummary.project_root]),
      );
    } catch {
      // Ignore storage errors in restricted contexts.
    }
  }

  if (!window.navigator.clipboard) {
    Object.defineProperty(window.navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: async () => undefined,
        readText: async () => '',
      },
    });
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const executablePath = resolveChromiumExecutable();

  let viteServer = null;
  let browser = null;
  const targetUrl = opts.url;

  try {
    let url = targetUrl;
    if (!url) {
      const started = await startTempViteServer();
      viteServer = started.server;
      url = started.url;
    }

    const consoleErrors = [];
    const pageErrors = [];

    browser = await chromium.launch({
      executablePath,
      headless: true,
      args: ['--no-sandbox', '--disable-setuid-sandbox'],
    });

    const context = await browser.newContext({
      viewport: { width: opts.width, height: opts.height },
    });
    const page = await context.newPage();

    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        const loc = msg.location()?.url;
        consoleErrors.push(loc ? `${msg.text()} (${loc})` : msg.text());
      }
    });
    page.on('pageerror', (err) => {
      pageErrors.push(err instanceof Error ? err.stack || err.message : String(err));
    });

    const usesSample = opts.state !== 'empty';
    const sampleData = usesSample ? createSampleMockData() : null;
    await page.route('**/favicon.ico', (route) => route.fulfill({ status: 204, body: '' }));
    await page.addInitScript(buildTauriStubScript, { state: opts.state, sampleData });
    await page.goto(url, { waitUntil: 'networkidle' });

    if (usesSample && sampleData) {
      await page.waitForFunction(
        () => window.__ARCHSEAM_MOCK_HAS_LISTENER__?.('archseam://menu-open-recent') === true,
        { timeout: 10000 },
      );
      await page.evaluate((projectRoot) => {
        window.__ARCHSEAM_MOCK_EMIT__?.('archseam://menu-open-recent', projectRoot);
      }, sampleData.projectSummary.project_root);
      await page.waitForSelector('.react-flow__node', { state: 'visible', timeout: 15000 });
      await page.waitForTimeout(400);

      if (opts.state === 'expanded' || opts.state === 'inspector') {
        await page.locator('button[aria-label="Expand Orders cluster"]').click();
        await page.waitForSelector('.arch-entity', { state: 'visible', timeout: 15000 });
        await page.waitForTimeout(600);
      }

      if (opts.state === 'inspector') {
        await page.locator('.arch-entity', { hasText: 'OrderCheckoutService' }).click();
        await page.waitForSelector('aside.arch-inspector', { state: 'visible', timeout: 15000 });
        await page.waitForSelector('.arch-peek-toggle', { state: 'visible', timeout: 15000 });
        await page.locator('.arch-peek-toggle').click();
        await page.waitForSelector('.arch-peek-code', { state: 'visible', timeout: 15000 });
        for (const sectionTitle of ['Incoming Edges', 'Outgoing Edges']) {
          const btn = page.locator('aside.arch-inspector button.arch-inspector-collapse-btn', {
            hasText: sectionTitle,
          });
          if ((await btn.count()) > 0 && (await btn.getAttribute('aria-expanded')) === 'false') {
            await btn.click();
          }
        }
        await page.waitForTimeout(400);
      }

      if (opts.state === 'diff') {
        await page.locator('button[aria-label="Toggle Git diff overlay"]').click();
        await page.waitForSelector('.arch-diff-summary, .arch-structural-bar', {
          state: 'visible',
          timeout: 15000,
        });
        const structuralToggle = page.locator('.arch-structural-toggle');
        if (
          (await structuralToggle.count()) > 0 &&
          (await structuralToggle.getAttribute('aria-expanded')) === 'false'
        ) {
          await structuralToggle.click();
          await page.waitForSelector('.arch-structural-body', {
            state: 'visible',
            timeout: 10000,
          });
        }
        await page.waitForTimeout(500);
      }
    }

    if (opts.waitFor) {
      await page.waitForSelector(opts.waitFor, { state: 'visible', timeout: 15000 });
    }
    if (opts.waitMs > 0) {
      await page.waitForTimeout(opts.waitMs);
    }

    mkdirSync(path.dirname(opts.out), { recursive: true });
    await page.screenshot({ path: opts.out, fullPage: false });

    const size = existsSync(opts.out) ? statSync(opts.out).size : 0;
    if (size === 0) {
      throw new Error(`Screenshot output is empty: ${opts.out}`);
    }

    if (consoleErrors.length > 0 || pageErrors.length > 0) {
      const details = [
        ...consoleErrors.map((e) => `console.error: ${e}`),
        ...pageErrors.map((e) => `pageerror: ${e}`),
      ];
      throw new Error(
        `Page emitted ${details.length} error(s) during capture:\n${details.join('\n')}`,
      );
    }

    console.log(`Captured web screenshot (${size} bytes): ${opts.out}`);
  } finally {
    if (browser) {
      await browser.close().catch(() => {});
    }
    if (viteServer) {
      await viteServer.close().catch(() => {});
    }
  }
}

main().catch((err) => {
  console.error(err instanceof Error ? err.message : String(err));
  process.exit(1);
});
