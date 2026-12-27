<?php

namespace ArchLens\Core;

class TerminalTreeRenderer
{
    /**
     * @return list<string>
     */
    public function renderDependencies(ArchitectureGraph $graph, string $nodeId): array
    {
        $node = $graph->node($nodeId);
        if ($node === null) {
            return [];
        }

        $lines = [$this->formatHeader($node)];
        $edges = $graph->outgoingEdges($nodeId);

        if ($edges === []) {
            $lines[] = '    └── (no outgoing internal dependencies)';

            return $lines;
        }

        $total = count($edges);
        foreach ($edges as $index => $edge) {
            $target = $graph->node($edge['to']);
            $branch = $index === $total - 1 ? '└──' : '├──';
            $targetLabel = $target ? $this->formatCompactNode($target) : $edge['to'];
            $edgeDesc = $this->formatEdgeKind($edge);
            $confidence = $edge['confidence'] === 'inferred' ? ' [inferred]' : '';

            $lines[] = "    {$branch} {$edgeDesc} {$targetLabel}{$confidence}";
        }

        return $lines;
    }

    /**
     * @return list<string>
     */
    public function renderFeatureSummary(ArchitectureGraph $subgraph, string $feature): array
    {
        $lines = [strtoupper($feature).' FEATURE'];
        $lines[] = str_repeat('─', max(24, strlen($feature) + 8));

        $order = ['route', 'middleware', 'controller', 'request', 'policy', 'action', 'query', 'service', 'model', 'page', 'view', 'table', 'other'];
        $grouped = [];

        foreach ($subgraph->nodes() as $node) {
            $grouped[$node['layer']][] = $node;
        }

        foreach ($order as $layer) {
            if (! isset($grouped[$layer]) || $grouped[$layer] === []) {
                continue;
            }

            $lines[] = '';
            $lines[] = '['.strtoupper($layer).']';
            usort($grouped[$layer], static fn (array $a, array $b): int => strcmp($a['label'], $b['label']));

            foreach ($grouped[$layer] as $node) {
                $lines[] = '  '.$this->formatHeader($node);
                $outgoing = $subgraph->outgoingEdges($node['id']);
                $total = count($outgoing);

                foreach ($outgoing as $index => $edge) {
                    $target = $subgraph->node($edge['to']);
                    if ($target === null) {
                        continue;
                    }
                    $branch = $index === $total - 1 ? '└──' : '├──';
                    $confidence = $edge['confidence'] === 'inferred' ? ' [inferred]' : '';
                    $lines[] = "      {$branch} {$this->formatEdgeKind($edge)} {$this->formatCompactNode($target)}{$confidence}";
                }
            }
        }

        return $lines;
    }

    /**
     * @param  list<string>  $targetIds
     * @param  array<int, list<array{node: array<string, mixed>, via_edge: array<string, mixed>, target_id: string}>>  $levels
     * @return list<string>
     */
    public function renderImpact(ArchitectureGraph $graph, array $targetIds, array $levels): array
    {
        $lines = [];
        foreach ($targetIds as $targetId) {
            $node = $graph->node($targetId);
            if ($node !== null) {
                $lines[] = 'TARGET: '.$this->formatHeader($node);
            }
        }

        if ($levels === []) {
            $lines[] = '  └── No direct or indirect internal dependents found.';

            return $lines;
        }

        foreach ($levels as $depth => $items) {
            $lines[] = '';
            $lines[] = $depth === 1 ? 'Direct Dependents (depth 1):' : "Indirect Dependents (depth {$depth}):";

            $total = count($items);
            foreach ($items as $index => $item) {
                $branch = $index === $total - 1 ? '└──' : '├──';
                $node = $item['node'];
                $edge = $item['via_edge'];
                $targetNode = $graph->node($item['target_id']);
                $targetLabel = $targetNode ? $targetNode['label'] : $item['target_id'];
                $location = $this->formatLocation($edge['file'] ?? $node['file'], $edge['line'] ?? $node['line']);
                $confidence = $edge['confidence'] === 'inferred' ? ' [inferred]' : '';

                $lines[] = "  {$branch} [{$node['layer']}] {$node['label']} --({$this->formatEdgeKind($edge)})--> {$targetLabel}{$confidence}{$location}";
            }
        }

        return $lines;
    }

