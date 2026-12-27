<?php

namespace ArchLens\Core;

use RuntimeException;

class ArchitectureGraph
{
    /**
     * @var array<string, array{
     *     id: string,
     *     label: string,
     *     layer: string,
     *     fqcn: ?string,
     *     file: ?string,
     *     line: ?int,
     *     domain: ?string,
     *     meta: array<string, mixed>,
     * }>
     */
    private array $nodes = [];

    /**
     * @var array<string, array{
     *     from: string,
     *     to: string,
     *     kind: string,
     *     confidence: string,
     *     label: ?string,
     *     file: ?string,
     *     line: ?int,
     *     from_method: ?string,
     * }>
     */
    private array $edges = [];

    /**
     * @var array<string, mixed>
     */
    private array $metadata = [];

    /**
     * @param  array<string, mixed>  $metadata
     */
    public function setMetadata(array $metadata): void
    {
        $this->metadata = $metadata;
    }

    /**
     * @return array<string, mixed>
     */
    public function metadata(): array
    {
        return $this->metadata;
    }

    /**
     * @param  array<string, mixed>  $meta
     */
    public function addNode(
        string $id,
        string $label,
        string $layer,
        ?string $fqcn = null,
        ?string $file = null,
        ?int $line = null,
        ?string $domain = null,
        array $meta = [],
    ): void {
        if (isset($this->nodes[$id])) {
            $existing = $this->nodes[$id];
            $this->nodes[$id] = [
                'id' => $id,
                'label' => $label !== '' ? $label : $existing['label'],
                'layer' => $existing['layer'] !== 'other' ? $existing['layer'] : $layer,
                'fqcn' => $fqcn ?? $existing['fqcn'],
                'file' => $file ?? $existing['file'],
                'line' => $line ?? $existing['line'],
                'domain' => $domain ?? $existing['domain'],
                'meta' => array_merge($existing['meta'], $meta),
            ];

            return;
        }

        $this->nodes[$id] = [
            'id' => $id,
            'label' => $label,
            'layer' => $layer,
            'fqcn' => $fqcn,
            'file' => $file,
            'line' => $line,
            'domain' => $domain,
            'meta' => $meta,
        ];
    }

    public function addEdge(
        string $from,
        string $to,
        string $kind,
        string $confidence = 'detected',
        ?string $label = null,
        ?string $file = null,
        ?int $line = null,
        ?string $fromMethod = null,
    ): void {
        if ($from === $to) {
            return;
        }

        $key = implode('|', [$from, $to, $kind, $label ?? '', $fromMethod ?? '']);

        if (isset($this->edges[$key])) {
            return;
        }

        $this->edges[$key] = [
            'from' => $from,
            'to' => $to,
            'kind' => $kind,
            'confidence' => $confidence,
            'label' => $label,
            'file' => $file,
            'line' => $line,
            'from_method' => $fromMethod,
        ];
    }

    public function hasNode(string $id): bool
    {
        return isset($this->nodes[$id]);
    }

    /**
     * @return ?array{
     *     id: string,
     *     label: string,
     *     layer: string,
     *     fqcn: ?string,
     *     file: ?string,
     *     line: ?int,
     *     domain: ?string,
     *     meta: array<string, mixed>,
     * }
     */
    public function node(string $id): ?array
    {
        return $this->nodes[$id] ?? null;
    }

    /**
     * @return array<string, array{
     *     id: string,
     *     label: string,
     *     layer: string,
     *     fqcn: ?string,
     *     file: ?string,
     *     line: ?int,
     *     domain: ?string,
     *     meta: array<string, mixed>,
     * }>
     */
    public function nodes(): array
    {
        return $this->nodes;
    }

    /**
     * @return list<array{
     *     from: string,
     *     to: string,
     *     kind: string,
     *     confidence: string,
     *     label: ?string,
     *     file: ?string,
     *     line: ?int,
     * }>
     */
    public function edges(): array
    {
        return array_values($this->edges);
    }

