<?php

namespace ArchLens\Core;

use RuntimeException;

class GraphDiff
{
    private const CORE_SIGNALS = [
        'has_lifecycle_hook',
        'uses_transaction',
        'uses_row_lock',
        'uses_after_commit',
    ];

    /**
     * @param  array{
     *     nodes: array{added: list<array<string, mixed>>, removed: list<array<string, mixed>>, modified: list<array<string, mixed>>},
     *     edges: array{added: list<array<string, mixed>>, removed: list<array<string, mixed>>, modified: list<array<string, mixed>>},
     *     summary: array<string, mixed>,
     *     impact?: array{removed_on_base: list<array<string, mixed>>, modified_on_head: list<array<string, mixed>>}|null,
     * }  $data
     */
    public function __construct(private array $data) {}

    public static function compute(
        ArchitectureGraph $base,
        ArchitectureGraph $head,
        bool $includeImpact = false,
        int $maxDepth = 5,
    ): self {
        $baseNodes = [];
        foreach ($base->nodes() as $node) {
            $baseNodes[(string) $node['id']] = $node;
        }
        $headNodes = [];
        foreach ($head->nodes() as $node) {
            $headNodes[(string) $node['id']] = $node;
        }

        $allNodeIds = array_values(array_unique(array_merge(array_keys($baseNodes), array_keys($headNodes))));
        sort($allNodeIds, SORT_STRING);

        $addedNodes = [];
        $removedNodes = [];
        $modifiedNodes = [];
        $byLayer = [];
        $byDomain = [];

        foreach ($allNodeIds as $id) {
            $inBase = array_key_exists($id, $baseNodes);
            $inHead = array_key_exists($id, $headNodes);

            if (! $inBase && $inHead) {
                $node = $headNodes[$id];
                $addedNodes[] = $node;
                self::bumpCount($byLayer, (string) $node['layer'], 'added');
                self::bumpCount($byDomain, (string) ($node['domain'] ?? 'unassigned'), 'added');
            } elseif ($inBase && ! $inHead) {
                $node = $baseNodes[$id];
                $removedNodes[] = $node;
                self::bumpCount($byLayer, (string) $node['layer'], 'removed');
                self::bumpCount($byDomain, (string) ($node['domain'] ?? 'unassigned'), 'removed');
            } else {
                $change = self::diffNode($baseNodes[$id], $headNodes[$id]);
                if ($change !== null) {
                    $modifiedNodes[] = $change;
                    self::bumpCount($byLayer, (string) $headNodes[$id]['layer'], 'modified');
                    self::bumpCount($byDomain, (string) ($headNodes[$id]['domain'] ?? 'unassigned'), 'modified');
                }
            }
        }

        ksort($byLayer, SORT_STRING);
        ksort($byDomain, SORT_STRING);

        $baseEdges = [];
        foreach ($base->edges() as $edge) {
            $baseEdges[self::edgeKey($edge)] = $edge;
        }
        $headEdges = [];
        foreach ($head->edges() as $edge) {
            $headEdges[self::edgeKey($edge)] = $edge;
        }

        $allEdgeKeys = array_values(array_unique(array_merge(array_keys($baseEdges), array_keys($headEdges))));
        sort($allEdgeKeys, SORT_STRING);

        $addedEdges = [];
        $removedEdges = [];
        $modifiedEdges = [];
        $byEdgeKind = [];

        foreach ($allEdgeKeys as $key) {
            $inBase = array_key_exists($key, $baseEdges);
            $inHead = array_key_exists($key, $headEdges);

            if (! $inBase && $inHead) {
                $edge = $headEdges[$key];
                $addedEdges[] = $edge;
                self::bumpCount($byEdgeKind, (string) $edge['kind'], 'added');
            } elseif ($inBase && ! $inHead) {
                $edge = $baseEdges[$key];
                $removedEdges[] = $edge;
                self::bumpCount($byEdgeKind, (string) $edge['kind'], 'removed');
            } else {
                $before = $baseEdges[$key];
                $after = $headEdges[$key];
                $beforeConf = (string) ($before['confidence'] ?? 'detected');
                $afterConf = (string) ($after['confidence'] ?? 'detected');
                if ($beforeConf !== $afterConf) {
                    $modifiedEdges[] = [
                        'before' => $before,
                        'after' => $after,
                        'changed_fields' => ['confidence'],
                    ];
                    self::bumpCount($byEdgeKind, (string) $after['kind'], 'modified');
                }
            }
        }

        ksort($byEdgeKind, SORT_STRING);

        $payload = [
            'nodes' => [
                'added' => $addedNodes,
                'removed' => $removedNodes,
                'modified' => $modifiedNodes,
            ],
            'edges' => [
                'added' => $addedEdges,
                'removed' => $removedEdges,
                'modified' => $modifiedEdges,
            ],
            'summary' => [
                'added_nodes' => count($addedNodes),
                'removed_nodes' => count($removedNodes),
                'modified_nodes' => count($modifiedNodes),
                'added_edges' => count($addedEdges),
                'removed_edges' => count($removedEdges),
                'modified_edges' => count($modifiedEdges),
                'by_layer' => $byLayer,
                'by_domain' => $byDomain,
                'by_edge_kind' => $byEdgeKind,
            ],
        ];

        if ($includeImpact) {
            $removedIds = array_map(static fn (array $n): string => (string) $n['id'], $removedNodes);
            $modifiedIds = array_map(static fn (array $c): string => (string) $c['id'], $modifiedNodes);

            $payload['impact'] = [
                'removed_on_base' => self::flattenImpact($base, $removedIds, $maxDepth),
                'modified_on_head' => self::flattenImpact($head, $modifiedIds, $maxDepth),
            ];
        }

        return new self($payload);
    }