    /**
     * @param  array<int, list<array{node: array<string, mixed>, via_edge: array<string, mixed>, target_id: string}>>  $levels
     * @return list<string>
     */
    public function renderImpactQuickfix(ArchitectureGraph $graph, array $levels): array
    {
        $lines = [];
        $seen = [];

        foreach ($levels as $depth => $items) {
            foreach ($items as $item) {
                $node = $item['node'];
                $edge = $item['via_edge'];
                $file = $edge['file'] ?? $node['file'];
                $line = $edge['line'] ?? $node['line'] ?? 1;

                if (! is_string($file) || $file === '') {
                    continue;
                }

                $targetNode = $graph->node($item['target_id']);
                $targetLabel = $targetNode ? $targetNode['label'] : $item['target_id'];
                $message = "[depth {$depth}] {$node['label']} ({$this->formatEdgeKind($edge)}) -> {$targetLabel}";
                $entry = "{$file}:{$line}:1:{$message}";

                if (! isset($seen[$entry])) {
                    $seen[$entry] = true;
                    $lines[] = $entry;
                }
            }
        }

        return $lines;
    }

    /**
     * Render a compact Markdown context packet suitable for AI brainstorming.
     *
     * @param  list<string>  $targetIds
     * @param  array<int, list<array{node: array<string, mixed>, via_edge: array<string, mixed>, target_id: string}>>  $levels
     * @return list<string>
     */
    public function renderContext(ArchitectureGraph $graph, array $targetIds, array $levels): array
    {
        $lines = ['# Architecture Context Packet', ''];

        foreach ($targetIds as $targetId) {
            $node = $graph->node($targetId);
            if ($node === null) {
                continue;
            }

            $lines[] = "## Target: `{$node['label']}` ({$node['layer']})";
            if ($node['file']) {
                $fileLocation = $node['line'] !== null ? "{$node['file']}:{$node['line']}" : $node['file'];
                $lines[] = "- **File:** `{$fileLocation}`";
            }

            $signals = is_array($node['meta']['signals'] ?? null) ? $node['meta']['signals'] : [];
            $signalNotes = $this->formatSignals($signals);
            if ($signalNotes !== []) {
                $lines[] = '- **Runtime signals:** '.implode('; ', $signalNotes);
            }

            if ($node['layer'] === 'route') {
                $mw = is_array($node['meta']['middleware'] ?? null) ? implode(', ', $node['meta']['middleware']) : '';
                $scoped = ! empty($node['meta']['enforces_scope_bindings']) ? 'yes' : 'no';
                $lines[] = "- **Middleware:** `{$mw}` | **scopeBindings:** {$scoped}";
            }

            $outgoing = $graph->outgoingEdges($targetId);
            if ($outgoing !== []) {
                $lines[] = '- **Direct dependencies:**';
                foreach ($outgoing as $edge) {
                    $target = $graph->node($edge['to']);
                    $targetLabel = $target ? "{$target['label']} ({$target['layer']})" : $edge['to'];
                    $confidence = $edge['confidence'] === 'inferred' ? ' [inferred]' : '';
                    $lines[] = "  - `{$this->formatEdgeKind($edge)}` → {$targetLabel}{$confidence}";
                }
            }

            $lines[] = '';
        }

        $routes = [];
        $policies = [];
        $events = [];
        $signalHits = [];
        $dependentsByDepth = [];

        foreach ($levels as $depth => $items) {
            foreach ($items as $item) {
                $node = $item['node'];
                $edge = $item['via_edge'];
                $location = $node['file'] ? " (`{$node['file']}`)" : '';
                $dependentsByDepth[$depth][] = "- [{$node['layer']}] `{$node['label']}` via `{$this->formatEdgeKind($edge)}`{$location}";

                if ($node['layer'] === 'route') {
                    $mw = is_array($node['meta']['middleware'] ?? null) ? implode(', ', $node['meta']['middleware']) : '';
                    $scoped = ! empty($node['meta']['enforces_scope_bindings']) ? ' [scopeBindings]' : '';
                    $routes[$node['id']] = "- `{$node['label']}` — middleware: `{$mw}`{$scoped}";
                }

                if ($edge['kind'] === 'authorizes_policy') {
                    $policies[] = "- `{$node['label']}` calls `{$this->formatEdgeKind($edge)}`{$location}";
                }

                if (in_array($edge['kind'], ['dispatches_event', 'listens_to_event'], true)) {
                    $events[] = "- `{$node['label']}` {$this->formatEdgeKind($edge)}{$location}";
                }

                $nodeSignals = is_array($node['meta']['signals'] ?? null) ? $node['meta']['signals'] : [];
                $notes = $this->formatSignals($nodeSignals);
                if ($notes !== []) {
                    $signalHits[$node['id']] = "- `{$node['label']}`: ".implode('; ', $notes);
                }
            }
        }

        if ($routes !== []) {
            $lines[] = '## Affected Routes';
            foreach ($routes as $line) {
                $lines[] = $line;
            }
            $lines[] = '';
        }

        if ($policies !== [] || $events !== []) {
            $lines[] = '## Dynamic Hooks (Policies & Events)';
            foreach (array_unique(array_merge($policies, $events)) as $line) {
                $lines[] = $line;
            }
            $lines[] = '';
        }

        if ($signalHits !== []) {
            $lines[] = '## Concurrency, Serialization & Model Signals';
            foreach ($signalHits as $line) {
                $lines[] = $line;
            }
            $lines[] = '';
        }

        if ($dependentsByDepth !== []) {
            $lines[] = '## Reverse Dependents (Impact)';
            foreach ($dependentsByDepth as $depth => $entries) {
                $lines[] = "### Depth {$depth}";
                foreach (array_unique($entries) as $entry) {
                    $lines[] = $entry;
                }
            }
            $lines[] = '';
        }

        $lines[] = '## Manual Verification Reminders';
        $lines[] = '- Static AST cannot prove absence of dynamic strings, closures, DI container bindings, or external service side effects.';
        $lines[] = '- Verify cross-feature readers/writers of any modified column/state with repo-wide search.';
        $lines[] = '- Confirm DB-engine parity (e.g., SQLite vs. PostgreSQL locking and partial unique indexes).';

        return $lines;
    }

