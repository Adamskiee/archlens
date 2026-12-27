<?php

namespace ArchLens\Core;

interface ScannerInterface
{
    /**
     * Short identifier for the framework or language adapter (e.g., "laravel").
     */
    public function name(): string;

    /**
     * Return true when this adapter can scan the given repository root.
     */
    public function supports(string $projectRoot): bool;

    /**
     * Scan the repository and return its normalized architecture graph.
     */
    public function scan(): ArchitectureGraph;

    /**
     * Relative directories that file watchers should monitor for changes.
     *
     * @return list<string>
     */
    public function watchPaths(): array;
}
