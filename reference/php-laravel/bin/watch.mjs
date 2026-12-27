#!/usr/bin/env node

import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const runnerPath = path.join(__dirname, 'runner.php');

const args = process.argv.slice(2);
const mode = args[0] === 'view' ? 'view' : 'watch';
const flags = mode === args[0] ? args.slice(1) : args;

const noBrowser = flags.includes('--no-browser');
const projectFlag = flags.find((a) => a.startsWith('--project='));
const outFlag = flags.find((a) => a.startsWith('--out='));
const portFlag = flags.find((a) => a.startsWith('--port='));
const featureFlags = flags
    .filter((a) => a.startsWith('--feature='))
    .map((a) => a.slice('--feature='.length))
    .filter(Boolean);

const preferredPort = Number(portFlag ? portFlag.split('=')[1] : process.env.ARCH_PORT || 5179);

function baseRunnerArgs() {
    const list = [runnerPath];
    if (projectFlag) list.push(projectFlag);
    if (outFlag) list.push(outFlag);
    return list;
}

function resolveProjectRoot() {
    const start = path.resolve(projectFlag ? projectFlag.slice('--project='.length) : process.cwd());
    let current = start;
    while (true) {
        if (fs.existsSync(path.join(current, 'artisan')) && fs.existsSync(path.join(current, 'bootstrap', 'app.php'))) {
            return current;
        }
        const parent = path.dirname(current);
        if (parent === current) break;
        current = parent;
    }
    console.error(`Error: Could not locate a supported project starting from ${start}`);
    process.exit(1);
}

const projectRoot = resolveProjectRoot();
const outputRoot = execFileSync('php', [...baseRunnerArgs(), 'path'], { cwd: projectRoot, encoding: 'utf8' }).trim();
const graphsDir = path.join(outputRoot, 'graphs');

const watchTargets = ['app', 'routes', 'database/migrations'];
const sseClients = new Set();
const watchers = [];

let isRebuilding = false;
let pendingReason = null;
let debounceTimer = null;
let server = null;

function log(message) {
    const time = new Date().toLocaleTimeString();
    console.log(`[archlens ${time}] ${message}`);
}

function runRunner(subArgs) {
    return new Promise((resolve, reject) => {
        const child = spawn('php', [...baseRunnerArgs(), ...subArgs], {
            cwd: projectRoot,
            stdio: ['ignore', 'pipe', 'pipe'],
        });

        let stderr = '';
        child.stderr.on('data', (chunk) => {
            stderr += chunk.toString();
        });

        child.on('error', reject);
        child.on('close', (code) => {
            if (code === 0) resolve();
            else reject(new Error(`archlens ${subArgs.join(' ')} failed (${code})\n${stderr.trim()}`));
        });
    });
}

function detectExistingFeatures() {
    if (featureFlags.length > 0) return featureFlags;
    if (!fs.existsSync(graphsDir)) return [];

    return fs
        .readdirSync(graphsDir)
        .filter((file) => file.endsWith('.svg'))
        .map((file) => file.slice(0, -4))
        .filter((name) => name !== 'complete' && name !== 'dependencies' && name !== 'diff');
}

function broadcastReload() {
    for (const res of sseClients) {
        try {
            res.write(`event: rebuild\ndata: ${Date.now()}\n\n`);
        } catch {
            sseClients.delete(res);
        }
    }
}

async function rebuild(reason) {
    if (isRebuilding) {
        pendingReason = reason;
        return;
    }

    isRebuilding = true;
    const startedAt = Date.now();
    log(`Rebuilding diagrams (${reason})...`);

    try {
        await runRunner(['scan']);
        await runRunner(['map', '--no-scan']);
        await runRunner(['dependencies', '--no-scan']);

        for (const feature of detectExistingFeatures()) {
            try {
                await runRunner(['feature', feature, '--no-scan']);
            } catch {
                // Skip stale feature diagrams that no longer match nodes
            }
        }

        const elapsed = Date.now() - startedAt;
        log(`Updated diagrams in ${elapsed}ms.`);
        broadcastReload();
    } catch (error) {
        log(`Rebuild failed: ${error.message}`);
    } finally {
        isRebuilding = false;
        if (pendingReason !== null) {
            const next = pendingReason;
            pendingReason = null;
            void rebuild(next);
        }
    }
}

function scheduleRebuild(relativePath) {
    if (debounceTimer) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => {
        debounceTimer = null;
        void rebuild(relativePath);
    }, 350);
}

function startWatchers() {
    for (const target of watchTargets) {
        const fullPath = path.join(projectRoot, target);
        if (!fs.existsSync(fullPath)) continue;

        try {
            const watcher = fs.watch(fullPath, { recursive: true }, (_eventType, filename) => {
                if (!filename) return;
                const normalized = path.posix.join(target, filename.toString().replace(/\\/g, '/'));
                if (!normalized.endsWith('.php')) return;
                scheduleRebuild(normalized);
            });
            watcher.on('error', (err) => {
                log(`Watcher error on ${target}: ${err.message}`);
            });
            watchers.push(watcher);
        } catch (err) {
            if (err && err.code === 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM') {
                log(`Warning: Recursive file watching is not supported on this platform/Node version (${process.version}). Upgrade to Node.js 19.1+ on Linux for watch mode, or run \`archlens view\` instead.`);
                return;
            }
            log(`Warning: Unable to watch ${target}: ${err.message}`);
            return;
        }
    }

    if (watchers.length > 0) {
        log(`Watching PHP changes in: ${watchTargets.join(', ')}`);
    }
}

