<?php

namespace ArchLens\Core;

use RuntimeException;
use Symfony\Component\Process\Process;

class DiffRenderer
{
    /**
     * Layer order, tags, and shapes mirroring DotRenderer (Complete Architecture).
     *
     * @var array<string, array{tag: string, shape: string}>
     */
    private const LAYER_STYLES = [
        'route' => ['tag' => 'Route', 'shape' => 'box'],
        'middleware' => ['tag' => 'Middleware', 'shape' => 'box'],
        'controller' => ['tag' => 'Controller', 'shape' => 'box'],
        'request' => ['tag' => 'Request', 'shape' => 'box'],
        'action' => ['tag' => 'Action', 'shape' => 'box'],
        'policy' => ['tag' => 'Policy', 'shape' => 'box'],
        'query' => ['tag' => 'Query', 'shape' => 'box'],
        'service' => ['tag' => 'Service', 'shape' => 'box'],
        'model' => ['tag' => 'Model', 'shape' => 'component'],
        'event' => ['tag' => 'Event', 'shape' => 'box'],
        'listener' => ['tag' => 'Listener', 'shape' => 'box'],
        'job' => ['tag' => 'Job', 'shape' => 'box'],
        'notification' => ['tag' => 'Notification', 'shape' => 'box'],
        'mail' => ['tag' => 'Mail', 'shape' => 'box'],
        'provider' => ['tag' => 'Provider', 'shape' => 'box'],
        'command' => ['tag' => 'Command', 'shape' => 'box'],
        'page' => ['tag' => 'Page', 'shape' => 'note'],
        'view' => ['tag' => 'View', 'shape' => 'note'],
        'table' => ['tag' => 'Table', 'shape' => 'cylinder'],
        'other' => ['tag' => 'Class', 'shape' => 'box'],
    ];

    /**
     * @var array<string, array{fill: string, border: string, font: string, prefix: string}>
     */
    private const STATUS_PALETTE = [
        'added' => ['fill' => '#DCFCE7', 'border' => '#16A34A', 'font' => '#14532D', 'prefix' => '+ '],
        'removed' => ['fill' => '#FEE2E2', 'border' => '#DC2626', 'font' => '#7F1D1D', 'prefix' => '- '],
        'modified' => ['fill' => '#FEF3C7', 'border' => '#D97706', 'font' => '#78350F', 'prefix' => '~ '],
        'context' => ['fill' => '#F1F5F9', 'border' => '#94A3B8', 'font' => '#475569', 'prefix' => ''],
    ];

    public function renderText(GraphDiff $diff): string
    {
        if ($diff->isEmpty()) {
            return 'No architectural changes detected.';
        }

        $data = $diff->toArray();
        $s = $data['summary'];
        $lines = [
            sprintf(
                'Architecture Diff: +%d -%d ~%d nodes, +%d -%d ~%d edges',
                $s['added_nodes'],
                $s['removed_nodes'],
                $s['modified_nodes'],
                $s['added_edges'],
                $s['removed_edges'],
                $s['modified_edges'],
            ),
            '',
        ];

        foreach ($data['nodes']['added'] as $node) {
            $lines[] = "+ [{$node['layer']}] {$node['id']}";
        }
        foreach ($data['nodes']['removed'] as $node) {
            $lines[] = "- [{$node['layer']}] {$node['id']}";
        }
        foreach ($data['nodes']['modified'] as $change) {
            $fields = implode(', ', $change['changed_fields']);
            $lines[] = "~ [{$change['after']['layer']}] {$change['id']} ({$fields})";
            foreach ($change['signal_changes'] as $sig) {
                $lines[] = '    signal '.$sig['field'].': '.json_encode($sig['before']).' -> '.json_encode($sig['after']);
            }
        }
        foreach ($data['edges']['added'] as $edge) {
            $lines[] = "+ edge {$edge['from']} --{$edge['kind']}--> {$edge['to']}";
        }
        foreach ($data['edges']['removed'] as $edge) {
            $lines[] = "- edge {$edge['from']} --{$edge['kind']}--> {$edge['to']}";
        }
        foreach ($data['edges']['modified'] as $change) {
            $edge = $change['after'];
            $fields = implode(', ', $change['changed_fields']);
            $lines[] = "~ edge {$edge['from']} --{$edge['kind']}--> {$edge['to']} ({$fields})";
        }

        if (isset($data['impact'])) {
            $removedHits = $data['impact']['removed_on_base'] ?? [];
            $modifiedHits = $data['impact']['modified_on_head'] ?? [];
            if ($removedHits !== [] || $modifiedHits !== []) {
                $lines[] = '';
                $lines[] = 'Impact:';
                foreach ($removedHits as $hit) {
                    $kind = $hit['edge']['kind'] ?? 'unknown';
                    $lines[] = "  [base removed] {$hit['node_id']} -> {$hit['target_id']} ({$kind})";
                }
                foreach ($modifiedHits as $hit) {
                    $kind = $hit['edge']['kind'] ?? 'unknown';
                    $lines[] = "  [head modified] {$hit['node_id']} -> {$hit['target_id']} ({$kind})";
                }
            }
        }

        return implode("\n", $lines);
    }

