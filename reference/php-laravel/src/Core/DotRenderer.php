<?php

namespace ArchLens\Core;

use RuntimeException;
use Symfony\Component\Process\Process;

class DotRenderer
{
    /**
     * @var array<string, array{title: string, tag: string, fill: string, border: string, shape: string}>
     */
    private const LAYER_STYLES = [
        'route' => ['title' => 'Routes', 'tag' => 'Route', 'fill' => '#E0F2FE', 'border' => '#0284C7', 'shape' => 'box'],
        'middleware' => ['title' => 'Middleware', 'tag' => 'Middleware', 'fill' => '#F3E8FF', 'border' => '#9333EA', 'shape' => 'box'],
        'controller' => ['title' => 'Controllers', 'tag' => 'Controller', 'fill' => '#DCFCE7', 'border' => '#16A34A', 'shape' => 'box'],
        'request' => ['title' => 'Form Requests', 'tag' => 'Request', 'fill' => '#FEF9C3', 'border' => '#CA8A04', 'shape' => 'box'],
        'action' => ['title' => 'Actions', 'tag' => 'Action', 'fill' => '#FFE4E6', 'border' => '#E11D48', 'shape' => 'box'],
        'policy' => ['title' => 'Policies', 'tag' => 'Policy', 'fill' => '#FFEDD5', 'border' => '#EA580C', 'shape' => 'box'],
        'query' => ['title' => 'Queries', 'tag' => 'Query', 'fill' => '#CCFBF1', 'border' => '#0D9488', 'shape' => 'box'],
        'service' => ['title' => 'Services', 'tag' => 'Service', 'fill' => '#E0E7FF', 'border' => '#4F46E5', 'shape' => 'box'],
        'model' => ['title' => 'Models', 'tag' => 'Model', 'fill' => '#FCE7F3', 'border' => '#DB2777', 'shape' => 'component'],
        'event' => ['title' => 'Events', 'tag' => 'Event', 'fill' => '#F1F5F9', 'border' => '#475569', 'shape' => 'box'],
        'listener' => ['title' => 'Listeners', 'tag' => 'Listener', 'fill' => '#F1F5F9', 'border' => '#475569', 'shape' => 'box'],
        'job' => ['title' => 'Jobs', 'tag' => 'Job', 'fill' => '#F1F5F9', 'border' => '#475569', 'shape' => 'box'],
        'notification' => ['title' => 'Notifications', 'tag' => 'Notification', 'fill' => '#F1F5F9', 'border' => '#475569', 'shape' => 'box'],
        'mail' => ['title' => 'Mail', 'tag' => 'Mail', 'fill' => '#F1F5F9', 'border' => '#475569', 'shape' => 'box'],
        'provider' => ['title' => 'Providers', 'tag' => 'Provider', 'fill' => '#F1F5F9', 'border' => '#64748B', 'shape' => 'box'],
        'command' => ['title' => 'Commands', 'tag' => 'Command', 'fill' => '#F1F5F9', 'border' => '#64748B', 'shape' => 'box'],
        'page' => ['title' => 'Inertia Pages', 'tag' => 'Page', 'fill' => '#DBEAFE', 'border' => '#2563EB', 'shape' => 'note'],
        'view' => ['title' => 'Blade Views', 'tag' => 'View', 'fill' => '#DBEAFE', 'border' => '#2563EB', 'shape' => 'note'],
        'table' => ['title' => 'Database Tables', 'tag' => 'Table', 'fill' => '#FEF3C7', 'border' => '#D97706', 'shape' => 'cylinder'],
        'other' => ['title' => 'Other PHP Classes', 'tag' => 'Class', 'fill' => '#F8FAFC', 'border' => '#94A3B8', 'shape' => 'box'],
    ];