const mimeTypes = {
    '.html': 'text/html; charset=utf-8',
    '.json': 'application/json; charset=utf-8',
    '.svg': 'image/svg+xml; charset=utf-8',
    '.dot': 'text/plain; charset=utf-8',
    '.css': 'text/css; charset=utf-8',
    '.js': 'text/javascript; charset=utf-8',
};

const contentSecurityPolicy = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'";

function createHttpServer() {
    return http.createServer((req, res) => {
        const urlObj = new URL(req.url || '/', 'http://127.0.0.1');
        let pathname;
        try {
            pathname = decodeURIComponent(urlObj.pathname);
        } catch {
            res.writeHead(400);
            res.end('Bad Request');
            return;
        }

        if (pathname === '/__events') {
            res.writeHead(200, {
                'Content-Type': 'text/event-stream',
                'Cache-Control': 'no-cache',
                Connection: 'keep-alive',
            });
            res.write(': connected\n\n');
            sseClients.add(res);
            req.on('close', () => sseClients.delete(res));
            return;
        }

        let graphsRoot;
        try {
            graphsRoot = fs.realpathSync(graphsDir);
        } catch {
            res.writeHead(404);
            res.end('Not found');
            return;
        }

        const requested = pathname === '/' ? 'index.html' : pathname.replace(/^\/+/, '');
        const resolved = path.resolve(graphsRoot, requested);
        if (!resolved.startsWith(graphsRoot + path.sep)) {
            res.writeHead(403);
            res.end('Forbidden');
            return;
        }

        let realResolved;
        try {
            realResolved = fs.realpathSync(resolved);
        } catch (err) {
            if (err && (err.code === 'ENOENT' || err.code === 'ENOTDIR')) {
                res.writeHead(404);
                res.end('Not found');
                return;
            }
            res.writeHead(403);
            res.end('Forbidden');
            return;
        }

        if (!realResolved.startsWith(graphsRoot + path.sep)) {
            res.writeHead(403);
            res.end('Forbidden');
            return;
        }

        let stat;
        try {
            stat = fs.statSync(realResolved);
        } catch {
            res.writeHead(404);
            res.end('Not found');
            return;
        }

        if (!stat.isFile()) {
            res.writeHead(404);
            res.end('Not found');
            return;
        }

        const ext = path.extname(realResolved).toLowerCase();
        res.writeHead(200, {
            'Content-Type': mimeTypes[ext] || 'application/octet-stream',
            'Cache-Control': 'no-cache, no-store, must-revalidate',
            'Content-Security-Policy': contentSecurityPolicy,
        });
        fs.createReadStream(realResolved).pipe(res);
    });
}

function listenOnAvailablePort(httpServer, startPort) {
    return new Promise((resolve, reject) => {
        let port = startPort;
        const maxPort = startPort + 50;

        const tryListen = () => {
            const onError = (err) => {
                httpServer.removeListener('listening', onListening);
                if (err.code === 'EADDRINUSE' && port < maxPort) {
                    port += 1;
                    tryListen();
                } else {
                    reject(err);
                }
            };
            const onListening = () => {
                httpServer.removeListener('error', onError);
                resolve(port);
            };
            httpServer.once('error', onError);
            httpServer.once('listening', onListening);
            httpServer.listen(port, '127.0.0.1');
        };

        tryListen();
    });
}

function openBrowser(url) {
    if (noBrowser) return;
    const platform = process.platform;
    let cmd;
    let cmdArgs;

    if (platform === 'darwin') {
        cmd = 'open';
        cmdArgs = [url];
    } else if (platform === 'win32') {
        cmd = 'cmd';
        cmdArgs = ['/c', 'start', '', url];
    } else {
        cmd = 'xdg-open';
        cmdArgs = [url];
    }

    const child = spawn(cmd, cmdArgs, { stdio: 'ignore', detached: true });
    child.on('error', (err) => {
        log(`Warning: Could not open browser with \`${cmd}\`: ${err.message}. Open ${url} manually.`);
    });
    child.unref();
}

function shutdown() {
    if (debounceTimer) clearTimeout(debounceTimer);
    for (const watcher of watchers) watcher.close();
    for (const res of sseClients) res.end();
    if (server) server.close();
    process.exit(0);
}

process.on('SIGINT', shutdown);
process.on('SIGTERM', shutdown);

log(`Project: ${projectRoot}`);
log(`Cache:   ${outputRoot}`);

if (mode === 'watch' || !fs.existsSync(path.join(graphsDir, 'index.html'))) {
    await rebuild('initial scan');
}

if (mode === 'watch') {
    startWatchers();
}

server = createHttpServer();
const boundPort = await listenOnAvailablePort(server, preferredPort);
const url = `http://127.0.0.1:${boundPort}/index.html`;
log(`Viewer ready at ${url}`);
openBrowser(url);