    public function renderMarkdown(GraphDiff $diff): string
    {
        if ($diff->isEmpty()) {
            return "# Architecture Diff\n\nNo architectural changes detected.";
        }

        $data = $diff->toArray();
        $s = $data['summary'];
        $lines = [
            '# Architecture Diff',
            '',
            "- **Nodes:** +{$s['added_nodes']} added, -{$s['removed_nodes']} removed, ~{$s['modified_nodes']} modified",
            "- **Edges:** +{$s['added_edges']} added, -{$s['removed_edges']} removed, ~{$s['modified_edges']} modified",
        ];

        if ($data['nodes']['added'] !== []) {
            $lines[] = '';
            $lines[] = '## Added Nodes';
            foreach ($data['nodes']['added'] as $node) {
                $lines[] = "- `[{$node['layer']}]` `{$node['id']}`";
            }
        }
        if ($data['nodes']['removed'] !== []) {
            $lines[] = '';
            $lines[] = '## Removed Nodes';
            foreach ($data['nodes']['removed'] as $node) {
                $lines[] = "- `[{$node['layer']}]` `{$node['id']}`";
            }
        }
        if ($data['nodes']['modified'] !== []) {
            $lines[] = '';
            $lines[] = '## Modified Nodes';
            foreach ($data['nodes']['modified'] as $change) {
                $fields = implode(', ', $change['changed_fields']);
                $lines[] = "- `[{$change['after']['layer']}]` `{$change['id']}` ({$fields})";
                foreach ($change['signal_changes'] as $sig) {
                    $lines[] = '  - `'.$sig['field'].'`: `'.json_encode($sig['before']).'` → `'.json_encode($sig['after']).'`';
                }
            }
        }
        if ($data['edges']['added'] !== []) {
            $lines[] = '';
            $lines[] = '## Added Edges';
            foreach ($data['edges']['added'] as $edge) {
                $lines[] = "- `{$edge['from']}` —`{$edge['kind']}`→ `{$edge['to']}`";
            }
        }
        if ($data['edges']['removed'] !== []) {
            $lines[] = '';
            $lines[] = '## Removed Edges';
            foreach ($data['edges']['removed'] as $edge) {
                $lines[] = "- `{$edge['from']}` —`{$edge['kind']}`→ `{$edge['to']}`";
            }
        }
        if ($data['edges']['modified'] !== []) {
            $lines[] = '';
            $lines[] = '## Modified Edges';
            foreach ($data['edges']['modified'] as $change) {
                $edge = $change['after'];
                $fields = implode(', ', $change['changed_fields']);
                $lines[] = "- `{$edge['from']}` —`{$edge['kind']}`→ `{$edge['to']}` ({$fields})";
            }
        }

        return implode("\n", $lines);
    }