    public function render(
        ArchitectureGraph $graph,
        string $title = 'Architecture Map',
        string $rankdir = 'LR',
        bool $clean = true,
        bool $groupByDomain = true,
    ): string {
        $renderGraph = $clean ? $this->filterCleanGraph($graph) : $graph;

        $lines = [
            'digraph ArchLens {',
            '    graph [',
            '        label="'.$this->escape($title).'",',
            '        labelloc="t",',
            '        fontsize=18,',
            '        fontname="Helvetica",',
            '        rankdir="'.$this->escape($rankdir).'",',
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

        if ($groupByDomain) {
            $this->appendDomainClusters($lines, $renderGraph, $clean);
        } else {
            $this->appendLayerClusters($lines, $renderGraph, $clean);
        }

        foreach ($renderGraph->edges() as $edge) {
            if (! $renderGraph->hasNode($edge['from']) || ! $renderGraph->hasNode($edge['to'])) {
                continue;
            }

            $lines[] = sprintf(
                '    %s -> %s [%s];',
                $this->dotId($edge['from']),
                $this->dotId($edge['to']),
                $this->edgeAttributes($edge),
            );
        }

        $lines[] = '';
        $lines[] = '    subgraph cluster_legend {';
        $lines[] = '        label="Legend";';
        $lines[] = '        style="rounded";';
        $lines[] = '        color="#CBD5E1";';
        $lines[] = '        fontsize=10;';
        $lines[] = '        legend_a [label="Code", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_b [label="Route / Page", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_c [label="DB / Eloquent", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_d [label="Inferred", shape=plaintext, fillcolor="#FFFFFF"];';
        $lines[] = '        legend_a -> legend_b [style=solid, color="#334155", label="direct"];';
        $lines[] = '        legend_b -> legend_c [style=dashed, color="#2563EB", label="route/view"];';
        $lines[] = '        legend_c -> legend_d [style=bold, color="#D97706", label="db/model"];';
        $lines[] = '        legend_d -> legend_a [style=dotted, color="#64748B", label="inferred"];';
        $lines[] = '    }';
        $lines[] = '}';

        return implode(PHP_EOL, $lines).PHP_EOL;
    }

    /**
     * @return array{dot: string, svg: ?string, svg_error: ?string}
     */
    public function writeFiles(
        ArchitectureGraph $graph,
        string $dotPath,
        string $title,
        bool $renderSvg = true,
        string $rankdir = 'LR',
        ?string $projectLabel = null,
        bool $clean = true,
        bool $groupByDomain = true,
    ): array {
        $dir = dirname($dotPath);
        if (! is_dir($dir) && ! mkdir($dir, 0755, true) && ! is_dir($dir)) {
            throw new RuntimeException("Unable to create graphs directory: {$dir}");
        }

        $dotContent = $this->render($graph, $title, $rankdir, $clean, $groupByDomain);
        $tmp = tempnam($dir, '.archlens-');
        if ($tmp === false) {
            throw new RuntimeException("Unable to create temporary file in: {$dir}");
        }

        if (file_put_contents($tmp, $dotContent) === false) {
            @unlink($tmp);
            throw new RuntimeException("Failed to write temporary DOT file: {$tmp}");
        }

        if (! rename($tmp, $dotPath)) {
            @unlink($tmp);
            throw new RuntimeException("Failed to replace DOT file: {$dotPath}");
        }

        if (! $renderSvg) {
            return ['dot' => $dotPath, 'svg' => null, 'svg_error' => null];
        }

        $svgPath = preg_replace('/\.dot$/', '.svg', $dotPath) ?: $dotPath.'.svg';
        $process = new Process(['dot', '-Tsvg', $dotPath, '-o', $svgPath]);
        $process->run();

        if (! $process->isSuccessful()) {
            return [
                'dot' => $dotPath,
                'svg' => null,
                'svg_error' => trim($process->getErrorOutput()) ?: 'Graphviz `dot` failed to render SVG.',
            ];
        }

        (new ViewerRenderer)->writeViewer($dir, $projectLabel);

        return ['dot' => $dotPath, 'svg' => $svgPath, 'svg_error' => null];
    }

    private function filterCleanGraph(ArchitectureGraph $graph): ArchitectureGraph
    {
        $excludedIds = [];
        foreach ($graph->nodes() as $id => $node) {
            // Fold framework middleware aliases (web, auth, guest, throttle:*) into route badges
            if ($node['layer'] === 'middleware' && $node['fqcn'] === null) {
                $excludedIds[$id] = true;

                continue;
            }

            // Omit the empty base Controller class so controllers don't all converge on one box
            if ($node['fqcn'] === 'App\Http\Controllers\Controller') {
                $excludedIds[$id] = true;
            }
        }

        $keptEdges = [];
        $connected = [];
        foreach ($graph->edges() as $edge) {
            if (isset($excludedIds[$edge['from']]) || isset($excludedIds[$edge['to']])) {
                continue;
            }

            if ($edge['kind'] === 'route_middleware' && str_starts_with($edge['to'], 'middleware:')) {
                continue;
            }

            $keptEdges[] = $edge;
            $connected[$edge['from']] = true;
            $connected[$edge['to']] = true;
        }

        $filtered = new ArchitectureGraph;
        $filtered->setMetadata($graph->metadata());

        foreach ($graph->nodes() as $id => $node) {
            if (isset($excludedIds[$id])) {
                continue;
            }

            // Drop disconnected boilerplate (e.g., empty AppServiceProvider, orphan framework tables)
            if (in_array($node['layer'], ['provider', 'middleware'], true) && ! isset($connected[$id])) {
                continue;
            }

            $filtered->addNode(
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

        foreach ($keptEdges as $edge) {
            if ($filtered->hasNode($edge['from']) && $filtered->hasNode($edge['to'])) {
                $filtered->addEdge(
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

        return $filtered;
    }

    /**
     * @param  list<string>  $lines
     */
    private function appendDomainClusters(array &$lines, ArchitectureGraph $graph, bool $clean): void
    {
        $domains = [];
        $sharedData = [];

        foreach ($graph->nodes() as $node) {
            if (in_array($node['layer'], ['model', 'table'], true)) {
                $sharedData[] = $node;

                continue;
            }

            $domain = is_string($node['domain']) && $node['domain'] !== '' ? $node['domain'] : 'Core';
            $domains[$domain][] = $node;
        }

        ksort($domains);
        // Place Core/Web after named feature domains for cleaner top-to-bottom reading
        foreach (['Core', 'Web'] as $trailing) {
            if (isset($domains[$trailing])) {
                $val = $domains[$trailing];
                unset($domains[$trailing]);
                $domains[$trailing] = $val;
            }
        }

        $layerRank = array_flip(array_keys(self::LAYER_STYLES));

        foreach ($domains as $domain => $nodes) {
            $clusterName = 'cluster_domain_'.preg_replace('/[^a-zA-Z0-9_]/', '_', strtolower($domain));
            $lines[] = "    subgraph {$clusterName} {";
            $lines[] = '        label="'.$this->escape($domain.' Domain').'";';
            $lines[] = '        style="rounded,filled";';
            $lines[] = '        color="#94A3B8";';
            $lines[] = '        fillcolor="#F8FAFC";';
            $lines[] = '        fontsize=13;';

            usort($nodes, static function (array $a, array $b) use ($layerRank): int {
                $ra = $layerRank[$a['layer']] ?? 99;
                $rb = $layerRank[$b['layer']] ?? 99;

                return $ra !== $rb ? $ra <=> $rb : strcmp($a['label'], $b['label']);
            });

            foreach ($nodes as $node) {
                $lines[] = $this->formatNodeLine($node, $clean, includeDomainBadge: false);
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

            usort($sharedData, static function (array $a, array $b) use ($layerRank): int {
                $ra = $layerRank[$a['layer']] ?? 99;
                $rb = $layerRank[$b['layer']] ?? 99;

                return $ra !== $rb ? $ra <=> $rb : strcmp($a['label'], $b['label']);
            });

            foreach ($sharedData as $node) {
                $lines[] = $this->formatNodeLine($node, $clean, includeDomainBadge: false);
            }

            $lines[] = '    }';
            $lines[] = '';
        }
    }

    /**
     * @param  list<string>  $lines
     */
    private function appendLayerClusters(array &$lines, ArchitectureGraph $graph, bool $clean): void
    {
        $byLayer = [];
        foreach ($graph->nodes() as $node) {
            $byLayer[$node['layer']][] = $node;
        }

        foreach (array_keys(self::LAYER_STYLES) as $layer) {
            if (! isset($byLayer[$layer]) || $byLayer[$layer] === []) {
                continue;
            }

            $style = self::LAYER_STYLES[$layer];
            $clusterName = 'cluster_'.preg_replace('/[^a-zA-Z0-9_]/', '_', $layer);
            $lines[] = "    subgraph {$clusterName} {";
            $lines[] = '        label="'.$this->escape($style['title']).'";';
            $lines[] = '        style="rounded,filled";';
            $lines[] = '        color="'.$style['border'].'";';
            $lines[] = '        fillcolor="#F8FAFC";';
            $lines[] = '        fontsize=13;';

            usort($byLayer[$layer], static fn (array $a, array $b): int => strcmp($a['label'], $b['label']));

            foreach ($byLayer[$layer] as $node) {
                $lines[] = $this->formatNodeLine($node, $clean, includeDomainBadge: true);
            }

            $lines[] = '    }';
            $lines[] = '';
        }
    }

    /**
     * @param  array<string, mixed>  $node
     */
    private function formatNodeLine(array $node, bool $clean, bool $includeDomainBadge): string
    {
        $style = self::LAYER_STYLES[$node['layer']] ?? self::LAYER_STYLES['other'];
        $nodeKey = $this->dotId($node['id']);
        $label = $this->formatNodeLabel($node, $style['tag'], $clean, $includeDomainBadge);
        $nodeStyle = $style['shape'] === 'cylinder' ? 'filled' : 'filled,rounded';
        $tooltip = $node['file'] ? $node['file'].($node['line'] ? ':'.$node['line'] : '') : $node['id'];

        return sprintf(
            '        %s [label="%s", shape="%s", style="%s", fillcolor="%s", color="%s", tooltip="%s"];',
            $nodeKey,
            $this->escape($label),
            $style['shape'],
            $nodeStyle,
            $style['fill'],
            $style['border'],
            $this->escape($tooltip),
        );
    }

    /**
     * @param  array<string, mixed>  $node
     */
    private function formatNodeLabel(array $node, string $layerTag, bool $clean, bool $includeDomainBadge): string
    {
        if ($node['layer'] === 'route') {
            $methods = is_array($node['meta']['methods'] ?? null) ? implode('|', $node['meta']['methods']) : '';
            $uri = (string) ($node['meta']['uri'] ?? $node['label']);
            $routeName = is_string($node['meta']['name'] ?? null) ? $node['meta']['name'] : null;
            $headline = trim($methods !== '' ? "{$methods} {$uri}" : $uri);

            $subParts = [];
            if ($routeName !== null && $routeName !== '') {
                $subParts[] = $routeName;
            }
            if ($clean) {
                $mw = $this->compactMiddlewareBadges($node['meta']['middleware'] ?? []);
                if ($mw !== []) {
                    $subParts[] = '['.implode(', ', $mw).']';
                }
            }

            return $subParts !== [] ? $headline."\n".implode(' · ', $subParts) : $headline;
        }

        $label = (string) $node['label'];
        $header = "«{$layerTag}»\n{$label}";
        $domain = $node['domain'] ?? null;

        if ($includeDomainBadge && is_string($domain) && $domain !== '' && ! str_contains(strtolower($label), strtolower($domain))) {
            return "{$header}\n[{$domain}]";
        }

        return $header;
    }

    /**
     * @param  mixed  $middlewareList
     * @return list<string>
     */
    private function compactMiddlewareBadges(mixed $middlewareList): array
    {
        if (! is_array($middlewareList)) {
            return [];
        }

        $badges = [];
        foreach ($middlewareList as $mw) {
            if (! is_string($mw) || $mw === '') {
                continue;
            }
            $short = str_contains($mw, '\\') ? basename(str_replace('\\', '/', $mw)) : $mw;
            $badges[] = $short;
        }

        return array_values(array_unique($badges));
    }

    /**
     * @param  array<string, mixed>  $edge
     */
    private function edgeAttributes(array $edge): string
    {
        $kind = (string) $edge['kind'];
        $confidence = (string) ($edge['confidence'] ?? 'detected');
        $rawLabel = $edge['label'] ?? null;

        $style = 'solid';
        $color = '#334155';

        if (in_array($kind, ['route_action', 'route_middleware', 'renders_page', 'renders_view', 'references_route'], true)) {
            $style = 'dashed';
            $color = '#2563EB';
        } elseif (in_array($kind, ['eloquent_relation', 'foreign_key', 'model_table'], true)) {
            $style = 'bold';
            $color = '#D97706';
        }

        if ($confidence === 'inferred') {
            $style = 'dotted';
            $color = '#64748B';
        }

        $labelParts = [];
        if ($kind === 'extends') {
            $labelParts[] = 'extends';
        } elseif ($kind === 'implements') {
            $labelParts[] = 'implements';
        } elseif ($kind === 'uses_trait') {
            $labelParts[] = 'trait';
        } elseif ($kind === 'renders_page') {
            $labelParts[] = 'Inertia';
        } elseif ($kind === 'renders_view') {
            $labelParts[] = 'view';
        } elseif ($kind === 'references_route') {
            $labelParts[] = 'route';
        } elseif ($kind === 'foreign_key') {
            $labelParts[] = 'FK'.($rawLabel ? ": {$rawLabel}" : '');
        } elseif ($kind === 'eloquent_relation' && is_string($rawLabel)) {
            $labelParts[] = $rawLabel;
        } elseif (is_string($rawLabel) && $rawLabel !== '' && $kind === 'route_action') {
            $labelParts[] = $rawLabel.'()';
        }

        if ($confidence === 'inferred') {
            $labelParts[] = '(inferred)';
        }

        $attrs = [
            'style="'.$style.'"',
            'color="'.$color.'"',
            'fontcolor="'.$color.'"',
        ];

        $label = trim(implode(' ', $labelParts));
        if ($label !== '') {
            $attrs[] = 'label="'.$this->escape($label).'"';
        }

        return implode(', ', $attrs);
    }

    private function dotId(string $id): string
    {
        return 'n_'.substr(md5($id), 0, 12);
    }

    private function escape(string $value): string
    {
        return str_replace(['\\', '"', "\n"], ['\\\\', '\"', '\n'], $value);
    }
}
