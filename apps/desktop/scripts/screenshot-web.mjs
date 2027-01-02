#!/usr/bin/env node
import { existsSync, mkdirSync, realpathSync, statSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import { createSampleMockData } from './mock-sample-state.mjs';
import { buildTauriStubScript } from './tauri-stub.mjs';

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