    /**
     * Renders diff.dot organized with the same domain clusters, shared Models &
     * Database Tables cluster, layer ordering, shapes, and legend style as
     * Complete Architecture (`DotRenderer`).
     */
    public function renderDot(
        GraphDiff $diff,
        ArchitectureGraph $base,
        ArchitectureGraph $head,
        string $title = 'Architecture Diff',
        string $rankdir = 'LR',
    ): string {
        $data = $diff->toArray();
        $statusById = [];
        $changedFieldsById = [];
        $nodeData = [];

        foreach ($base->nodes() as $node) {
            $nodeData[(string) $node['id']] = $node;
        }
        foreach ($head->nodes() as $node) {
            $nodeData[(string) $node['id']] = $node;
        }

        foreach ($data['nodes']['added'] as $node) {
            $statusById[(string) $node['id']] = 'added';
        }
        foreach ($data['nodes']['removed'] as $node) {
            $statusById[(string) $node['id']] = 'removed';
        }
        foreach ($data['nodes']['modified'] as $change) {
            $id = (string) $change['id'];
            $statusById[$id] = 'modified';
            $changedFieldsById[$id] = $change['changed_fields'] ?? [];
        }

        $includedIds = array_fill_keys(array_keys($statusById), true);
        foreach ([$base, $head] as $graph) {
            foreach ($graph->edges() as $edge) {
                $from = (string) $edge['from'];
                $to = (string) $edge['to'];
                if (isset($statusById[$from]) || isset($statusById[$to])) {
                    $includedIds[$from] = true;
                    $includedIds[$to] = true;
                }
            }
        }

        $lines = [
            'digraph ArchLens {',
            '    graph [',
            '        label="'.$this->escapeDot($title).'",',
            '        labelloc="t",',
            '        fontsize=18,',
            '        fontname="Helvetica",',
            '        rankdir="'.$this->escapeDot($rankdir).'",',
            '        compound=true,',
            '        concentrate=true,',
            '        pad="0.35",',
            '        nodesep="0.35",',
            '        ranksep="1.0",',
            '        splines=true,',
            '        bgcolor="#FFFFFF"',
            '    ];',
            '    node [fontname="Helvetica", fontsize=10, style="filled,rounded", margin="0.14,0.08"];',
            '    edge [fontname="Helvetica", fontsize=9, arrowsize=0.72];',
            '',
        ];

        $this->appendDomainClusters($lines, $includedIds, $nodeData, $statusById, $changedFieldsById);

        foreach ($data['edges']['added'] as $edge) {
            $this->appendEdgeLine($lines, $edge, 'added', $includedIds);
        }
        foreach ($data['edges']['removed'] as $edge) {
            $this->appendEdgeLine($lines, $edge, 'removed', $includedIds);
        }
        foreach ($data['edges']['modified'] as $change) {
            $this->appendEdgeLine($lines, $change['after'], 'modified', $includedIds);
        }

        $lines[] = '';
        $lines[] = '    subgraph cluster_legend {';
        $lines[] = '        label="Legend";';
        $lines[] = '        style="rounded";';
        $lines[] = '        color="#CBD5E1";';
        $lines[] = '        fontsize=10;';
        $lines[] = '        legend_a [label="Added", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_b [label="Removed", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_c [label="Modified", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_d [label="Context", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_a -> legend_b [style=solid, color="#16A34A", label="added"];';
        $lines[] = '        legend_b -> legend_c [style=dashed, color="#DC2626", label="removed"];';
        $lines[] = '        legend_c -> legend_d [style=bold, color="#D97706", label="modified"];';
        $lines[] = '    }';
        $lines[] = '}';

        return implode(PHP_EOL, $lines).PHP_EOL;
    }

