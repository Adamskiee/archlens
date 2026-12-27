<?php

namespace ArchLens\Core;

use RuntimeException;

class ViewerRenderer
{
    /**
     * @return array{index: string, manifest: string, graphs_count: int}
     */
    public function writeViewer(string $graphsDir, ?string $projectLabel = null): array
    {
        if (! is_dir($graphsDir) && ! mkdir($graphsDir, 0755, true) && ! is_dir($graphsDir)) {
            throw new RuntimeException("Unable to create graphs directory: {$graphsDir}");
        }

        $graphs = $this->discoverGraphs($graphsDir);
        $manifest = [
            'app' => $projectLabel ?: 'ArchLens',
            'updated_at' => date(DATE_ATOM),
            'graphs' => $graphs,
        ];

        $manifestPath = $graphsDir.'/manifest.json';
        $encoded = json_encode($manifest, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES);
        if ($encoded === false) {
            throw new RuntimeException('Failed to encode viewer manifest JSON.');
        }

        $this->atomicWrite($manifestPath, $encoded.PHP_EOL);

        $indexPath = $graphsDir.'/index.html';
        $html = $this->htmlTemplate();
        if (! is_file($indexPath) || file_get_contents($indexPath) !== $html) {
            $this->atomicWrite($indexPath, $html);
        }

        return [
            'index' => $indexPath,
            'manifest' => $manifestPath,
            'graphs_count' => count($graphs),
        ];
    }

    private function atomicWrite(string $path, string $contents): void
    {
        $dir = dirname($path);
        $tmp = tempnam($dir, '.archlens-');
        if ($tmp === false) {
            throw new RuntimeException("Unable to create temporary file in: {$dir}");
        }

        if (file_put_contents($tmp, $contents) === false) {
            @unlink($tmp);
            throw new RuntimeException("Failed to write temporary file: {$tmp}");
        }

        if (! rename($tmp, $path)) {
            @unlink($tmp);
            throw new RuntimeException("Failed to replace file: {$path}");
        }
    }

    /**
     * @return list<array{id: string, title: string, file: string, updated_at: int}>
     */
    private function discoverGraphs(string $dir): array
    {
        $svgFiles = glob($dir.'/*.svg') ?: [];
        $entries = [];

        foreach ($svgFiles as $path) {
            $filename = basename($path);
            $id = basename($filename, '.svg');

            $title = match ($id) {
                'complete' => 'Complete Architecture',
                'diff' => 'Architecture Diff',
                'dependencies' => 'Dependencies',
                default => ucwords(str_replace(['-', '_'], ' ', $id)).' Feature',
            };

            $entries[] = [
                'id' => $id,
                'title' => $title,
                'file' => $filename,
                'updated_at' => filemtime($path) ?: time(),
            ];
        }

        usort($entries, static function (array $a, array $b): int {
            $priority = ['complete' => 0, 'diff' => 1, 'dependencies' => 2];
            $pa = $priority[$a['id']] ?? 10;
            $pb = $priority[$b['id']] ?? 10;

            return $pa !== $pb ? $pa <=> $pb : strcmp($a['title'], $b['title']);
        });

        return $entries;
    }

