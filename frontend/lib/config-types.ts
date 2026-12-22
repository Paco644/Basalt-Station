export type ConfigJson = Record<string, unknown>;

export interface Preset {
  name: string;
  alias: string;
  model: string;
  port: number;
  max_context: number;
  max_running: number;
  extra: ConfigJson;
  raw_model: ConfigJson;
  raw_engine: ConfigJson;
  raw_server: ConfigJson;
}

export interface Pack {
  file: string;
  arch: string | null;
  vision: boolean;
  chat_protocol: string | null;
}

export interface ParamDef {
  key: string;
  label: string;
  group: string;
  kind: "bool" | "int" | "float" | "text" | "choice" | "kv" | "effort";
  choices: string[];
  scope: "model" | "engine" | "server";
  dynamic: boolean;
  default: unknown;
  always: boolean;
}

export interface Capabilities {
  pack: Pack | null;
  kv: string[];
  ple_io: boolean;
  max_running: boolean;
  efforts: string[] | null;
  params: ParamDef[];
  supported: boolean;
  compatibility_warnings: string[];
}
