"use client";

import { invoke, isTauri } from "@/lib/tauri";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { FileCog, Pencil, Play, Square, Zap } from "lucide-react";
import AppSidebar from "@/components/app-sidebar";
import ModelBrowser from "@/components/model-browser";
import Library from "@/components/library";
import Downloads, { DownloadInfo } from "@/components/downloads";
import Options, { AppSettings, DEFAULT_SETTINGS } from "@/components/options";
import ConfigForm from "@/components/config-form";
import Configs from "@/components/configs";
import type { Capabilities, Pack, Preset } from "@/lib/config-types";
import type { AppView } from "@/lib/view";
import { runStartupPrefetch } from "@/lib/startup";
import {
  engineWindowTitle,
  type EngineInfo,
  type EngineInstall,
} from "@/lib/engine-types";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from "@/components/ui/breadcrumb";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import {
  Field as FieldShadcn,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { ProgressDialog } from "@/components/progress-dialog";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Separator } from "@/components/ui/separator";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
} from "@/components/ui/sidebar";
import { Skeleton } from "@/components/ui/skeleton";
import { Spinner } from "@/components/ui/spinner";
import { toast } from "@/components/ui/toast";

interface Status {
  running: boolean;
  pid: number | null;
  port: number | null;
  installed_version: string;
  last_error: string | null;
}

interface InitialState {
  presets: Preset[];
  config_warnings: { file: string; error: string }[];
  installed_version: string;
  engine: EngineInfo;
  engine_installs: EngineInstall[];
  basalt_installed: boolean;
  cuda_installed: boolean;
  running: boolean;
  port: number | null;
  models_dir: string;
  configs_dir: string;
  basalt_dir: string;
  db_path: string;
}

const DEFAULT_PRESET: Preset = {
  name: "new",
  alias: "qwen4",
  model: "",
  port: 8080,
  max_context: 1048576,
  max_running: 1,
  extra: {},
  raw_model: {},
  raw_engine: {},
  raw_server: {},
};

function stableJson(value: unknown): string {
  if (Array.isArray(value)) {
    return `[${value.map((entry) => stableJson(entry)).join(",")}]`;
  }
  if (value && typeof value === "object") {
    return `{${Object.entries(value)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([key, entry]) => `${JSON.stringify(key)}:${stableJson(entry)}`)
      .join(",")}}`;
  }
  return JSON.stringify(value) ?? "undefined";
}