    /**
     * @param  list<string>  $lines
     * @param  array<string, bool>  $includedIds
     * @param  array<string, array<string, mixed>>  $nodeData
     * @param  array<string, string>  $statusById
     * @param  array<string, list<string>>  $changedFieldsById
     */
    private function appendDomainClusters(
        array &$lines,
        array $includedIds,
        array $nodeData,
        array $statusById,
        array $changedFieldsById,
    ): void {
        $domains = [];
        $sharedData = [];

        foreach (array_keys($includedIds) as $id) {
            if (! isset($nodeData[$id])) {
                continue;
            }
            $node = $nodeData[$id];
            if (in_array((string) $node['layer'], ['model', 'table'], true)) {
                $sharedData[] = $node;

                continue;
            }

            $domain = is_string($node['domain'] ?? null) && $node['domain'] !== '' ? $node['domain'] : 'Core';
            $domains[$domain][] = $node;
        }

        ksort($domains);
        // Place Core/Web after named feature domains to match Complete Architecture.
        foreach (['Core', 'Web'] as $trailing) {
            if (isset($domains[$trailing])) {
                $val = $domains[$trailing];
                unset($domains[$trailing]);
                $domains[$trailing] = $val;
            }
        }

        $layerRank = array_flip(array_keys(self::LAYER_STYLES));
        $sortNodes = static function (array &$nodes) use ($layerRank): void {
            usort($nodes, static function (array $a, array $b) use ($layerRank): int {
                $ra = $layerRank[$a['layer']] ?? 99;
                $rb = $layerRank[$b['layer']] ?? 99;

                return $ra !== $rb ? $ra <=> $rb : strcmp((string) $a['label'], (string) $b['label']);
            });
        };

        foreach ($domains as $domain => $nodes) {
            $clusterName = 'cluster_domain_'.preg_replace('/[^a-zA-Z0-9_]/', '_', strtolower($domain));
            $lines[] = "    subgraph {$clusterName} {";
            $lines[] = '        label="'.$this->escapeDot($domain.' Domain').'";';
            $lines[] = '        style="rounded,filled";';
            $lines[] = '        color="#94A3B8";';
            $lines[] = '        fillcolor="#F8FAFC";';
            $lines[] = '        fontsize=13;';

            $sortNodes($nodes);
            foreach ($nodes as $node) {
                $id = (string) $node['id'];
                $lines[] = $this->formatNodeLine($node, $statusById[$id] ?? 'context', $changedFieldsById[$id] ?? []);
            }

            $lines[] = '    }';
            $lines[] = '';
        }

        if ($sharedData !== []) {
            $lines[] = '    subgraph cluster_shared_data {';
            $lines[] = '        label="Models & Database Tables";';
            $lines[] = '        style="rounded,filled";';
            $lines[] = '        color="#D97706";';
            $lines[] = '        fillcolor="#FFFBEB";';
            $lines[] = '        fontsize=13;';

            $sortNodes($sharedData);
            foreach ($sharedData as $node) {
                $id = (string) $node['id'];
                $lines[] = $this->formatNodeLine($node, $statusById[$id] ?? 'context', $changedFieldsById[$id] ?? []);
            }

            $lines[] = '    }';
            $lines[] = '';
        }
    }

    /**
     * @param  array<string, mixed>  $node
     * @param  list<string>  $changedFields
     */
    private function formatNodeLine(array $node, string $status, array $changedFields): string
    {
        $layer = (string) ($node['layer'] ?? 'other');
        $style = self::LAYER_STYLES[$layer] ?? self::LAYER_STYLES['other'];
        $palette = self::STATUS_PALETTE[$status] ?? self::STATUS_PALETTE['context'];

        $nodeStyle = $style['shape'] === 'cylinder' ? 'filled' : 'filled,rounded';
        if ($status === 'removed') {
            $nodeStyle .= ',dashed';
        }

        $label = $this->formatNodeLabel($node, $style['tag'], $palette['prefix'], $changedFields);
        $file = is_string($node['file'] ?? null) ? $node['file'] : null;
        $line = isset($node['line']) ? (int) $node['line'] : null;
        $tooltip = $file !== null ? $file.($line !== null ? ':'.$line : '') : (string) $node['id'];

        return sprintf(
            '        %s [label="%s", shape="%s", style="%s", fillcolor="%s", color="%s", fontcolor="%s", tooltip="%s"];',
            $this->dotId((string) $node['id']),
            $this->escapeDot($label),
            $style['shape'],
            $nodeStyle,
            $palette['fill'],
            $palette['border'],
            $palette['font'],
            $this->escapeDot($tooltip),
        );
    }