    public function isEmpty(): bool
    {
        $s = $this->data['summary'];

        return $s['added_nodes'] === 0
            && $s['removed_nodes'] === 0
            && $s['modified_nodes'] === 0
            && $s['added_edges'] === 0
            && $s['removed_edges'] === 0
            && $s['modified_edges'] === 0;
    }

    /**
     * @return array<string, mixed>
     */
    public function toArray(): array
    {
        return $this->data;
    }

    public function toJson(): string
    {
        $json = json_encode($this->data, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES);
        if ($json === false) {
            throw new RuntimeException('Failed to encode architecture diff to JSON.');
        }

        return $json;
    }

    public function saveJson(string $path): void
    {
        $dir = dirname($path);
        if (! is_dir($dir) && ! mkdir($dir, 0755, true) && ! is_dir($dir)) {
            throw new RuntimeException("Unable to create directory: {$dir}");
        }

        $tmp = tempnam($dir, '.archlens-');
        if ($tmp === false) {
            throw new RuntimeException("Unable to create temporary file in: {$dir}");
        }

        if (file_put_contents($tmp, $this->toJson().PHP_EOL) === false) {
            @unlink($tmp);
            throw new RuntimeException("Failed to write temporary diff JSON file: {$tmp}");
        }

        if (! rename($tmp, $path)) {
            @unlink($tmp);
            throw new RuntimeException("Failed to replace diff JSON file: {$path}");
        }
    }

    /**
     * @param  array<string, mixed>  $before
     * @param  array<string, mixed>  $after
     * @return array<string, mixed>|null
     */
    private static function diffNode(array $before, array $after): ?array
    {
        $changedFields = [];
        foreach (['layer', 'domain', 'label', 'file'] as $field) {
            if (($before[$field] ?? null) !== ($after[$field] ?? null)) {
                $changedFields[] = $field;
            }
        }

        $signalChanges = self::diffSignals(
            self::extractSignals($before),
            self::extractSignals($after),
        );
        if ($signalChanges !== []) {
            $changedFields[] = 'signals';
        }

        if ($changedFields === []) {
            return null;
        }

        return [
            'id' => (string) $after['id'],
            'before' => $before,
            'after' => $after,
            'changed_fields' => $changedFields,
            'signal_changes' => $signalChanges,
        ];
    }