export default function Page() {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [packs, setPacks] = useState<Pack[]>([]);
  const [preset, setPreset] = useState<Preset>(DEFAULT_PRESET);
  const [modelsDir, setModelsDir] = useState("");
  const [status, setStatus] = useState<Status>({
    running: false,
    pid: null,
    port: null,
    installed_version: "",
    last_error: null,
  });
  const [engineInfo, setEngineInfo] = useState<EngineInfo | null>(null);
  const [setupOpen, setSetupOpen] = useState(false);
  const [setupPhase, setSetupPhase] = useState<"idle" | "downloading" | "error">(
    "idle",
  );
  const [setupError, setSetupError] = useState<string | null>(null);
  const [progress, setProgress] = useState<{ text: string; pct: number } | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [configMode, setConfigMode] = useState<"new" | "edit">("new");
  const [editingName, setEditingName] = useState("");
  const [draft, setDraft] = useState<Preset>(DEFAULT_PRESET);
  const [draftCaps, setDraftCaps] = useState<Capabilities | null>(null);
  const [optionalOpen, setOptionalOpen] = useState(false);
  const [delOpen, setDelOpen] = useState(false);
  const [view, setView] = useState<AppView>("serve");
  const [savedSettings, setSavedSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [settingsReady, setSettingsReady] = useState(false);
  const [settingsDirty, setSettingsDirty] = useState(false);
  const [settingsSaving, setSettingsSaving] = useState(false);
  const [stationUpdate, setStationUpdate] = useState<Update | null>(null);
  const [updatePhase, setUpdatePhase] = useState<"idle" | "updating" | "error">("idle");
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [updateProgress, setUpdateProgress] = useState<{ text: string; pct: number } | null>(null);
  const dismissedUpdateTag = useRef<string | null>(null);
  const [downloads, setDownloads] = useState<DownloadInfo[]>([]);
  const [runningPort, setRunningPort] = useState<number | null>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const setupRunning = useRef(false);
  const [draftBaseline, setDraftBaseline] = useState<Preset | null>(null);
  const initializationRunning = useRef(false);
  const initializationDone = useRef(false);
  const startupStationUpdateChecked = useRef(false);

  const applyStationUpdate = useCallback(async (update: Update | null) => {
    if (!update) return;
    setUpdatePhase("updating");
    setUpdateError(null);
    setUpdateProgress({ text: "Downloading update…", pct: 0 });
    let downloaded = 0;
    let contentLength = 0;
    try {
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          contentLength = event.data.contentLength ?? 0;
          setUpdateProgress({ text: "Downloading update…", pct: 0 });
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          const pct = contentLength > 0
            ? Math.min(99, Math.round((downloaded / contentLength) * 100))
            : 0;
          setUpdateProgress({ text: "Downloading update…", pct });
        } else {
          setUpdateProgress({ text: "Installing update…", pct: 100 });
        }
      }, { restartAfterInstall: true });
      // Windows exits while the installer runs; other platforms relaunch here.
      await relaunch();
    } catch (e) {
      setUpdateError(String(e));
      setUpdatePhase("error");
    }
  }, []);

  // The startup check runs at the beginning of initialize, before Basalt setup.
  // Hourly checks are independent of engine installation and initialization.
  const checkForStationUpdate = useCallback(async (): Promise<Update | null> => {
    if (!isTauri()) return null;
    try {
      const update = await check();
      if (!update || update.version === dismissedUpdateTag.current) {
        if (update) void update.close().catch(() => {});
        return null;
      }
      setUpdatePhase("idle");
      setUpdateError(null);
      setStationUpdate((current) => {
        if (current) void current.close().catch(() => {});
        return update;
      });
      return update;
    } catch {
      // Update checks are optional; the app remains usable offline.
      return null;
    }
  }, []);

  useEffect(() => {
    if (!isTauri() || !settingsReady || !savedSettings.check_for_updates_on_startup) {
      return;
    }
    const id = setInterval(() => void checkForStationUpdate(), 60 * 60 * 1000);
    return () => clearInterval(id);
  }, [checkForStationUpdate, savedSettings.check_for_updates_on_startup, settingsReady]);

  useEffect(() => {
    if (!isTauri()) return;
    const title = engineWindowTitle(engineInfo);
    document.title = title;
    void invoke("set_window_title", { title }).catch(() => {});
  }, [engineInfo]);

  type ToastKind = "success" | "info" | "warning" | "error";

  const notify = useCallback(
    (kind: ToastKind, title: string, message: string) => {
      toast.add({ type: kind, title, description: message, timeout: 5000 });
    },
    [],
  );

  const fail = useCallback(
    (message: string, title = "Error") => notify("error", title, message),
    [notify],
  );

  const wasRunning = useRef(false);
  useEffect(() => {
    if (wasRunning.current && !status.running && status.last_error) {
      fail(status.last_error, "Engine failed to start");
    }
    wasRunning.current = status.running;
  }, [fail, status.last_error, status.running]);

  const refreshDraftCaps = useCallback(async (model: string, pack?: Pack | null) => {
    if (!isTauri()) return;
    try {
      setDraftCaps(
        await invoke<Capabilities>("get_capabilities", {
          model: model || null,
          pack: pack ?? null,
        }),
      );
    } catch (e) {
      fail(String(e));
    }
  }, [fail]);

  const initialize = useCallback(async () => {
    if (
      !isTauri() ||
      initializationRunning.current ||
      initializationDone.current
    ) {
      return;
    }
    initializationRunning.current = true;
    try {
      if (
        savedSettings.check_for_updates_on_startup &&
        !startupStationUpdateChecked.current
      ) {
        startupStationUpdateChecked.current = true;
        const updateAvailable = await checkForStationUpdate();
        if (updateAvailable) {
          return;
        }
      }
      const init = await invoke<InitialState>("get_initial_state");
      setPresets(init.presets);
      for (const warning of init.config_warnings) {
        fail(`${warning.file}: ${warning.error}`, "Configuration warning");
      }
      setPacks([]);
      setModelsDir(init.models_dir);
      setStatus({
        running: init.running,
        pid: null,
        port: init.port ?? null,
        installed_version: init.installed_version,
        last_error: null,
      });
      setRunningPort(init.running ? (init.port ?? null) : null);
      setEngineInfo(init.engine);
      // The setup popup must also appear when the engine is already
      // installed but the CUDA Toolkit (cuBLAS 13) is missing, otherwise
      // setup_basalt never runs and `basalt serve` fails at first start.
      const needsSetup = !init.basalt_installed || !init.cuda_installed;
      setSetupOpen(needsSetup);
      if (needsSetup) {
        return;
      }

      const scannedPresets = init.presets;
      setPreset(scannedPresets[0] ?? { ...DEFAULT_PRESET });
      initializationDone.current = true;

      // Load packs and prefetch without blocking the window.
      void runStartupPrefetch({
        presets: scannedPresets,
        autoUpdateModels: savedSettings.auto_update_models_on_startup,
        browserSort: savedSettings.browser_sort,
        onPacks: setPacks,
        onDefaultModel: (model) =>
          setPreset((current) =>
            current.model ? current : { ...current, model },
          ),
      }).catch(() => {
        // Individual views retry background prefetch failures.
      });
    } catch (e) {
      fail(String(e), "Startup failed");
    } finally {
      initializationRunning.current = false;
    }
  }, [
    checkForStationUpdate,
    fail,
    savedSettings.auto_update_models_on_startup,
    savedSettings.browser_sort,
    savedSettings.check_for_updates_on_startup,
  ]);

  const dismissStationUpdate = () => {
    if (stationUpdate) {
      dismissedUpdateTag.current = stationUpdate.version;
      void stationUpdate.close().catch(() => {});
    }
    setStationUpdate(null);
    setUpdatePhase("idle");
    setUpdateError(null);
    setUpdateProgress(null);
    if (!initializationDone.current) {
      void initialize();
    }
  };

  const setupBasalt = async () => {
    if (setupRunning.current) return;
    setupRunning.current = true;
    setSetupPhase("downloading");
    setSetupError(null);
    try {
      await invoke("setup_basalt");
      const engine = await invoke<EngineInfo>("get_engine_info").catch(() => null);
      if (engine) setEngineInfo(engine);
      setSetupOpen(false);
      setSetupPhase("idle");
      await initialize();
    } catch (e) {
      setSetupError(String(e));
      setSetupPhase("error");
    } finally {
      setupRunning.current = false;
    }
  };

  // Wait for saved settings, then initialize once before enabling the UI.
  useEffect(() => {
    if (!isTauri() || !settingsReady) return;
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void initialize();
  }, [initialize, settingsReady]);

  useEffect(() => {
    if (!isTauri()) return;
    invoke<AppSettings>("get_app_settings")
      .then((s) => {
        setSavedSettings({ ...DEFAULT_SETTINGS, ...s });
        setSettingsReady(true);
      })
      .catch(() => {
        setSettingsReady(true);
      });
  }, []);

  // UI scale: root font size drives rem-based Tailwind sizing everywhere.
  // Applied live from the Options slider; persisted on Save.
  const applyUiScale = useCallback((scale: number) => {
    document.documentElement.style.fontSize = `${16 * scale}px`;
  }, []);
  useEffect(() => {
    applyUiScale(savedSettings.ui_scale);
  }, [savedSettings.ui_scale, applyUiScale]);

  // Downloads poll for the sidebar badge and Downloads page.
  useEffect(() => {
    if (!isTauri()) return;
    const poll = async () => {
      try {
        setDownloads(await invoke<DownloadInfo[]>("list_downloads"));
      } catch {
        /* backend restarting */
      }
    };
    void poll();
    const id = setInterval(poll, 1500);
    return () => clearInterval(id);
  }, []);

  // Record telemetry snapshots while the server runs.
  useEffect(() => {
    if (!isTauri() || !status.running || !runningPort) return;
    const id = setInterval(() => {
      void invoke("dashboard_stats", { port: runningPort }).catch(() => {});
    }, 3000);
    return () => clearInterval(id);
  }, [status.running, runningPort]);

  const activeDownloads = downloads.filter((d) =>
    ["downloading", "paused"].includes(d.status),
  ).length;

  const pauseDownload = async (id: string) => {
    try {
      await invoke("pause_download", { id });
    } catch (e) {
      fail(String(e));
    }
  };

  const resumeDownload = async (id: string) => {
    try {
      await invoke("resume_download", { id });
    } catch (e) {
      fail(String(e));
    }
  };

  const cancelDownload = async (id: string) => {
    try {
      await invoke("cancel_download", { id });
    } catch (e) {
      fail(String(e));
    }
  };

  // While serving, the stats page (child webview) covers the content area.
  // The server needs a few seconds to warm up, so poll stats_ready every
  // 2 s and only raise the webview once it responds (skeleton meanwhile).
  // Syncs are chained so two set_stats_webview calls never race.
  const [statsReady, setStatsReady] = useState(false);
  const statsSyncRef = useRef<Promise<void>>(Promise.resolve());
  useEffect(() => {
    if (!isTauri() || view !== "serve" || !status.running || !runningPort) {
      // eslint-disable-next-line react-hooks/set-state-in-effect
      setStatsReady(false);
      invoke("close_stats_webview").catch(() => {});
      return;
    }
    setStatsReady(false);
    let cancelled = false;
    const poll = async () => {
      try {
        if (await invoke<boolean>("stats_ready", { port: runningPort })) {
          if (!cancelled) setStatsReady(true);
        }
      } catch {
        /* not up yet */
      }
    };
    void poll();
    const id = setInterval(poll, 2000);
    return () => {
      cancelled = true;
      clearInterval(id);
    };
  }, [view, status.running, runningPort]);

  useEffect(() => {
    if (!statsReady) return;
    const el = contentRef.current;
    if (!el || !runningPort) return;
    const sync = () => {
      const r = el.getBoundingClientRect();
      if (r.width < 10 || r.height < 10) return;
      statsSyncRef.current = statsSyncRef.current.then(async () => {
        try {
          await invoke("set_stats_webview", {
            port: runningPort,
            x: r.left,
            y: r.top,
            width: r.width,
            height: r.height,
          });
        } catch (e) {
          fail(`Could not load the statistics page. ${e}`);
        }
      });
    };
    sync();
    const observer = new ResizeObserver(sync);
    observer.observe(el);
    return () => observer.disconnect();
  }, [statsReady, runningPort, fail]);

  // Status / install-progress pump. (Logs live in the basalt stats page.)
  useEffect(() => {
    if (!isTauri()) return;
    const id = setInterval(async () => {
      try {
        const p = await invoke<[string, number] | null>("get_progress");
        setProgress(p ? { text: p[0], pct: p[1] } : null);
        const s = await invoke<Status>("get_status");
        setRunningPort(s.running ? (s.port ?? null) : null);
        setStatus((prev) =>
          prev.running === s.running &&
          prev.port === s.port &&
          prev.installed_version === s.installed_version &&
          prev.last_error === s.last_error
            ? prev
            : s,
        );
      } catch {
        /* backend restarting */
      }
    }, 200);
    return () => clearInterval(id);
  }, []);

  const loadPreset = (p: Preset) => {
    setPreset(p);
  };

  const openConfigForm = (mode: "new" | "edit", target?: Preset) => {
    // Force a fresh scan so packs added mid-session show up; the
    // backend caches the result for all other lookups.
    if (isTauri()) {
      invoke<Pack[]>("scan_models", { force: true })
        .then(setPacks)
        .catch((e) => fail(String(e)));
    }
    const source = target ?? preset;
    setConfigMode(mode);
    if (mode === "new") {
      const initialDraft: Preset = {
        ...DEFAULT_PRESET,
        name: "",
        alias: "",
        model: "",
        port: 0,
        max_context: 0,
        max_running: 0,
        extra: {},
        raw_model: {},
        raw_engine: {},
        raw_server: {},
      };
      setDraftBaseline(initialDraft);
      setDraft(initialDraft);
      setDraftCaps(null);
      setEditingName("");
    } else {
      const initialDraft: Preset = {
        ...source,
        extra: { ...source.extra },
        raw_model: { ...source.raw_model },
        raw_engine: { ...source.raw_engine },
        raw_server: { ...source.raw_server },
      };
      setDraftBaseline(initialDraft);
      setDraft(initialDraft);
      setDraftCaps(null);
      setEditingName(source.name);
      if (source.model) {
        void refreshDraftCaps(
          source.model,
          packs.find((pack) => pack.file === source.model),
        );
      }
    }
    setOptionalOpen(false);
    setView("config-form");
  };

  const patchDraft = (partial: Partial<Preset>) =>
    setDraft((d) => ({ ...d, ...partial }));

  const saveDraft = async () => {
    // Empty optional numbers fall back to the engine defaults.
    const final: Preset = {
      ...draft,
      port: draft.port || 8080,
      max_context: draft.max_context || 1048576,
      max_running: draft.max_running || 1,
    };
    try {
      await invoke("save_preset", { preset: final });
      setPresets(await invoke<Preset[]>("list_presets"));
      setPreset(final);
      setView("configs");
    } catch (e) {
      fail(`Could not save the configuration. ${e}`, "Save failed");
    }
  };

  const del = async () => {
    try {
      await invoke("delete_preset", { name: editingName });
      const next = await invoke<Preset[]>("list_presets");
      setPresets(next);
      setDelOpen(false);
      setView("configs");
      if (next[0]) loadPreset(next[0]);
      else setPreset({ ...DEFAULT_PRESET, name: "", alias: "", model: "" });
    } catch (e) {
      fail(`Could not delete the configuration. ${e}`, "Delete failed");
    }
  };

  const requestDelete = (name: string) => {
    setEditingName(name);
    setDelOpen(true);
  };

  // Single header action: Serve ⇄ Stop.
  const toggleServe = async () => {
    if (busy) return;
    if (status.running) {
      setBusy(true);
      try {
        await invoke("stop_server");
        invoke("close_stats_webview").catch(() => {});
        setRunningPort(null);
        setStatus((s) => ({
          ...s,
          running: false,
          pid: null,
          port: null,
          last_error: null,
        }));
      } catch (e) {
        fail(`Could not stop the server. ${e}`, "Stop failed");
      } finally {
        setBusy(false);
      }
      return;
    }
    if (!preset.model) {
      fail("Select a model pack before serving.");
      return;
    }
    setBusy(true);
    try {
      const pid = await invoke<number>("start_server", { preset });
      setRunningPort(preset.port || 8080);
      setStatus((s) => ({
        ...s,
        running: true,
        pid,
        port: preset.port || 8080,
        last_error: null,
      }));
    } catch (e) {
      fail(`Could not start the server. ${e}`, "Serve failed");
    } finally {
      setBusy(false);
    }
  };

  const kvRequired = (draftCaps?.kv.length ?? 0) > 0;
  const canSave =
    draftCaps?.supported !== false &&
    (!kvRequired || !!draft.extra["kv"]);
  const configDirty = draftBaseline
    ? stableJson(draft) !== stableJson(draftBaseline)
    : false;
  const isActivePreset = presets.some((p) => p.name === preset.name);

  return (
    <SidebarProvider
      className="h-svh overflow-hidden"
      style={{ "--sidebar-width": "clamp(16rem, 22vw, 24rem)" } as CSSProperties}
    >
      <AppSidebar
        view={view}
        activeDownloads={activeDownloads}
        serverRunning={status.running}
        onViewChange={setView}
      />

      <SidebarInset className="min-w-0 min-h-0 overflow-hidden">
        {/* Header: navigation and the current view's primary action */}
        <header className="flex min-w-0 items-center gap-3 px-4 py-3">
          <SidebarTrigger />
          <Breadcrumb className="min-w-0 flex-1">
            <BreadcrumbList className="min-w-0 flex-nowrap">
              <BreadcrumbItem className="shrink-0">
                <span>Basalt Studio</span>
              </BreadcrumbItem>
              <BreadcrumbSeparator className="shrink-0" />
              <BreadcrumbItem className="min-w-0">
                <BreadcrumbPage className="block min-w-0 truncate">
                  {view === "serve"
                    ? "Serve"
                    : view === "configs"
                      ? "Configs"
                      : view === "config-form"
                        ? configMode === "new"
                          ? "New config"
                          : "Edit config"
                        : view === "browser"
                                ? "Model browser"
                          : view === "library"
                            ? "Library"
                            : view === "downloads"
                              ? "Downloads"
                              : "Options"}
                </BreadcrumbPage>
              </BreadcrumbItem>
            </BreadcrumbList>
          </Breadcrumb>
          <div className="ml-auto flex shrink-0 items-center gap-3">
            {view === "serve" && status.running && (
              <Button
                variant="destructive"
                onClick={() => void toggleServe()}
                disabled={busy}
              >
                {busy ? <Spinner data-icon="inline-start" /> : <Square data-icon="inline-start" />}
                {busy ? "Stopping…" : "Stop server"}
              </Button>
            )}
          </div>
        </header>
        <Separator />


        {view === "browser" ? (
          <ModelBrowser
            packs={packs}
            initialMode={savedSettings.browser_mode}
            initialSort={savedSettings.browser_sort as "downloads" | "likes" | "release" | "relevance"}
          />
        ) : view === "library" ? (
          <Library onPacksChanged={setPacks} />
        ) : view === "downloads" ? (
          <Downloads
            downloads={downloads}
            onPause={pauseDownload}
            onResume={resumeDownload}
            onCancel={cancelDownload}
            onBrowseModels={() => setView("browser")}
          />
        ) : view === "configs" ? (
          <Configs
            presets={presets}
            activeName={preset.name}
            onNew={() => openConfigForm("new")}
            onEdit={(target) => openConfigForm("edit", target)}
            onDelete={requestDelete}
          />
        ) : view === "config-form" ? (
          <ConfigForm
            key={`${configMode}:${editingName}`}
            mode={configMode}
            draft={draft}
            packs={packs}
            draftCaps={draftCaps}
            optionalOpen={optionalOpen}
            modelsDir={modelsDir}
            onDraftChange={patchDraft}
            onOptionalOpenChange={setOptionalOpen}
            onModelChange={(model, pack) => {
              patchDraft({ model });
              void refreshDraftCaps(model, pack);
            }}
            onScanModels={() => {
              if (isTauri()) {
                invoke<Pack[]>("scan_models")
                  .then(setPacks)
                  .catch((e) => fail(String(e)));
              }
            }}
            onSave={() => void saveDraft()}
            saveCardVisible={configDirty}
          />
        ) : view === "options" ? (
          <Options
            initial={savedSettings}
            onSaved={(s) => {
              setSavedSettings(s);
              setSettingsDirty(false);
              notify("success", "Settings saved", "The new settings are active.");
            }}
            onDirtyChange={setSettingsDirty}
            onScaleChange={applyUiScale}
            onSavingChange={setSettingsSaving}
          />
        ) : (
        <div ref={contentRef} className="flex min-h-0 flex-1 flex-col">
          {/* While serving the stats page (child webview) covers this area. */}
          {status.running ? (
            statsReady ? (
              <div className="min-h-0 flex-1" />
            ) : (
              <div className="flex flex-col gap-3 p-4">
                <Skeleton className="h-10 w-64" />
                <Skeleton className="h-40 w-full" />
                <Skeleton className="h-40 w-full" />
                <Skeleton className="h-40 w-2/3" />
              </div>
            )
          ) : (
          <ScrollArea className="min-h-0 flex-1">
            <main className="mx-auto flex min-h-full w-full max-w-3xl flex-col gap-6 p-4 sm:p-6">
              <div className="flex flex-col gap-2">
                <h1 className="text-2xl font-semibold tracking-tight">
                  Serve a model
                </h1>
                <p className="max-w-prose text-sm text-muted-foreground">
                  Choose a saved configuration and start Basalt locally.
                </p>
              </div>

              {presets.length === 0 ? (
                <Empty className="flex-none border py-12">
                  <EmptyHeader>
                    <EmptyMedia variant="icon">
                      <Zap />
                    </EmptyMedia>
                    <EmptyTitle>No configurations yet</EmptyTitle>
                    <EmptyDescription>
                      Create a configuration to choose a model pack and engine
                      settings.
                    </EmptyDescription>
                  </EmptyHeader>
                  <EmptyContent>
                    <Button variant="outline" onClick={() => setView("configs")}>
                      <FileCog data-icon="inline-start" /> Open Configs
                    </Button>
                  </EmptyContent>
                </Empty>
              ) : (
                <Card>
                  <CardHeader>
                    <CardTitle>Configuration</CardTitle>
                    <CardDescription>
                      {isActivePreset
                        ? `Model ${preset.model} uses port ${preset.port || 8080} with a context of ${preset.max_context.toLocaleString()} tokens.`
                        : "Saved configurations keep model and engine settings together."}
                    </CardDescription>
                  </CardHeader>
                  <CardContent className="flex flex-col gap-5">
                    <FieldGroup>
                      <Field label="Config" id="serve-config">
                        <Select
                          items={presets.map((p) => ({
                            label: p.name,
                            value: p.name,
                          }))}
                          value={isActivePreset ? preset.name : null}
                          onValueChange={(v) => {
                            const p = presets.find((x) => x.name === v);
                            if (p) loadPreset(p);
                          }}
                        >
                          <SelectTrigger id="serve-config" className="w-full">
                            <SelectValue placeholder="Select a config" />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectGroup>
                              <SelectLabel>Configs</SelectLabel>
                              {presets.map((p) => (
                                <SelectItem key={p.name} value={p.name}>
                                  {p.name}
                                </SelectItem>
                              ))}
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                      </Field>
                    </FieldGroup>

                    <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                      <p
                        className="text-sm text-muted-foreground"
                        aria-live="polite"
                      >
                        {!isActivePreset
                          ? "Select a configuration to continue."
                          : !preset.model
                            ? "Choose a model pack in Edit config."
                            : null}
                      </p>
                      <div className="flex gap-2">
                        <Button
                          variant="outline"
                          onClick={() => openConfigForm("edit")}
                        >
                          <Pencil data-icon="inline-start" /> Edit config
                        </Button>
                        <Button
                          onClick={toggleServe}
                          disabled={busy || !isActivePreset || !preset.model}
                        >
                          {busy ? (
                            <Spinner data-icon="inline-start" />
                          ) : (
                            <Play data-icon="inline-start" />
                          )}
                          {busy ? "Starting…" : "Serve"}
                        </Button>
                      </div>
                    </div>
                  </CardContent>
                </Card>
              )}

            </main>
          </ScrollArea>
          )}
        </div>
        )}
        {view === "config-form" && configDirty && (
          <div className="absolute inset-x-0 bottom-0 z-20 bg-background">
            <Separator className="mx-0 w-full" />
            <div
              role="toolbar"
              aria-label="Configuration actions"
              className="flex w-full items-center justify-between gap-3 px-4 py-3 sm:px-6"
            >
              <div className="flex flex-col gap-1">
                <p className="text-sm font-medium">Unsaved changes</p>
                <p className="text-xs text-muted-foreground">
                  Save your changes before leaving.
                </p>
              </div>
              <Button type="submit" form="config-form" disabled={!canSave}>
                Save
              </Button>
            </div>
          </div>
        )}
        {view === "options" && settingsDirty && (
          <div className="absolute inset-x-0 bottom-0 z-20 bg-background">
            <Separator className="mx-0 w-full" />
            <div
              role="toolbar"
              aria-label="Settings actions"
              className="flex w-full items-center justify-between gap-3 px-4 py-3 sm:px-6"
            >
              <div className="flex flex-col gap-1">
                <p className="text-sm font-medium">Unsaved changes</p>
                <p className="text-xs text-muted-foreground">
                  Save your changes before leaving.
                </p>
              </div>
              <Button type="submit" form="options-form" disabled={settingsSaving}>
                {settingsSaving ? "Saving…" : "Save"}
              </Button>
            </div>
          </div>
        )}
        <AlertDialog open={delOpen} onOpenChange={setDelOpen}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Delete &quot;{editingName}&quot;?</AlertDialogTitle>
              <AlertDialogDescription>
                This configuration will be removed. This action cannot be undone.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction variant="destructive" onClick={del}>
                Delete
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>

      </SidebarInset>

      <ProgressDialog
        open={setupOpen}
        onOpenChange={() => {
          // Escape and outside clicks cannot dismiss mandatory setup.
        }}
        title="Install Basalt"
        description="Basalt Studio installs the engine, the CUDA 13 Toolkit (cuBLAS) and portable Python runtime in its own folder. No system-wide installation is needed."
        showProgress={setupPhase === "downloading"}
        variant="bar"
        value={progress?.pct ?? 0}
        label={progress?.text ?? "Downloading Basalt…"}
        error={setupPhase === "error" ? setupError : null}
        actions={
          setupPhase !== "downloading" ? (
            <AlertDialogAction
              onClick={(event) => {
                event.preventDefault();
                void setupBasalt();
              }}
            >
              {setupPhase === "error" ? "Try again" : "Install Basalt"}
            </AlertDialogAction>
          ) : null
        }
      />

      <ProgressDialog
        open={!!stationUpdate}
        onOpenChange={(open) => {
          if (!open && updatePhase !== "updating") dismissStationUpdate();
        }}
        title="Update available"
        description={
          stationUpdate
            ? `Install the signed Basalt Studio ${stationUpdate.version} update from GitHub Releases? Your models and configurations stay unchanged.`
            : undefined
        }
        showProgress={updatePhase === "updating"}
        variant="bar"
        value={updateProgress?.pct ?? 0}
        label={updateProgress?.text ?? "Updating Basalt Studio…"}
        error={updatePhase === "error" ? updateError : null}
        actions={
          updatePhase === "updating" ? null : updatePhase === "error" ? (
            <AlertDialogAction onClick={dismissStationUpdate}>Close</AlertDialogAction>
          ) : (
            <>
              <AlertDialogCancel onClick={dismissStationUpdate}>
                Later
              </AlertDialogCancel>
              <AlertDialogAction
                onClick={(event) => {
                  // Keep the dialog open while the updater downloads.
                  event.preventDefault();
                  void applyStationUpdate(stationUpdate);
                }}
              >
                Install update
              </AlertDialogAction>
            </>
          )
        }
      />

    </SidebarProvider>
  );
}

function Field({
  label,
  id,
  required = false,
  children,
  className,
}: {
  label: string;
  id: string;
  required?: boolean;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <FieldShadcn className={className}>
      <FieldLabel htmlFor={id}>
        {label}
        {required && (
          <span className="text-destructive" aria-hidden>
            *
          </span>
        )}
      </FieldLabel>
      {children}
    </FieldShadcn>
  );
}