    /**
     * @param  array<string, mixed>  $node
     * @param  list<string>  $changedFields
     */
    private function formatNodeLabel(array $node, string $layerTag, string $prefix, array $changedFields): string
    {
        $layer = (string) ($node['layer'] ?? 'other');
        if ($layer === 'route') {
            $methods = is_array($node['meta']['methods'] ?? null) ? implode('|', $node['meta']['methods']) : '';
            $uri = (string) ($node['meta']['uri'] ?? $node['label']);
            $routeName = is_string($node['meta']['name'] ?? null) ? $node['meta']['name'] : null;
            $headline = $prefix.trim($methods !== '' ? "{$methods} {$uri}" : $uri);

            $subParts = [];
            if ($routeName !== null && $routeName !== '') {
                $subParts[] = $routeName;
            }
            if ($changedFields !== []) {
                $subParts[] = '['.implode(', ', $changedFields).']';
            }

            return $subParts !== [] ? $headline."\n".implode(' · ', $subParts) : $headline;
        }

        $header = "{$prefix}«{$layerTag}»\n{$node['label']}";
        if ($changedFields !== []) {
            $header .= "\n[".implode(', ', $changedFields).']';
        }

        return $header;
    }

    /**
     * @param  list<string>  $lines
     * @param  array<string, mixed>  $edge
     * @param  array<string, bool>  $includedIds
     */
    private function appendEdgeLine(array &$lines, array $edge, string $status, array $includedIds): void
    {
        $from = (string) ($edge['from'] ?? '');
        $to = (string) ($edge['to'] ?? '');
        if (! isset($includedIds[$from]) || ! isset($includedIds[$to])) {
            return;
        }

        [$style, $color] = match ($status) {
            'added' => ['solid', '#16A34A'],
            'removed' => ['dashed', '#DC2626'],
            'modified' => ['bold', '#D97706'],
            default => ['solid', '#CBD5E1'],
        };

        $label = (string) ($edge['kind'] ?? '');
        $rawLabel = is_string($edge['label'] ?? null) ? $edge['label'] : '';
        if ($label === 'route_action' && $rawLabel !== '') {
            $label = $rawLabel.'()';
        }

        $lines[] = sprintf(
            '    %s -> %s [style="%s", color="%s", fontcolor="%s", label="%s"];',
            $this->dotId($from),
            $this->dotId($to),
            $style,
            $color,
            $color,
            $this->escapeDot($label),
        );
    }

    /**
     * @return array{dot: string, svg: ?string, svg_error: ?string}
     */
    public function writeFiles(
        GraphDiff $diff,
        ArchitectureGraph $base,
        ArchitectureGraph $head,
        string $dotPath,
        string $title = 'Architecture Diff',
        bool $renderSvg = true,
        ?string $projectLabel = null,
        string $rankdir = 'LR',
    ): array {
        $dir = dirname($dotPath);
        if (! is_dir($dir) && ! mkdir($dir, 0755, true) && ! is_dir($dir)) {
            throw new RuntimeException("Unable to create graphs directory: {$dir}");
        }

        $this->atomicWrite($dotPath, $this->renderDot($diff, $base, $head, $title, $rankdir));

        $svgPath = null;
        $svgError = null;

        if ($renderSvg) {
            $candidate = preg_replace('/\.dot$/', '.svg', $dotPath) ?: $dotPath.'.svg';
            $process = new Process(['dot', '-Tsvg', $dotPath, '-o', $candidate]);
            try {
                $process->run();
                if ($process->isSuccessful() && is_file($candidate)) {
                    $svgPath = $candidate;
                    (new ViewerRenderer)->writeViewer($dir, $projectLabel);
                } else {
                    $err = trim($process->getErrorOutput());
                    $svgError = $err !== '' ? "Graphviz dot failed: {$err}" : 'Graphviz `dot` not found or failed to render SVG.';
                }
            } catch (\Throwable $e) {
                $svgError = 'Graphviz `dot` failed: '.$e->getMessage();
            }
        }

        return [
            'dot' => $dotPath,
            'svg' => $svgPath,
            'svg_error' => $svgError,
        ];
    }

    private function dotId(string $id): string
    {
        return 'n_'.substr(md5($id), 0, 12);
    }

    private function escapeDot(string $value): string
    {
        return str_replace(['\\', '"', "\n", "\r"], ['\\\\', '\\"', '\\n', ''], $value);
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
}
