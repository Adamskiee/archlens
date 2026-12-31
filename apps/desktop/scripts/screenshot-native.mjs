#!/usr/bin/env node
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync, statSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const DEFAULT_BIN = path.resolve(__dirname, '../src-tauri/target/debug/archseam-desktop');
const DEFAULT_OUT = '/tmp/archseam-screenshot-native.png';

function parseArgs(argv) {
  const options = {
    bin: DEFAULT_BIN,
    width: 1440,
    height: 900,
    waitMs: 2500,
    out: DEFAULT_OUT,
    softwareGl: false,
  };

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--bin' && argv[i + 1]) {
      options.bin = path.resolve(argv[++i]);
    } else if (arg === '--width' && argv[i + 1]) {
      options.width = Number.parseInt(argv[++i], 10);
    } else if (arg === '--height' && argv[i + 1]) {
      options.height = Number.parseInt(argv[++i], 10);
    } else if (arg === '--wait-ms' && argv[i + 1]) {
      options.waitMs = Number.parseInt(argv[++i], 10);
    } else if (arg === '--out' && argv[i + 1]) {
      options.out = path.resolve(argv[++i]);
    } else if (arg === '--software-gl') {
      options.softwareGl = true;
    } else if (arg === '--help' || arg === '-h') {
      console.log(
        'Usage: screenshot-native.mjs [--bin <path>] [--width <px>] [--height <px>] [--wait-ms <ms>] [--out <path>] [--software-gl]',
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

function commandExists(cmd) {
  const res = spawnSync('which', [cmd], { stdio: 'ignore' });
  return res.status === 0;
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function killProcessGroup(child, signal = 'SIGTERM') {
  if (!child || !child.pid) return;
  try {
    process.kill(-child.pid, signal);
  } catch {
    // Process group already exited.
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));

  if (!commandExists('xvfb-run')) {
    throw new Error('Missing required command: xvfb-run (install xvfb).');
  }
  if (!commandExists('import')) {
    throw new Error('Missing required command: import (install imagemagick).');
  }
  if (!existsSync(opts.bin)) {
    throw new Error(
      `Desktop binary not found at ${opts.bin}. Build it first or pass --bin <path>.`,
    );
  }

  const displayNum = 90 + Math.floor(Math.random() * 50);
  const display = `:${displayNum}`;
  const authDir = mkdtempSync(path.join(os.tmpdir(), 'archseam-xvfb-'));
  const authFile = path.join(authDir, 'Xauthority');
  const env = {
    ...process.env,
    DISPLAY: display,
    XAUTHORITY: authFile,
    GDK_BACKEND: 'x11',
    WEBKIT_DISABLE_DMABUF_RENDERER: '1',
  };
  if (opts.softwareGl) {
    env.WEBKIT_DISABLE_COMPOSITING_MODE = '1';
    env.LIBGL_ALWAYS_SOFTWARE = '1';
  }

  const child = spawn(
    'xvfb-run',
    [
      '--server-num',
      String(displayNum),
      '--auth-file',
      authFile,
      '--server-args',
      `-screen 0 ${opts.width}x${opts.height}x24`,
      opts.bin,
    ],
    { env, detached: true, stdio: 'ignore' },
  );

  const removeAuthDir = () => {
    try {
      rmSync(authDir, { recursive: true, force: true });
    } catch {
      // Best-effort temp cleanup.
    }
  };
  const cleanup = () => {
    killProcessGroup(child, 'SIGTERM');
    removeAuthDir();
  };
  process.on('SIGINT', () => {
    cleanup();
    process.exit(130);
  });
  process.on('SIGTERM', () => {
    cleanup();
    process.exit(143);
  });

  try {
    await sleep(opts.waitMs);
    const capture = spawnSync('import', ['-window', 'root', opts.out], {
      env,
      stdio: 'pipe',
      encoding: 'utf8',
    });
    if (capture.status !== 0) {
      throw new Error(`import failed: ${(capture.stderr || '').trim() || `exit ${capture.status}`}`);
    }
    const size = existsSync(opts.out) ? statSync(opts.out).size : 0;
    if (size === 0) {
      throw new Error(`Screenshot output is empty: ${opts.out}`);
    }
    console.log(`Captured native screenshot (${size} bytes): ${opts.out}`);
  } finally {
    killProcessGroup(child, 'SIGTERM');
    await sleep(300);
    killProcessGroup(child, 'SIGKILL');
    removeAuthDir();
  }
}

main().catch((err) => {
  console.error(err instanceof Error ? err.message : String(err));
  process.exit(1);
});