    /**
     * @param  array<string, mixed>  $signals
     * @return list<string>
     */
    private function formatSignals(array $signals): array
    {
        $notes = [];
        if (! empty($signals['fillable']) && is_array($signals['fillable'])) {
            $notes[] = '$fillable=['.implode(', ', $signals['fillable']).']';
        }
        if (! empty($signals['hidden']) && is_array($signals['hidden'])) {
            $notes[] = '$hidden=['.implode(', ', $signals['hidden']).']';
        }
        if (! empty($signals['route_key_name'])) {
            $notes[] = "routeKey={$signals['route_key_name']}";
        }
        if (! empty($signals['has_booted'])) {
            $notes[] = 'has booted() hook';
        }
        if (! empty($signals['uses_transaction'])) {
            $notes[] = 'DB::transaction';
        }
        if (! empty($signals['uses_lock_for_update'])) {
            $notes[] = 'lockForUpdate()';
        }
        if (! empty($signals['uses_after_commit'])) {
            $notes[] = 'DB::afterCommit()';
        }

        return $notes;
    }

    /**
     * @param  array<string, mixed>  $node
     */
    private function formatHeader(array $node): string
    {
        $location = $this->formatLocation($node['file'], $node['line']);

        return "{$node['label']} ({$node['layer']}){$location}";
    }

    /**
     * @param  array<string, mixed>  $node
     */
    private function formatCompactNode(array $node): string
    {
        return "[{$node['layer']}] {$node['label']}";
    }

    /**
     * @param  array<string, mixed>  $edge
     */
    private function formatEdgeKind(array $edge): string
    {
        $kind = (string) $edge['kind'];
        $label = $edge['label'] ?? null;

        return match ($kind) {
            'route_action' => $label ? "handles -> {$label}()" : 'handles',
            'route_middleware' => 'middleware',
            'renders_page' => 'renders Inertia page',
            'renders_view' => 'renders Blade view',
            'references_route' => 'references route',
            'eloquent_relation' => $label ? "eloquent ({$label})" : 'eloquent',
            'authorizes_policy' => $label ? "authorizes ({$label})" : 'authorizes',
            'dispatches_event' => $label ? "dispatches ({$label})" : 'dispatches',
            'listens_to_event' => $label ? "listens ({$label})" : 'listens',
            'model_table' => 'table',
            'foreign_key' => $label ? "foreign key ({$label})" : 'foreign key',
            'extends' => 'extends',
            'implements' => 'implements',
            'uses_trait' => 'uses trait',
            'instantiates' => 'instantiates',
            'static_call' => $label ? "calls ({$label})" : 'static call',
            'type_hint' => $label ? "depends on ({$label})" : 'depends on',
            'imports' => 'imports',
            default => $kind,
        };
    }

    private function formatLocation(?string $file, ?int $line): string
    {
        if ($file === null || $file === '') {
            return '';
        }

        return $line !== null ? " [{$file}:{$line}]" : " [{$file}]";
    }
}
