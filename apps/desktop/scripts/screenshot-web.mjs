#!/usr/bin/env node
import { existsSync, mkdirSync, statSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DESKTOP_ROOT = path.resolve(__dirname, '..');
const DEFAULT_OUT = '/tmp/archseam-screenshot-web.png';

function parseArgs(argv) {
  const options = {
    url: null,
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
        'Usage: screenshot-web.mjs [--url <url>] [--width <px>] [--height <px>] [--wait-for <selector>] [--wait-ms <ms>] [--out <path>]',
      );
      process.exit(0);
    } else {
      throw new Error(`Unknown or incomplete argument: ${arg}`);
    }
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
  const server = await createServer({
    root: DESKTOP_ROOT,
    configFile: path.join(DESKTOP_ROOT, 'vite.config.ts'),
    logLevel: 'silent',
    server: {
      host: '127.0.0.1',
      port,
      strictPort: true,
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

function buildTauriStubScript() {
  return () => {
    const callbacks = new Map();
    const listeners = new Map();
    let nextCallbackId = 1;
    let nextEventId = 1;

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

    const invoke = async (cmd, args = {}) => {
      switch (cmd) {
        case 'plugin:event|listen': {
          const eventId = nextEventId++;
          const eventName = args?.event ?? '';
          if (!listeners.has(eventName)) {
            listeners.set(eventName, new Set());
          }
          listeners.get(eventName).add(eventId);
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
          return null;
        case 'plugin:clipboard-manager|read_text':
          return '';
        case 'start_watch':
        case 'stop_watch':
          return false;
        case 'get_diagnostics':
        case 'list_worktrees':
        case 'search_nodes':
          return [];
        case 'get_clustered_graph':
        case 'get_feature_subgraph':
          return {
            clusters: [],
            nodes: [],
            edges: [],
            total_node_count: 0,
            total_edge_count: 0,
          };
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

    if (!window.navigator.clipboard) {
      Object.defineProperty(window.navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async () => undefined,
          readText: async () => '',
        },
      });
    }
  };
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

    await page.route('**/favicon.ico', (route) => route.fulfill({ status: 204, body: '' }));
    await page.addInitScript(buildTauriStubScript());
    await page.goto(url, { waitUntil: 'networkidle' });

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