    /**
     * @return list<array{
     *     from: string,
     *     to: string,
     *     kind: string,
     *     confidence: string,
     *     label: ?string,
     *     file: ?string,
     *     line: ?int,
     * }>
     */
    public function outgoingEdges(string $nodeId): array
    {
        return array_values(array_filter(
            $this->edges,
            static fn (array $edge): bool => $edge['from'] === $nodeId,
        ));
    }

    /**
     * @return list<array{
     *     from: string,
     *     to: string,
     *     kind: string,
     *     confidence: string,
     *     label: ?string,
     *     file: ?string,
     *     line: ?int,
     * }>
     */
    public function incomingEdges(string $nodeId): array
    {
        return array_values(array_filter(
            $this->edges,
            static fn (array $edge): bool => $edge['to'] === $nodeId,
        ));
    }

    /**
     * @return list<string>
     */
    public function findNodeIds(string $query, bool $includeDomainMatch = false): array
    {
        $needle = strtolower(trim($query));
        if ($needle === '') {
            return [];
        }

        $exact = [];
        $partial = [];

        foreach ($this->nodes as $id => $node) {
            $candidates = array_filter([
                $id,
                $node['label'],
                $node['fqcn'],
                $node['file'],
                is_string($node['meta']['name'] ?? null) ? $node['meta']['name'] : null,
                is_string($node['meta']['uri'] ?? null) ? $node['meta']['uri'] : null,
                $includeDomainMatch ? $node['domain'] : null,
            ]);

            foreach ($candidates as $candidate) {
                $lower = strtolower($candidate);
                if ($lower === $needle || basename($lower, '.php') === $needle) {
                    $exact[$id] = $id;
                    break;
                }

                if (str_contains($lower, $needle)) {
                    $partial[$id] = $id;
                }
            }
        }

        if ($exact !== [] && ! $includeDomainMatch) {
            return array_values($exact);
        }

        return array_values($exact + $partial);
    }

    public function featureSubgraph(string $feature, int $maxDepth = 3): self
    {
        $seedIds = $this->findNodeIds($feature, includeDomainMatch: true);
        $included = array_fill_keys($seedIds, true);

        $frontier = $seedIds;
        for ($depth = 0; $depth < $maxDepth && $frontier !== []; $depth++) {
            $next = [];
            foreach ($frontier as $nodeId) {
                foreach ($this->outgoingEdges($nodeId) as $edge) {
                    if (! isset($included[$edge['to']]) && $this->hasNode($edge['to'])) {
                        $included[$edge['to']] = true;
                        $next[] = $edge['to'];
                    }
                }
            }
            $frontier = $next;
        }

        $upstreamFrontier = $seedIds;
        for ($depth = 0; $depth < 2 && $upstreamFrontier !== []; $depth++) {
            $next = [];
            foreach ($upstreamFrontier as $nodeId) {
                foreach ($this->incomingEdges($nodeId) as $edge) {
                    $source = $this->node($edge['from']);
                    if ($source === null) {
                        continue;
                    }

                    $isRelevantUpstream = $depth === 0
                        || in_array($source['layer'], ['route', 'controller'], true);

                    if ($isRelevantUpstream && ! isset($included[$edge['from']])) {
                        $included[$edge['from']] = true;
                        $next[] = $edge['from'];
                    }
                }
            }
            $upstreamFrontier = $next;
        }

        return $this->subgraph(array_keys($included), [
            'view' => 'feature',
            'feature' => $feature,
            'seeds' => $seedIds,
        ]);
    }

    public function phpDependenciesSubgraph(): self
    {
        $phpNodeIds = [];
        foreach ($this->nodes as $id => $node) {
            if ($node['fqcn'] !== null) {
                $phpNodeIds[] = $id;
            }
        }

        return $this->subgraph($phpNodeIds, ['view' => 'dependencies']);
    }