    private function htmlTemplate(): string
    {
        return <<<'HTML'
<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>ArchLens — Architecture Explorer</title>
    <style>
        :root {
            --bg: #0f172a;
            --surface: #1e293b;
            --surface-hover: #334155;
            --border: #334155;
            --text: #f8fafc;
            --muted: #94a3b8;
            --accent: #38bdf8;
            --canvas-bg: #f8fafc;
        }
        * { box-sizing: border-box; }
        html, body {
            margin: 0;
            padding: 0;
            width: 100%;
            height: 100%;
            overflow: hidden;
            font-family: ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            background: var(--bg);
            color: var(--text);
        }
        .app { display: flex; flex-direction: column; width: 100%; height: 100%; }
        .toolbar {
            display: flex;
            align-items: center;
            gap: 10px;
            flex-wrap: wrap;
            padding: 10px 14px;
            background: var(--bg);
            border-bottom: 1px solid var(--border);
            z-index: 20;
        }
        .brand {
            font-weight: 700;
            font-size: 14px;
            letter-spacing: 0.02em;
            color: var(--accent);
            margin-right: 4px;
            white-space: nowrap;
        }
        .tabs { display: flex; gap: 6px; flex-wrap: wrap; }
        .tab {
            padding: 5px 10px;
            font-size: 12px;
            font-weight: 500;
            background: var(--surface);
            color: var(--muted);
            border: 1px solid var(--border);
            border-radius: 6px;
            cursor: pointer;
            transition: background 0.15s, color 0.15s, border-color 0.15s;
        }
        .tab:hover { background: var(--surface-hover); color: var(--text); }
        .tab.active { background: #0284c7; border-color: #38bdf8; color: #ffffff; }
        .spacer { flex: 1; }
        .search-wrap { display: flex; align-items: center; gap: 6px; }
        .search-input {
            width: 220px;
            padding: 6px 10px;
            font-size: 12px;
            background: var(--surface);
            color: var(--text);
            border: 1px solid var(--border);
            border-radius: 6px;
            outline: none;
        }
        .search-input:focus { border-color: var(--accent); }
        .search-count { font-size: 11px; color: var(--muted); min-width: 56px; }
        .controls { display: flex; align-items: center; gap: 4px; }
        .btn {
            padding: 5px 9px;
            font-size: 12px;
            background: var(--surface);
            color: var(--text);
            border: 1px solid var(--border);
            border-radius: 6px;
            cursor: pointer;
        }
        .btn:hover { background: var(--surface-hover); }
        .zoom-readout {
            font-size: 12px;
            color: var(--muted);
            min-width: 44px;
            text-align: center;
            font-variant-numeric: tabular-nums;
        }
        .status { font-size: 11px; color: var(--muted); white-space: nowrap; }
        .status.live::before {
            content: "● ";
            color: #22c55e;
        }
        .viewport {
            position: relative;
            flex: 1;
            overflow: hidden;
            background: var(--canvas-bg);
            cursor: grab;
        }
        .viewport.dragging { cursor: grabbing; }
        .stage {
            position: absolute;
            top: 0;
            left: 0;
            transform-origin: 0 0;
            will-change: transform;
        }
        .stage svg { display: block; user-select: none; }
        .stage svg .node { cursor: pointer; transition: opacity 0.15s; }
        .stage svg .edge { transition: opacity 0.15s; }
        .stage svg.has-focus .node:not(.focused):not(.neighbor) { opacity: 0.14; }
        .stage svg.has-focus .edge:not(.focused-edge) { opacity: 0.08; }
        .stage svg .node.focused polygon,
        .stage svg .node.focused path,
        .stage svg .node.focused ellipse {
            stroke: #e11d48 !important;
            stroke-width: 3px !important;
        }
        .stage svg .node.search-hit polygon,
        .stage svg .node.search-hit path,
        .stage svg .node.search-hit ellipse {
            stroke: #f59e0b !important;
            stroke-width: 3px !important;
        }
        .stage svg .edge.focused-edge path { stroke-width: 2.5px !important; }
        .inspector {
            position: absolute;
            right: 14px;
            bottom: 14px;
            width: 340px;
            max-height: 55%;
            overflow-y: auto;
            background: rgba(15, 23, 42, 0.95);
            color: var(--text);
            border: 1px solid var(--border);
            border-radius: 10px;
            padding: 12px 14px;
            box-shadow: 0 12px 30px rgba(0, 0, 0, 0.35);
            font-size: 12px;
            z-index: 15;
            display: none;
        }
        .inspector.visible { display: block; }
        .inspector-header {
            display: flex;
            justify-content: space-between;
            align-items: flex-start;
            gap: 8px;
            margin-bottom: 8px;
        }
        .inspector-title { font-size: 14px; font-weight: 700; color: var(--accent); word-break: break-word; }
        .inspector-loc {
            font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
            font-size: 11px;
            color: #cbd5e1;
            background: var(--surface);
            padding: 4px 7px;
            border-radius: 5px;
            margin-bottom: 8px;
            word-break: break-all;
        }
        .inspector-actions { display: flex; gap: 6px; margin-bottom: 10px; }
        .inspector-section { margin-top: 8px; }
        .inspector-section h4 {
            margin: 0 0 5px 0;
            font-size: 11px;
            text-transform: uppercase;
            letter-spacing: 0.05em;
            color: var(--muted);
        }
        .chip-list { display: flex; flex-wrap: wrap; gap: 5px; }
        .chip {
            padding: 3px 7px;
            font-size: 11px;
            background: var(--surface);
            color: var(--text);
            border: 1px solid var(--border);
            border-radius: 5px;
            cursor: pointer;
        }
        .chip:hover { border-color: var(--accent); color: var(--accent); }
        .hint {
            position: absolute;
            left: 14px;
            bottom: 14px;
            background: rgba(15, 23, 42, 0.82);
            color: #cbd5e1;
            padding: 6px 10px;
            border-radius: 6px;
            font-size: 11px;
            pointer-events: none;
        }
        .empty { display: grid; place-items: center; height: 100%; color: #475569; font-size: 14px; }
    </style>
</head>
<body>
<div class="app">
    <header class="toolbar">
        <span class="brand" id="app-title">ArchLens</span>
        <nav class="tabs" id="tabs"></nav>
        <div class="spacer"></div>
        <div class="search-wrap">
            <input id="search" class="search-input" type="search" placeholder="Search node (press /)..." />
            <span id="search-count" class="search-count"></span>
        </div>
        <div class="controls">
            <button class="btn" id="zoom-out" title="Zoom out (-)">-</button>
            <span class="zoom-readout" id="zoom-readout">100%</span>
            <button class="btn" id="zoom-in" title="Zoom in (+)">+</button>
            <button class="btn" id="fit-btn" title="Fit to screen (0)">Fit</button>
            <button class="btn" id="reset-btn" title="Clear focus (Esc)">Clear</button>
        </div>
        <span class="status" id="updated-at"></span>
    </header>

    <main class="viewport" id="viewport">
        <div class="stage" id="stage"></div>
        <div class="hint">Scroll to zoom · Drag to pan · Click node to trace connections · / search · 0 fit · Esc clear</div>
        <aside class="inspector" id="inspector">
            <div class="inspector-header">
                <div class="inspector-title" id="insp-title"></div>
                <button class="btn" id="insp-close">×</button>
            </div>
            <div class="inspector-loc" id="insp-loc"></div>
            <div class="inspector-actions">
                <button class="btn" id="copy-nvim">Copy Neovim cmd</button>
                <button class="btn" id="center-node">Center</button>
            </div>
            <div class="inspector-section">
                <h4 id="insp-in-heading">Incoming</h4>
                <div class="chip-list" id="insp-in"></div>
            </div>
            <div class="inspector-section">
                <h4 id="insp-out-heading">Outgoing</h4>
                <div class="chip-list" id="insp-out"></div>
            </div>
        </aside>
    </main>
</div>

<script>
(() => {
    const tabsEl = document.getElementById('tabs');
    const stageEl = document.getElementById('stage');
    const viewportEl = document.getElementById('viewport');
    const searchEl = document.getElementById('search');
    const searchCountEl = document.getElementById('search-count');
    const zoomReadoutEl = document.getElementById('zoom-readout');
    const updatedAtEl = document.getElementById('updated-at');
    const appTitleEl = document.getElementById('app-title');
    const inspectorEl = document.getElementById('inspector');
    const inspTitleEl = document.getElementById('insp-title');
    const inspLocEl = document.getElementById('insp-loc');
    const inspInEl = document.getElementById('insp-in');
    const inspOutEl = document.getElementById('insp-out');
    const inspInHeading = document.getElementById('insp-in-heading');
    const inspOutHeading = document.getElementById('insp-out-heading');
    const copyNvimBtn = document.getElementById('copy-nvim');
    const centerNodeBtn = document.getElementById('center-node');

    let graphs = [];
    let activeGraphId = null;
    let svgEl = null;
    let nodeMap = new Map();
    let edges = [];
    let focusedNodeId = null;
    let searchHits = [];
    let searchIndex = 0;

    let scale = 1;
    let tx = 0;
    let ty = 0;
    let dragging = false;
    let dragStartX = 0;
    let dragStartY = 0;
    let dragMoved = false;

    function applyTransform() {
        stageEl.style.transform = `translate(${tx}px, ${ty}px) scale(${scale})`;
        zoomReadoutEl.textContent = `${Math.round(scale * 100)}%`;
        if (activeGraphId) {
            try {
                sessionStorage.setItem(`arch_view_${activeGraphId}`, JSON.stringify({ scale, tx, ty }));
            } catch {}
        }
    }

    function getSvgDimensions() {
        if (!svgEl) return { w: 1000, h: 1000 };
        const vb = svgEl.viewBox && svgEl.viewBox.baseVal;
        if (vb && vb.width > 0 && vb.height > 0) {
            return { w: vb.width, h: vb.height };
        }
        const rect = svgEl.getBoundingClientRect();
        return { w: rect.width / scale || 1000, h: rect.height / scale || 1000 };
    }

    function fitToScreen() {
        if (!svgEl) return;
        const vw = viewportEl.clientWidth;
        const vh = viewportEl.clientHeight;
        const { w, h } = getSvgDimensions();
        const pad = 28;
        scale = Math.min((vw - pad * 2) / w, (vh - pad * 2) / h, 1.25);
        scale = Math.max(scale, 0.08);
        tx = (vw - w * scale) / 2;
        ty = (vh - h * scale) / 2;
        applyTransform();
    }

    function zoomAt(factor, clientX, clientY) {
        const rect = viewportEl.getBoundingClientRect();
        const x = clientX - rect.left;
        const y = clientY - rect.top;
        const nextScale = Math.min(Math.max(scale * factor, 0.06), 8);
        const ratio = nextScale / scale;
        tx = x - (x - tx) * ratio;
        ty = y - (y - ty) * ratio;
        scale = nextScale;
        applyTransform();
    }

    function centerOnElement(el) {
        if (!el || !svgEl) return;
        const vw = viewportEl.clientWidth;
        const vh = viewportEl.clientHeight;
        const vpRect = viewportEl.getBoundingClientRect();
        const elRect = el.getBoundingClientRect();
        const cx = elRect.left - vpRect.left + elRect.width / 2;
        const cy = elRect.top - vpRect.top + elRect.height / 2;
        const targetScale = Math.max(scale, 0.9);
        const ratio = targetScale / scale;
        tx = vw / 2 - (cx - tx) * ratio;
        ty = vh / 2 - (cy - ty) * ratio;
        scale = targetScale;
        applyTransform();
    }

    function parseSvgGraph() {
        nodeMap = new Map();
        edges = [];
        if (!svgEl) return;

        svgEl.querySelectorAll('g.node').forEach((nodeEl) => {
            const titleEl = nodeEl.querySelector('title');
            if (!titleEl) return;
            const id = titleEl.textContent.trim();
            const label = Array.from(nodeEl.querySelectorAll('text'))
                .map((t) => t.textContent.trim())
                .filter(Boolean)
                .join(' ');
            const linkEl = nodeEl.querySelector('a');
            const tooltip = linkEl
                ? (linkEl.getAttribute('xlink:title') || linkEl.getAttribute('title') || '')
                : '';

            nodeMap.set(id, { id, label: label || id, tooltip, el: nodeEl });
            nodeEl.addEventListener('click', (event) => {
                if (dragMoved) return;
                event.stopPropagation();
                focusNode(id);
            });
        });

        svgEl.querySelectorAll('g.edge').forEach((edgeEl) => {
            const titleEl = edgeEl.querySelector('title');
            if (!titleEl) return;
            const parts = titleEl.textContent.trim().split('->');
            if (parts.length !== 2) return;
            const from = parts[0].trim();
            const to = parts[1].trim();
            const label = Array.from(edgeEl.querySelectorAll('text'))
                .map((t) => t.textContent.trim())
                .filter(Boolean)
                .join(' ');
            edges.push({ from, to, label, el: edgeEl });
        });
    }

    function clearFocus() {
        focusedNodeId = null;
        if (svgEl) {
            svgEl.classList.remove('has-focus');
            svgEl.querySelectorAll('.focused, .neighbor, .focused-edge, .search-hit').forEach((el) => {
                el.classList.remove('focused', 'neighbor', 'focused-edge', 'search-hit');
            });
        }
        inspectorEl.classList.remove('visible');
        searchEl.value = '';
        searchCountEl.textContent = '';
        searchHits = [];
    }

    function focusNode(id, shouldCenter = false) {
        const node = nodeMap.get(id);
        if (!node || !svgEl) return;
        focusedNodeId = id;

        svgEl.classList.add('has-focus');
        svgEl.querySelectorAll('.focused, .neighbor, .focused-edge').forEach((el) => {
            el.classList.remove('focused', 'neighbor', 'focused-edge');
        });

        node.el.classList.add('focused');

        const incoming = [];
        const outgoing = [];

        edges.forEach((edge) => {
            if (edge.to === id) {
                edge.el.classList.add('focused-edge');
                const src = nodeMap.get(edge.from);
                if (src) {
                    src.el.classList.add('neighbor');
                    incoming.push({ node: src, label: edge.label });
                }
            }
            if (edge.from === id) {
                edge.el.classList.add('focused-edge');
                const dst = nodeMap.get(edge.to);
                if (dst) {
                    dst.el.classList.add('neighbor');
                    outgoing.push({ node: dst, label: edge.label });
                }
            }
        });

        inspTitleEl.textContent = node.label;
        inspLocEl.textContent = node.tooltip || node.id;
        const hasFile = node.tooltip && (node.tooltip.includes('.php') || node.tooltip.includes('.tsx'));
        copyNvimBtn.style.display = hasFile ? 'inline-block' : 'none';

        inspInHeading.textContent = `Incoming (${incoming.length})`;
        inspOutHeading.textContent = `Outgoing (${outgoing.length})`;
        renderChips(inspInEl, incoming);
        renderChips(inspOutEl, outgoing);
        inspectorEl.classList.add('visible');

        if (shouldCenter) {
            centerOnElement(node.el);
        }
    }

    function renderChips(container, items) {
        container.innerHTML = '';
        if (items.length === 0) {
            const none = document.createElement('span');
            none.style.color = '#64748b';
            none.textContent = 'None';
            container.appendChild(none);
            return;
        }
        items.forEach(({ node, label }) => {
            const btn = document.createElement('button');
            btn.className = 'chip';
            btn.textContent = label ? `${node.label} (${label})` : node.label;
            btn.addEventListener('click', () => focusNode(node.id, true));
            container.appendChild(btn);
        });
    }

    function runSearch(advance = false) {
        if (!svgEl) return;
        const q = searchEl.value.trim().toLowerCase();
        svgEl.querySelectorAll('.search-hit').forEach((el) => el.classList.remove('search-hit'));

        if (!q) {
            searchCountEl.textContent = '';
            searchHits = [];
            if (!focusedNodeId) svgEl.classList.remove('has-focus');
            return;
        }

        const hits = [];
        nodeMap.forEach((node) => {
            const haystack = `${node.label} ${node.tooltip}`.toLowerCase();
            if (haystack.includes(q)) {
                hits.push(node);
                node.el.classList.add('search-hit');
            }
        });

        searchHits = hits;
        if (hits.length === 0) {
            searchCountEl.textContent = '0 hits';
            return;
        }

        searchIndex = advance ? (searchIndex + 1) % hits.length : 0;
        searchCountEl.textContent = `${searchIndex + 1} / ${hits.length}`;
        focusNode(hits[searchIndex].id, true);
    }

    function sanitizeSvg(svgText) {
        const doc = new DOMParser().parseFromString(svgText, 'image/svg+xml');
        if (doc.querySelector('parsererror')) {
            return null;
        }
        const root = doc.documentElement;
        if (!root || root.tagName.toLowerCase() !== 'svg') {
            return null;
        }

        root.querySelectorAll('script, foreignObject').forEach((el) => el.remove());

        const elements = [root, ...root.querySelectorAll('*')];
        for (const el of elements) {
            for (const attr of Array.from(el.attributes)) {
                const name = attr.name.toLowerCase();
                if (name.startsWith('on')) {
                    el.removeAttribute(attr.name);
                } else if (name === 'href' || name === 'xlink:href') {
                    const value = attr.value.trim().toLowerCase();
                    if (value.startsWith('javascript:')) {
                        el.removeAttribute(attr.name);
                    }
                }
            }
        }

        return document.importNode(root, true);
    }

    async function loadGraph(graphId) {
        const graph = graphs.find((g) => g.id === graphId) || graphs[0];
        if (!graph) {
            stageEl.innerHTML = '<div class="empty">No SVG diagrams found. Run <code>archlens map</code>.</div>';
            return;
        }

        const previousFocus = focusedNodeId;
        activeGraphId = graph.id;
        window.location.hash = graph.id;
        try { localStorage.setItem('arch_last_graph', graph.id); } catch {}

        tabsEl.querySelectorAll('.tab').forEach((t) => {
            t.classList.toggle('active', t.dataset.id === graph.id);
        });

        clearFocus();
        const res = await fetch(`${graph.file}?t=${Date.now()}`);
        const svgText = await res.text();
        const sanitizedSvg = sanitizeSvg(svgText);
        stageEl.innerHTML = '';
        if (!sanitizedSvg) {
            stageEl.innerHTML = '<div class="empty">Invalid SVG diagram.</div>';
            svgEl = null;
            return;
        }
        stageEl.appendChild(sanitizedSvg);
        svgEl = sanitizedSvg;

        if (!svgEl) return;
        const { w, h } = getSvgDimensions();
        svgEl.setAttribute('width', `${w}px`);
        svgEl.setAttribute('height', `${h}px`);

        parseSvgGraph();

        let restored = false;
        try {
            const saved = sessionStorage.getItem(`arch_view_${graph.id}`);
            if (saved) {
                const parsed = JSON.parse(saved);
                if (typeof parsed.scale === 'number' && typeof parsed.tx === 'number' && typeof parsed.ty === 'number') {
                    scale = parsed.scale;
                    tx = parsed.tx;
                    ty = parsed.ty;
                    applyTransform();
                    restored = true;
                }
            }
        } catch {}

        if (!restored) {
            fitToScreen();
        }

        if (previousFocus && nodeMap.has(previousFocus)) {
            focusNode(previousFocus, false);
        }
    }

    async function refreshManifest(preserveActive = false) {
        try {
            const res = await fetch(`manifest.json?t=${Date.now()}`);
            const manifest = await res.json();
            graphs = manifest.graphs || [];
            if (manifest.app) {
                appTitleEl.textContent = `${manifest.app}`;
                document.title = `${manifest.app} — ArchLens`;
            }
            if (manifest.updated_at) {
                const d = new Date(manifest.updated_at);
                updatedAtEl.textContent = `Updated ${d.toLocaleTimeString()}`;
            }
        } catch {
            graphs = [];
        }

        tabsEl.innerHTML = '';
        graphs.forEach((g) => {
            const btn = document.createElement('button');
            btn.className = 'tab';
            btn.dataset.id = g.id;
            btn.textContent = g.title;
            btn.addEventListener('click', () => loadGraph(g.id));
            tabsEl.appendChild(btn);
        });

        const hashId = window.location.hash.replace(/^#/, '');
        let savedId = null;
        try { savedId = localStorage.getItem('arch_last_graph'); } catch {}
        const target = (preserveActive && activeGraphId && graphs.find((g) => g.id === activeGraphId)?.id)
            || graphs.find((g) => g.id === hashId)?.id
            || graphs.find((g) => g.id === savedId)?.id
            || graphs[0]?.id;

        if (target) {
            await loadGraph(target);
        } else {
            stageEl.innerHTML = '<div class="empty">No diagrams found yet. Run archlens map.</div>';
        }
    }

    function connectLiveReload() {
        if (typeof EventSource === 'undefined' || window.location.protocol === 'file:') return;
        const source = new EventSource('/__events');
        source.addEventListener('open', () => updatedAtEl.classList.add('live'));
        source.addEventListener('rebuild', () => {
            void refreshManifest(true);
        });
        source.addEventListener('error', () => updatedAtEl.classList.remove('live'));
    }

    viewportEl.addEventListener('wheel', (event) => {
        event.preventDefault();
        const factor = event.deltaY < 0 ? 1.15 : 1 / 1.15;
        zoomAt(factor, event.clientX, event.clientY);
    }, { passive: false });

    viewportEl.addEventListener('mousedown', (event) => {
        if (event.button !== 0) return;
        dragging = true;
        dragMoved = false;
        dragStartX = event.clientX - tx;
        dragStartY = event.clientY - ty;
        viewportEl.classList.add('dragging');
    });

    window.addEventListener('mousemove', (event) => {
        if (!dragging) return;
        const nextTx = event.clientX - dragStartX;
        const nextTy = event.clientY - dragStartY;
        if (Math.abs(nextTx - tx) > 3 || Math.abs(nextTy - ty) > 3) {
            dragMoved = true;
        }
        tx = nextTx;
        ty = nextTy;
        applyTransform();
    });

    window.addEventListener('mouseup', () => {
        if (!dragging) return;
        dragging = false;
        viewportEl.classList.remove('dragging');
    });

    viewportEl.addEventListener('click', () => {
        if (dragMoved) return;
        if (focusedNodeId) clearFocus();
    });

    document.getElementById('zoom-in').addEventListener('click', () => {
        const r = viewportEl.getBoundingClientRect();
        zoomAt(1.25, r.left + r.width / 2, r.top + r.height / 2);
    });
    document.getElementById('zoom-out').addEventListener('click', () => {
        const r = viewportEl.getBoundingClientRect();
        zoomAt(1 / 1.25, r.left + r.width / 2, r.top + r.height / 2);
    });
    document.getElementById('fit-btn').addEventListener('click', fitToScreen);
    document.getElementById('reset-btn').addEventListener('click', clearFocus);
    document.getElementById('insp-close').addEventListener('click', clearFocus);

    centerNodeBtn.addEventListener('click', () => {
        const node = focusedNodeId && nodeMap.get(focusedNodeId);
        if (node) centerOnElement(node.el);
    });

    copyNvimBtn.addEventListener('click', async () => {
        const node = focusedNodeId && nodeMap.get(focusedNodeId);
        if (!node || !node.tooltip) return;
        const shellQuote = (value) => `'${String(value).replace(/'/g, "'\\''")}'`;
        const lastColon = node.tooltip.lastIndexOf(':');
        const possibleLine = lastColon > 0 ? node.tooltip.slice(lastColon + 1) : '';
        const hasLine = /^\d+$/.test(possibleLine);
        const file = hasLine ? node.tooltip.slice(0, lastColon) : node.tooltip;
        const line = hasLine ? possibleLine : '';
        const cmd = line ? `nvim +${line} ${shellQuote(file)}` : `nvim ${shellQuote(file)}`;
        try {
            await navigator.clipboard.writeText(cmd);
            copyNvimBtn.textContent = 'Copied!';
            setTimeout(() => { copyNvimBtn.textContent = 'Copy Neovim cmd'; }, 1200);
        } catch {
            window.prompt('Copy Neovim command:', cmd);
        }
    });

    searchEl.addEventListener('input', () => runSearch(false));
    searchEl.addEventListener('keydown', (event) => {
        if (event.key === 'Enter') {
            event.preventDefault();
            runSearch(true);
        } else if (event.key === 'Escape') {
            searchEl.blur();
            clearFocus();
        }
    });

    window.addEventListener('keydown', (event) => {
        if (document.activeElement === searchEl) return;
        if (event.key === '/') {
            event.preventDefault();
            searchEl.focus();
            searchEl.select();
        } else if (event.key === '0') {
            fitToScreen();
        } else if (event.key === '+' || event.key === '=') {
            const r = viewportEl.getBoundingClientRect();
            zoomAt(1.2, r.left + r.width / 2, r.top + r.height / 2);
        } else if (event.key === '-') {
            const r = viewportEl.getBoundingClientRect();
            zoomAt(1 / 1.2, r.left + r.width / 2, r.top + r.height / 2);
        } else if (event.key === 'Escape') {
            clearFocus();
        }
    });

    void refreshManifest(false);
    connectLiveReload();
})();
</script>
</body>
</html>
HTML;
    }
}
