<?php

namespace ArchLens\Core;

use RuntimeException;
use Symfony\Component\Process\Process;

class DiffRenderer
{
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

    public function renderDot(GraphDiff $diff, ArchitectureGraph $base, ArchitectureGraph $head, string $title = 'Architecture Diff'): string
    {
        $data = $diff->toArray();
        $statusById = [];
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
            $statusById[(string) $change['id']] = 'modified';
        }

        $changedIds = array_keys($statusById);
        $includedIds = array_fill_keys($changedIds, true);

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

        $ids = array_keys($includedIds);
        sort($ids, SORT_STRING);

        $lines = [
            'digraph ArchDiff {',
            '  rankdir=LR;',
            '  label="'.$this->escapeDot($title).'";',
            '  labelloc=t;',
            '  fontname="Helvetica";',
            '  node [shape=box, style="rounded,filled", fontname="Helvetica", fontsize=10];',
            '  edge [fontname="Helvetica", fontsize=9];',
        ];

        $palette = [
            'added' => ['#dcfce7', '#16a34a', '#14532d'],
            'removed' => ['#fee2e2', '#dc2626', '#7f1d1d'],
            'modified' => ['#fef3c7', '#d97706', '#78350f'],
            'context' => ['#f1f5f9', '#94a3b8', '#475569'],
        ];

        foreach ($ids as $id) {
            if (! isset($nodeData[$id])) {
                continue;
            }
            $node = $nodeData[$id];
            $status = $statusById[$id] ?? 'context';
            [$fill, $border, $font] = $palette[$status];
            $label = "{$node['label']}\\n[{$node['layer']}]";
            $lines[] = sprintf(
                '  "%s" [label="%s", fillcolor="%s", color="%s", fontcolor="%s"];',
                $this->escapeDot($id),
                $this->escapeDot($label),
                $fill,
                $border,
                $font,
            );
        }

        foreach ($data['edges']['added'] as $edge) {
            $lines[] = sprintf(
                '  "%s" -> "%s" [label="%s", color="#16a34a", fontcolor="#15803d"];',
                $this->escapeDot((string) $edge['from']),
                $this->escapeDot((string) $edge['to']),
                $this->escapeDot((string) $edge['kind']),
            );
        }
        foreach ($data['edges']['removed'] as $edge) {
            $lines[] = sprintf(
                '  "%s" -> "%s" [label="%s", color="#dc2626", fontcolor="#b91c1c", style="dashed"];',
                $this->escapeDot((string) $edge['from']),
                $this->escapeDot((string) $edge['to']),
                $this->escapeDot((string) $edge['kind']),
            );
        }
        foreach ($data['edges']['modified'] as $change) {
            $edge = $change['after'];
            $lines[] = sprintf(
                '  "%s" -> "%s" [label="%s", color="#d97706", fontcolor="#b45309"];',
                $this->escapeDot((string) $edge['from']),
                $this->escapeDot((string) $edge['to']),
                $this->escapeDot((string) $edge['kind']),
            );
        }

        $lines[] = '}';

        return implode("\n", $lines)."\n";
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
    ): array {
        $dir = dirname($dotPath);
        if (! is_dir($dir) && ! mkdir($dir, 0755, true) && ! is_dir($dir)) {
            throw new RuntimeException("Unable to create graphs directory: {$dir}");
        }

        $this->atomicWrite($dotPath, $this->renderDot($diff, $base, $head, $title));

        $svgPath = null;
        $svgError = null;

        if ($renderSvg) {
            $candidate = preg_replace('/\.dot$/', '.svg', $dotPath) ?: $dotPath.'.svg';
            $process = new Process(['dot', '-Tsvg', $dotPath, '-o', $candidate]);
            try {
                $process->run();
                if ($process->isSuccessful() && is_file($candidate)) {
                    $svgPath = $candidate;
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