    /**
     * @param  list<string>  $targetIds
     * @return array<int, list<array{
     *     node: array<string, mixed>,
     *     via_edge: array<string, mixed>,
     *     target_id: string,
     * }>>
     */
    public function impactAnalysis(array $targetIds, int $maxDepth = 5): array
    {
        $visited = array_fill_keys($targetIds, true);
        // Tracks which methods on a controller node were actually touched (null = all methods).
        /** @var array<string, array<string, true>|null> $reachedMethods */
        $reachedMethods = [];
        foreach ($targetIds as $targetId) {
            $reachedMethods[$targetId] = null;
        }

        $frontier = $targetIds;
        $levels = [];

        for ($depth = 1; $depth <= $maxDepth && $frontier !== []; $depth++) {
            $next = [];
            $levelItems = [];
            $discoveredAtThisDepth = [];

            foreach ($frontier as $currentId) {
                $currentNode = $this->node($currentId);
                $allowedMethods = $reachedMethods[$currentId] ?? null;

                foreach ($this->incomingEdges($currentId) as $edge) {
                    $dependentId = $edge['from'];
                    if (isset($visited[$dependentId])) {
                        continue;
                    }

                    // Narrow route fan-out to only controller methods reached by the dependency chain.
                    if (
                        $edge['kind'] === 'route_action'
                        && $currentNode !== null
                        && $currentNode['layer'] === 'controller'
                        && $allowedMethods !== null
                        && is_string($edge['label'])
                        && ! isset($allowedMethods[$edge['label']])
                    ) {
                        continue;
                    }

                    $dependentNode = $this->node($dependentId);
                    if ($dependentNode === null) {
                        continue;
                    }

                    $levelItems[] = [
                        'node' => $dependentNode,
                        'via_edge' => $edge,
                        'target_id' => $currentId,
                    ];

                    $discoveredAtThisDepth[$dependentId] = true;

                    $fromMethod = $edge['from_method'] ?? null;
                    if (! array_key_exists($dependentId, $reachedMethods)) {
                        $reachedMethods[$dependentId] = is_string($fromMethod) && $fromMethod !== ''
                            ? [$fromMethod => true]
                            : null;
                    } elseif ($reachedMethods[$dependentId] !== null) {
                        if (is_string($fromMethod) && $fromMethod !== '') {
                            $reachedMethods[$dependentId][$fromMethod] = true;
                        } else {
                            $reachedMethods[$dependentId] = null;
                        }
                    }
                }
            }

            foreach (array_keys($discoveredAtThisDepth) as $dependentId) {
                $visited[$dependentId] = true;
                $next[] = $dependentId;
            }

            if ($levelItems !== []) {
                $levels[$depth] = $levelItems;
            }

            $frontier = $next;
        }

        return $levels;
    }

    /**
     * @param  list<string>  $nodeIds
     * @param  array<string, mixed>  $extraMetadata
     */
    public function subgraph(array $nodeIds, array $extraMetadata = []): self
    {
        $included = array_fill_keys($nodeIds, true);
        $sub = new self;
        $sub->setMetadata(array_merge($this->metadata, $extraMetadata));

        foreach ($nodeIds as $id) {
            if (isset($this->nodes[$id])) {
                $node = $this->nodes[$id];
                $sub->addNode(
                    $node['id'],
                    $node['label'],
                    $node['layer'],
                    $node['fqcn'],
                    $node['file'],
                    $node['line'],
                    $node['domain'],
                    $node['meta'],
                );
            }
        }

        foreach ($this->edges as $edge) {
            if (isset($included[$edge['from']], $included[$edge['to']])) {
                $sub->addEdge(
                    $edge['from'],
                    $edge['to'],
                    $edge['kind'],
                    $edge['confidence'],
                    $edge['label'],
                    $edge['file'],
                    $edge['line'],
                    $edge['from_method'] ?? null,
                );
            }
        }

        return $sub;
    }