    /**
     * @param  array<string, mixed>  $node
     * @return array{core: array<string, bool>, extensions: array<string, array<string, mixed>>}
     */
    private static function extractSignals(array $node): array
    {
        $raw = [];
        if (isset($node['signals']) && is_array($node['signals'])) {
            $raw = $node['signals'];
        } elseif (isset($node['meta']['signals']) && is_array($node['meta']['signals'])) {
            $raw = $node['meta']['signals'];
        }

        $core = [];
        foreach (self::CORE_SIGNALS as $field) {
            $core[$field] = ! empty($raw[$field]);
        }

        $extensions = [];
        if (isset($raw['extensions']) && is_array($raw['extensions'])) {
            foreach ($raw['extensions'] as $ns => $entries) {
                if (is_array($entries)) {
                    $extensions[(string) $ns] = $entries;
                }
            }
        }

        return ['core' => $core, 'extensions' => $extensions];
    }

    /**
     * @param  array{core: array<string, bool>, extensions: array<string, array<string, mixed>>}  $before
     * @param  array{core: array<string, bool>, extensions: array<string, array<string, mixed>>}  $after
     * @return list<array{field: string, before: mixed, after: mixed}>
     */
    private static function diffSignals(array $before, array $after): array
    {
        $changes = [];

        foreach (self::CORE_SIGNALS as $field) {
            if ($before['core'][$field] !== $after['core'][$field]) {
                $changes[] = [
                    'field' => $field,
                    'before' => $before['core'][$field],
                    'after' => $after['core'][$field],
                ];
            }
        }

        $namespaces = array_values(array_unique(array_merge(
            array_keys($before['extensions']),
            array_keys($after['extensions']),
        )));
        sort($namespaces, SORT_STRING);

        foreach ($namespaces as $ns) {
            $bMap = $before['extensions'][$ns] ?? [];
            $aMap = $after['extensions'][$ns] ?? [];
            $keys = array_values(array_unique(array_merge(array_keys($bMap), array_keys($aMap))));
            sort($keys, SORT_STRING);

            foreach ($keys as $key) {
                $bVal = $bMap[$key] ?? null;
                $aVal = $aMap[$key] ?? null;
                if ($bVal !== $aVal) {
                    $changes[] = [
                        'field' => "extensions.{$ns}.{$key}",
                        'before' => $bVal,
                        'after' => $aVal,
                    ];
                }
            }
        }

        usort($changes, static fn (array $a, array $b): int => strcmp($a['field'], $b['field']));

        return $changes;
    }

    /**
     * @param  array<string, mixed>  $edge
     */
    private static function edgeKey(array $edge): string
    {
        return implode("\x1f", [
            (string) ($edge['from'] ?? ''),
            (string) ($edge['to'] ?? ''),
            (string) ($edge['kind'] ?? ''),
            (string) ($edge['label'] ?? ''),
            (string) ($edge['from_method'] ?? ''),
        ]);
    }

    /**
     * @param  array<string, array{added: int, removed: int, modified: int}>  $bucket
     */
    private static function bumpCount(array &$bucket, string $key, string $kind): void
    {
        if (! isset($bucket[$key])) {
            $bucket[$key] = ['added' => 0, 'removed' => 0, 'modified' => 0];
        }
        $bucket[$key][$kind]++;
    }

    /**
     * @param  list<string>  $targetIds
     * @return list<array<string, mixed>>
     */
    private static function flattenImpact(ArchitectureGraph $graph, array $targetIds, int $maxDepth): array
    {
        if ($targetIds === []) {
            return [];
        }

        $hits = [];
        $levels = $graph->impactAnalysis($targetIds, $maxDepth);
        foreach ($levels as $entries) {
            foreach ($entries as $entry) {
                $edge = $entry['via_edge'] ?? [];
                $node = $entry['node'] ?? [];
                $hits[] = [
                    'node_id' => (string) ($node['id'] ?? ''),
                    'target_id' => (string) ($entry['target_id'] ?? ''),
                    'edge' => $edge,
                ];
            }
        }

        usort($hits, static function (array $a, array $b): int {
            $ka = $a['node_id']."\x1f".$a['target_id']."\x1f".self::edgeKey($a['edge']);
            $kb = $b['node_id']."\x1f".$b['target_id']."\x1f".self::edgeKey($b['edge']);

            return strcmp($ka, $kb);
        });

        return $hits;
    }
}
