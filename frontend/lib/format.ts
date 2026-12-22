// Pure formatting / classification helpers shared by the views.

export function formatCount(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

export function formatBytes(n: number): string {
  if (!n) return "unknown size";
  if (n >= 1 << 30) return `${(n / (1 << 30)).toFixed(1)} GiB`;
  if (n >= 1 << 20) return `${Math.round(n / (1 << 20))} MiB`;
  return `${Math.round(n / 1024)} KiB`;
}

export type FitLevel = "recommended" | "works" | "too_big";

/**
 * Fit classification against VRAM + system RAM combined (the engine
 * offloads experts to RAM): "recommended" = comfortable headroom,
 * "works" = fits, but close to the limit. `null` when either input
 * is unknown.
 */
export function fitLevel(
  minSize: number | null | undefined,
  capacityBytes: number | null,
): FitLevel | null {
  if (capacityBytes == null || minSize == null) return null;
  if (minSize <= capacityBytes * 0.7) return "recommended";
  if (minSize <= capacityBytes) return "works";
  return "too_big";
}