    /**
     * @return array<string, mixed>
     */
    public function toArray(): array
    {
        $nodes = $this->nodes;
        ksort($nodes);

        return [
            'metadata' => $this->metadata,
            'summary' => $this->summary(),
            'nodes' => array_values($nodes),
            'edges' => $this->edges(),
        ];
    }

    /**
     * @return array<string, mixed>
     */
    public function summary(): array
    {
        $byLayer = [];
        foreach ($this->nodes as $node) {
            $layer = $node['layer'];
            $byLayer[$layer] = ($byLayer[$layer] ?? 0) + 1;
        }
        ksort($byLayer);

        $byEdgeKind = [];
        foreach ($this->edges as $edge) {
            $kind = $edge['kind'];
            $byEdgeKind[$kind] = ($byEdgeKind[$kind] ?? 0) + 1;
        }
        ksort($byEdgeKind);

        return [
            'total_nodes' => count($this->nodes),
            'total_edges' => count($this->edges),
            'nodes_by_layer' => $byLayer,
            'edges_by_kind' => $byEdgeKind,
        ];
    }

    public function saveJson(string $path): void
    {
        $dir = dirname($path);
        if (! is_dir($dir) && ! mkdir($dir, 0755, true) && ! is_dir($dir)) {
            throw new RuntimeException("Unable to create directory: {$dir}");
        }

        $json = json_encode($this->toArray(), JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES);
        if ($json === false) {
            throw new RuntimeException('Failed to encode architecture graph to JSON.');
        }

        $tmp = tempnam($dir, '.archlens-');
        if ($tmp === false) {
            throw new RuntimeException("Unable to create temporary file in: {$dir}");
        }

        if (file_put_contents($tmp, $json.PHP_EOL) === false) {
            @unlink($tmp);
            throw new RuntimeException("Failed to write temporary JSON file: {$tmp}");
        }

        if (! rename($tmp, $path)) {
            @unlink($tmp);
            throw new RuntimeException("Failed to replace architecture graph file: {$path}");
        }
    }

    public static function loadJson(string $path): self
    {
        if (! is_file($path)) {
            throw new RuntimeException("Architecture report not found at {$path}. Run `archlens scan` first.");
        }

        $decoded = json_decode((string) file_get_contents($path), true);
        if (! is_array($decoded)) {
            throw new RuntimeException("Invalid JSON in architecture report: {$path}");
        }

        $graph = new self;
        $graph->setMetadata(is_array($decoded['metadata'] ?? null) ? $decoded['metadata'] : []);

        foreach ($decoded['nodes'] ?? [] as $node) {
            if (! is_array($node) || ! isset($node['id'], $node['label'], $node['layer'])) {
                continue;
            }

            $graph->addNode(
                (string) $node['id'],
                (string) $node['label'],
                (string) $node['layer'],
                isset($node['fqcn']) ? (string) $node['fqcn'] : null,
                isset($node['file']) ? (string) $node['file'] : null,
                isset($node['line']) ? (int) $node['line'] : null,
                isset($node['domain']) ? (string) $node['domain'] : null,
                is_array($node['meta'] ?? null) ? $node['meta'] : [],
            );
        }

        foreach ($decoded['edges'] ?? [] as $edge) {
            if (! is_array($edge) || ! isset($edge['from'], $edge['to'], $edge['kind'])) {
                continue;
            }

            $graph->addEdge(
                (string) $edge['from'],
                (string) $edge['to'],
                (string) $edge['kind'],
                isset($edge['confidence']) ? (string) $edge['confidence'] : 'detected',
                isset($edge['label']) ? (string) $edge['label'] : null,
                isset($edge['file']) ? (string) $edge['file'] : null,
                isset($edge['line']) ? (int) $edge['line'] : null,
                isset($edge['from_method']) ? (string) $edge['from_method'] : null,
            );
        }

        return $graph;
    }
}
