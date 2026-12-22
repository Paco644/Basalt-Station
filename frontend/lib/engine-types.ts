export type EngineVariant = "blackwell" | "ada" | "ampere" | "unknown";

export interface GpuDevice {
  index: number;
  name: string;
  compute_capability: string;
  architecture: EngineVariant;
  vram_mb: number | null;
}

export interface EngineInstall {
  variant: EngineVariant;
  version: string;
  repository: string;
  environment: string;
  asset: string;
  updated_at: number;
}

export interface EngineInfo {
  version: string;
  engine_variant: EngineVariant;
  gpu_architecture: EngineVariant;
  gpu_name: string | null;
  gpu_index: number | null;
  gpus: GpuDevice[];
  compatible: boolean;
  warnings: string[];
}

export function engineArchitectureLabel(info: EngineInfo): string {
  const variant =
    info.gpu_architecture !== "unknown" ? info.gpu_architecture : info.engine_variant;
  if (variant === "unknown") return "Unknown";
  return variant.charAt(0).toUpperCase() + variant.slice(1);
}

export function engineWindowTitle(info: EngineInfo | null): string {
  if (!info) return "Basalt Station";
  const architecture = engineArchitectureLabel(info);
  return info.version
    ? `Basalt Station - ${architecture} ${info.version}`
    : `Basalt Station - ${architecture}`;
}
