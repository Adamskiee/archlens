import type {
  ClusteredEdge,
  ClusteredNode,
  NodeSymbol,
  SymbolKind,
  SymbolVisibility,
} from '../api/tauri';

const EXPANDABLE_KINDS = new Set<SymbolKind>(['property', 'method', 'function', 'export']);

const SYMBOL_GROUP_ORDER: ReadonlyArray<{ kind: SymbolKind; label: string }> = [
  { kind: 'class', label: 'Classes' },
  { kind: 'interface', label: 'Interfaces' },
  { kind: 'trait', label: 'Traits' },
  { kind: 'enum', label: 'Enums' },
  { kind: 'property', label: 'Properties' },
  { kind: 'method', label: 'Methods' },
  { kind: 'function', label: 'Functions' },
  { kind: 'export', label: 'Exports' },
];

export const MAX_INLINE_SYMBOLS = 8;
export const INLINE_SYMBOL_ROW_HEIGHT = 26;
export const INLINE_SYMBOL_HEADER_PADDING = 28;
export const INLINE_SYMBOL_OVERFLOW_NOTE_HEIGHT = 24;

export interface SymbolGroup {
  kind: SymbolKind;
  label: string;
  items: NodeSymbol[];
}

export interface ActiveMethodSelection {
  nodeId: string;
  methodName: string;
}

/** Returns methods, functions, and exports for inline card expansion, falling back to all symbols. */
export function getExpandableSymbols(symbols?: NodeSymbol[]): NodeSymbol[] {
  if (!symbols || symbols.length === 0) {
    return [];
  }
  const preferred = symbols.filter((sym) => EXPANDABLE_KINDS.has(sym.kind));
  const list = preferred.length > 0 ? preferred : symbols;
  return [...list].sort((a, b) => a.line - b.line || a.name.localeCompare(b.name));
}

/** Filters symbols by case-insensitive match against name, kind, visibility, signature, or line. */
export function filterSymbols(symbols: NodeSymbol[], query: string): NodeSymbol[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return symbols;
  }
  return symbols.filter((sym) => {
    if (sym.name.toLowerCase().includes(needle)) {
      return true;
    }
    if (sym.kind.toLowerCase().includes(needle)) {
      return true;
    }
    if ((sym.visibility ?? 'public').toLowerCase().includes(needle)) {
      return true;
    }
    if (sym.signature?.toLowerCase().includes(needle)) {
      return true;
    }
    return String(sym.line).includes(needle);
  });
}

/** Groups symbols into deterministic, display-ordered sections by kind. */
export function groupSymbolsByKind(symbols: NodeSymbol[]): SymbolGroup[] {
  if (symbols.length === 0) {
    return [];
  }
  const buckets = new Map<SymbolKind, NodeSymbol[]>();
  for (const sym of symbols) {
    const existing = buckets.get(sym.kind);
    if (existing) {
      existing.push(sym);
    } else {
      buckets.set(sym.kind, [sym]);
    }
  }

  const groups: SymbolGroup[] = [];
  for (const entry of SYMBOL_GROUP_ORDER) {
    const items = buckets.get(entry.kind);
    if (items && items.length > 0) {
      groups.push({
        kind: entry.kind,
        label: entry.label,
        items: [...items].sort((a, b) => a.line - b.line || a.name.localeCompare(b.name)),
      });
    }
  }
  return groups;
}

/** Maps a symbol visibility modifier to a compact glyph and accessible label. */
export function visibilityMarker(visibility?: SymbolVisibility): {
  symbol: string;
  label: string;
} {
  switch (visibility) {
    case 'private':
      return { symbol: '-', label: 'private' };
    case 'protected':
      return { symbol: '#', label: 'protected' };
    default:
      return { symbol: '+', label: 'public' };
  }
}

/** Returns true when a clustered edge originates from `nodeId` and carries `methodName` in `from_methods`. */
export function edgeMatchesMethod(
  edge: ClusteredEdge,
  nodeId: string,
  methodName: string,
): boolean {
  const targetMethod = methodName.trim();
  if (!targetMethod || edge.from !== nodeId) {
    return false;
  }
  if (!edge.from_methods || edge.from_methods.length === 0) {
    return false;
  }
  return edge.from_methods.some((m) => m.trim() === targetMethod);
}

/** Returns IDs of all outgoing clustered edges from `nodeId` matching `methodName`. */
export function findMatchingEdgeIds(
  edges: ClusteredEdge[],
  nodeId: string,
  methodName: string,
): Set<string> {
  const ids = new Set<string>();
  for (const edge of edges) {
    if (edgeMatchesMethod(edge, nodeId, methodName)) {
      ids.add(edge.id);
    }
  }
  return ids;
}

/** Returns the deterministic React Flow source handle ID for a symbol row. */
export function symbolSourceHandleId(symbolName: string): string {
  return `sym-src:${symbolName.trim()}`;
}

/** Resolves the aligned per-symbol source handle ID for an outgoing edge, or `undefined` to use the default centered handle. */
export function resolveEdgeSourceHandle(
  edge: ClusteredEdge,
  sourceNode: ClusteredNode | undefined,
  isExpanded: boolean,
  activeMethod?: ActiveMethodSelection | null,
): string | undefined {
  if (!isExpanded || !sourceNode || edge.from !== sourceNode.id) {
    return undefined;
  }
  if (!edge.from_methods || edge.from_methods.length === 0) {
    return undefined;
  }
  const edgeMethods = new Set(edge.from_methods.map((m) => m.trim()).filter(Boolean));
  if (edgeMethods.size === 0) {
    return undefined;
  }
  const visibleSymbols = getExpandableSymbols(sourceNode.symbols).slice(0, MAX_INLINE_SYMBOLS);
  if (
    activeMethod &&
    activeMethod.nodeId === sourceNode.id &&
    edgeMethods.has(activeMethod.methodName.trim())
  ) {
    const activeMatch = visibleSymbols.find(
      (sym) => sym.name.trim() === activeMethod.methodName.trim(),
    );
    if (activeMatch) {
      return symbolSourceHandleId(activeMatch.name);
    }
  }
  const matched = visibleSymbols.find((sym) => edgeMethods.has(sym.name.trim()));
  return matched ? symbolSourceHandleId(matched.name) : undefined;
}

/** Computes the expanded card height so ELK reserves space without overlapping sibling nodes. */
export function computeExpandedEntityHeight(baseHeight: number, symbolCount: number): number {
  if (symbolCount <= 0) {
    return baseHeight;
  }
  const visibleRows = Math.min(symbolCount, MAX_INLINE_SYMBOLS);
  const overflowExtra = symbolCount > MAX_INLINE_SYMBOLS ? INLINE_SYMBOL_OVERFLOW_NOTE_HEIGHT : 0;
  return baseHeight + INLINE_SYMBOL_HEADER_PADDING + visibleRows * INLINE_SYMBOL_ROW_HEIGHT + overflowExtra;
}
