"use client";

import { invoke } from "@tauri-apps/api/core";
import Image from "next/image";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import {
  BookOpen,
  Download,
  FileCog,
  Pencil,
  Play,
  Settings,
  Square,
  Store,
  Trash2,
  Zap,
} from "lucide-react";
import ModelBrowser, {
  primeAvatarCache,
  primeDeviceInfo,
  primeModelBrowserCache,
  type DeviceInfo,
  type SearchPage,
} from "@/components/model-browser";
import Library, {
  primeLibraryCache,
  type LibraryModel,
} from "@/components/library";
import Downloads, { DownloadInfo } from "@/components/downloads";
import Options, { AppSettings, DEFAULT_SETTINGS } from "@/components/options";
import ConfigForm from "@/components/config-form";
import Configs from "@/components/configs";
import type { Capabilities, Pack, Preset } from "@/lib/config-types";
import { engineWindowTitle, type EngineInfo } from "@/lib/engine-types";
import { cn } from "@/lib/utils";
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
  BreadcrumbLink,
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
import { CircularProgress } from "@/components/ui/circular-progress";
import {
  Progress,
  ProgressLabel,
  ProgressValue,
} from "@/components/ui/progress";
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
  Sidebar,
  SidebarContent,
  SidebarGroup,
  SidebarGroupContent,
  SidebarFooter,
  SidebarHeader,
  SidebarInset,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarTrigger,
} from "@/components/ui/sidebar";
import { Skeleton } from "@/components/ui/skeleton";
import { Spinner } from "@/components/ui/spinner";
import { toast } from "@/components/ui/toast";

interface Status {
  running: boolean;
  pid: number | null;
  installed_version: string;
}

interface InitialState {
  presets: Preset[];
  packs: Pack[];
  installed_version: string;
  engine: EngineInfo;
  basalt_installed: boolean;
  running: boolean;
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

const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export default function Page() {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [packs, setPacks] = useState<Pack[]>([]);
  const [preset, setPreset] = useState<Preset>(DEFAULT_PRESET);
  const [modelsDir, setModelsDir] = useState("");
  const [status, setStatus] = useState<Status>({
    running: false,
    pid: null,
    installed_version: "",
  });
  const [basaltInstalled, setBasaltInstalled] = useState<boolean | null>(null);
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
  const [view, setView] = useState<
    "serve" | "configs" | "config-form" | "browser" | "library" | "downloads" | "options"
  >("serve");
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
  const [initializationOpen, setInitializationOpen] = useState(false);
  const [initializationLabel, setInitializationLabel] = useState("Loading…");
  const [initializationProgress, setInitializationProgress] = useState(0);
  const [initializationError, setInitializationError] = useState<string | null>(null);
  const [initializationComplete, setInitializationComplete] = useState(false);
  const initializationRunning = useRef(false);
  const initializationDone = useRef(false);

  // Tauri's built-in updater verifies signed GitHub Releases manifests. Check
  // after setup and hourly; dismissing a version keeps it hidden for this session.
  useEffect(() => {
    if (
      !isTauri() ||
      !initializationComplete ||
      basaltInstalled !== true ||
      !settingsReady ||
      !savedSettings.check_for_updates_on_startup
    ) {
      return;
    }
    let cancelled = false;
    const checkForStationUpdate = async () => {
      try {
        const update = await check();
        if (cancelled || !update || update.version === dismissedUpdateTag.current) {
          if (update && !cancelled) void update.close().catch(() => {});
          return;
        }
        setUpdatePhase("idle");
        setUpdateError(null);
        setStationUpdate((current) => {
          if (current) void current.close().catch(() => {});
          return update;
        });
      } catch {
        // Update checks are optional; the app remains usable offline.
      }
    };
    void checkForStationUpdate();
    const id = setInterval(() => void checkForStationUpdate(), 60 * 60 * 1000);
    return () => {
      cancelled = true;
      clearInterval(id);
    };
  }, [basaltInstalled, initializationComplete, savedSettings.check_for_updates_on_startup, settingsReady]);

  const dismissStationUpdate = () => {
    if (stationUpdate) {
      dismissedUpdateTag.current = stationUpdate.version;
      void stationUpdate.close().catch(() => {});
    }
    setStationUpdate(null);
    setUpdatePhase("idle");
    setUpdateError(null);
    setUpdateProgress(null);
  };

  const applyStationUpdate = async () => {
    if (!stationUpdate) return;
    setUpdatePhase("updating");
    setUpdateError(null);
    setUpdateProgress({ text: "Downloading update…", pct: 0 });
    let downloaded = 0;
    let contentLength = 0;
    try {
      await stationUpdate.downloadAndInstall((event) => {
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
  };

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
    setInitializationOpen(true);
    setInitializationError(null);
    setInitializationProgress(0);
    setInitializationLabel("Loading saved configurations…");
    const step = (label: string, progress: number) => {
      setInitializationLabel(label);
      setInitializationProgress(progress);
    };
    try {
      const init = await invoke<InitialState>("get_initial_state");
      setPresets(init.presets);
      setPacks(init.packs);
      setModelsDir(init.models_dir);
      setStatus({
        running: init.running,
        pid: null,
        installed_version: init.installed_version,
      });
      setBasaltInstalled(init.basalt_installed);
      setEngineInfo(init.engine);
      setSetupOpen(!init.basalt_installed);
      if (!init.basalt_installed) {
        setInitializationOpen(false);
        return;
      }

      step("Scanning models and configurations…", 15);
      const [scannedPacks, scannedPresets] = await Promise.all([
        invoke<Pack[]>("scan_models", { force: true }),
        invoke<Preset[]>("list_presets"),
      ]);
      setPacks(scannedPacks);
      setPresets(scannedPresets);

      step("Checking Basalt availability and updates…", 30);
      await invoke("check_for_basalt_update").catch(() => null);

      step("Prefetching library…", 45);
      let library: LibraryModel[] = [];
      try {
        library = await invoke<LibraryModel[]>("library_scan");
        primeLibraryCache(library);
      } catch {
        // The library can retry when it opens if the network is unavailable.
      }

      step("Prefetching official models…", 60);
      const deviceInfo = await invoke<DeviceInfo>("device_info").catch(() => null);
      primeDeviceInfo(deviceInfo);
      try {
        const page = await invoke<SearchPage>("hf_search", {
          query: "",
          mode: "official",
          sort: savedSettings.browser_sort,
          cursor: null,
          limit: 30,
        });
        const officialPage: SearchPage = {
          ...page,
          models: page.models.filter((model) => model.author === "jesdga"),
        };
        primeModelBrowserCache(
          "official",
          savedSettings.browser_sort,
          officialPage,
        );
        const authors = [
          ...new Set(
            officialPage.models
              .filter((model) => model.basalt_files.length > 0)
              .map((model) => model.author),
          ),
        ];
        await Promise.all(
          authors.map(async (author) => {
            try {
              const url = await invoke<string | null>("author_avatar", { author });
              primeAvatarCache(author, url);
            } catch {
              primeAvatarCache(author, null);
            }
          }),
        );
      } catch {
        // The browser can retry its first search when it opens.
      }

      step("Starting model updates…", 75);
      if (savedSettings.auto_update_models_on_startup) {
        await Promise.all(
          library
            .filter((model) => model.update_available && model.repo)
            .map(async (model) => {
              try {
                await invoke("start_download", {
                  repo: model.repo,
                  file: model.file,
                });
              } catch {
                // An existing download or an offline failure must not block startup.
              }
            }),
        );
      }

      step("Loading configuration…", 90);
      const first = scannedPresets[0] ?? {
        ...DEFAULT_PRESET,
        model: scannedPacks[0]?.file ?? "",
      };
      setPreset(first);
      step("Ready", 100);
      initializationDone.current = true;
      setInitializationComplete(true);
      setInitializationOpen(false);
    } catch (e) {
      setInitializationError(String(e));
    } finally {
      initializationRunning.current = false;
    }
  }, [
    savedSettings.auto_update_models_on_startup,
    savedSettings.browser_sort,
  ]);

  const setupBasalt = async () => {
    if (setupRunning.current) return;
    setupRunning.current = true;
    setSetupPhase("downloading");
    setSetupError(null);
    try {
      await invoke("setup_basalt");
      const engine = await invoke<EngineInfo>("get_engine_info").catch(() => null);
      if (engine) setEngineInfo(engine);
      setBasaltInstalled(true);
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
    ["downloading", "converting", "paused"].includes(d.status),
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
          fail(`stats page failed: ${e}`);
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
        setStatus((prev) =>
          prev.running === s.running &&
          prev.installed_version === s.installed_version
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
      fail(`save failed: ${e}`, "Save failed");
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
      fail(`delete failed: ${e}`, "Delete failed");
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
        setStatus((s) => ({ ...s, running: false, pid: null }));
      } catch (e) {
        fail(`stop failed: ${e}`, "Stop failed");
      } finally {
        setBusy(false);
      }
      return;
    }
    if (!preset.model) {
      fail("no model pack selected");
      return;
    }
    setBusy(true);
    try {
      const pid = await invoke<number>("start_server", { preset });
      setRunningPort(preset.port || 8080);
      setStatus((s) => ({ ...s, running: true, pid }));
    } catch (e) {
      fail(`serve failed: ${e}`, "Serve failed");
    } finally {
      setBusy(false);
    }
  };

  const kvRequired = (draftCaps?.kv.length ?? 0) > 0;
  const canSave =
    !!draft.name.trim() &&
    !!draft.model &&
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
      <Sidebar collapsible="icon">
        <SidebarHeader className="flex-row items-center gap-2 px-3 py-3">
          <Image
            src="/favicon.ico"
            alt=""
            width={24}
            height={24}
            className="size-6 shrink-0 rounded-sm"
          />
          <span className="truncate text-sm font-semibold group-data-[collapsible=icon]:hidden">
            Basalt Station
          </span>
        </SidebarHeader>
        <SidebarContent>
          <SidebarGroup>
            <SidebarGroupContent>
              <SidebarMenu className="gap-1">
                <SidebarMenuItem>
                  <SidebarMenuButton
                    isActive={view === "serve"}
                    tooltip="Serve"
                    onClick={() => setView("serve")}
                  >
                    <Zap className={cn(status.running && "fill-primary text-primary")} />
                    <span>Serve</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
                <SidebarMenuItem>
                  <SidebarMenuButton
                    isActive={view === "configs" || view === "config-form"}
                    tooltip="Configs"
                    onClick={() => setView("configs")}
                  >
                    <FileCog />
                    <span>Configs</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
                <SidebarMenuItem>
                  <SidebarMenuButton
                    isActive={view === "browser"}
                    tooltip="Model Browser"
                    onClick={() => setView("browser")}
                  >
                    <Store />
                    <span>Model Browser</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
                <SidebarMenuItem>
                  <SidebarMenuButton
                    isActive={view === "library"}
                    tooltip="Library"
                    onClick={() => setView("library")}
                  >
                    <BookOpen />
                    <span>Library</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              </SidebarMenu>
            </SidebarGroupContent>
          </SidebarGroup>
        </SidebarContent>
        <SidebarFooter>
            <SidebarMenu className="gap-1">
              <SidebarMenuItem>
                <SidebarMenuButton
                  isActive={view === "downloads"}
                  tooltip="Downloads"
                  onClick={() => setView("downloads")}
                >
                  <Download />
                  <span>Downloads</span>
                </SidebarMenuButton>
                {activeDownloads > 0 && (
                  <SidebarMenuBadge className="bg-primary text-primary-foreground">
                    {activeDownloads}
                  </SidebarMenuBadge>
                )}
              </SidebarMenuItem>
              <SidebarMenuItem>
                <SidebarMenuButton
                  tooltip="Settings"
                  isActive={view === "options"}
                  onClick={() => setView("options")}
                >
                  <Settings />
                  <span>Settings</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            </SidebarMenu>
        </SidebarFooter>
      </Sidebar>

      <SidebarInset className="min-w-0 min-h-0 overflow-hidden">
        {/* Header: navigation and the current view's primary action */}
        <header className="flex min-w-0 items-center gap-3 px-4 py-3">
          <SidebarTrigger />
          <Breadcrumb className="min-w-0 flex-1">
            <BreadcrumbList className="min-w-0 flex-nowrap">
              <BreadcrumbItem className="shrink-0">
                <BreadcrumbLink href="/">Basalt Station</BreadcrumbLink>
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
                          ? "Model Browser"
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
            {engineInfo && (
              <span
                className="hidden whitespace-nowrap text-xs text-muted-foreground sm:inline"
                aria-label="Current Basalt release"
              >
                Current Release: {engineInfo.version || "Not installed"}
              </span>
            )}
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
          <Library />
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
              notify("success", "Settings saved", "saved settings");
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
                        ? `${preset.model}. Port ${preset.port || 8080}, context ${preset.max_context.toLocaleString()} tokens.`
                        : "Saved presets keep your model and engine settings together."}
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
                          {busy ? "Working…" : "Serve"}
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
        {((view === "options" && settingsDirty) ||
          (view === "config-form" && configDirty)) && (
          <div className="pointer-events-none absolute inset-x-0 bottom-0 z-20 flex justify-center px-4 pb-4 sm:px-6">
            <Card className="pointer-events-auto w-full max-w-3xl gap-0 py-3 shadow-lg">
              <CardContent className="flex items-center justify-between gap-3">
                <div className="flex flex-col gap-1">
                  <p className="text-sm font-medium">Unsaved changes</p>
                  <p className="text-xs text-muted-foreground">
                    Save your changes before leaving.
                  </p>
                </div>
                <div
                  role="toolbar"
                  aria-label="View actions"
                  className="flex items-center gap-2"
                >
                  {view === "config-form" && configMode === "edit" && (
                    <Button
                      type="button"
                      variant="destructive"
                      onClick={() => requestDelete(editingName)}
                    >
                      <Trash2 data-icon="inline-start" /> Delete
                    </Button>
                  )}
                  <Button
                    type="submit"
                    form={view === "options" ? "options-form" : "config-form"}
                    disabled={view === "options" ? settingsSaving : !canSave}
                  >
                    {view === "options" && settingsSaving ? "Saving…" : "Save"}
                  </Button>
                </div>
              </CardContent>
            </Card>
          </div>
        )}
        <AlertDialog open={delOpen} onOpenChange={setDelOpen}>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Delete “{editingName}”?</AlertDialogTitle>
              <AlertDialogDescription>
                This config will be removed. This cannot be undone.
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

      <AlertDialog
        open={initializationOpen}
        onOpenChange={() => {
          // Initialization cannot be dismissed until it finishes or reports an error.
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Initializing Basalt Station</AlertDialogTitle>
          </AlertDialogHeader>
          <div className="flex flex-col items-center gap-3 py-2">
            <CircularProgress value={initializationProgress} />
            <p className="text-sm text-muted-foreground" aria-live="polite">
              {initializationLabel}
            </p>
          </div>
          {initializationError ? (
            <>
              <p className="text-sm text-destructive" role="alert">
                {initializationError}
              </p>
              <AlertDialogFooter>
                <AlertDialogAction
                  onClick={(event) => {
                    event.preventDefault();
                    void initialize();
                  }}
                >
                  Retry
                </AlertDialogAction>
              </AlertDialogFooter>
            </>
          ) : null}
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={setupOpen}
        onOpenChange={() => {
          // Escape and outside clicks cannot dismiss mandatory setup.
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Install Basalt</AlertDialogTitle>
            <AlertDialogDescription>
              Install the Basalt engine and its portable Python runtime. Everything
              stays inside Basalt Station; no system-wide installation is needed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {setupPhase === "downloading" ? (
            <div className="flex flex-col gap-2 py-2">
              <Progress value={progress?.pct ?? 0}>
                <ProgressLabel className="text-sm">
                  {progress?.text ?? "Downloading Basalt…"}
                </ProgressLabel>
                <ProgressValue className="text-sm" />
              </Progress>
            </div>
          ) : setupPhase === "error" ? (
            <p className="text-sm text-destructive" role="alert">
              {setupError}
            </p>
          ) : null}
          {setupPhase !== "downloading" && (
            <AlertDialogFooter>
              <AlertDialogAction
                onClick={(e) => {
                  e.preventDefault();
                  void setupBasalt();
                }}
              >
                {setupPhase === "error" ? "Try again" : "Install Basalt"}
              </AlertDialogAction>
            </AlertDialogFooter>
          )}
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={!!stationUpdate}
        onOpenChange={(open) => {
          if (!open && updatePhase !== "updating") dismissStationUpdate();
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Update available</AlertDialogTitle>
            <AlertDialogDescription>
              {stationUpdate &&
                `Basalt Station ${stationUpdate.version} is available. `}
              Install the signed update from GitHub Releases? Your models and
              configs are kept.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {updatePhase === "updating" ? (
            <div className="flex flex-col gap-2 py-2">
              <Progress value={updateProgress?.pct ?? 0}>
                <ProgressLabel className="text-sm">
                  {updateProgress?.text ?? "Updating Basalt Station…"}
                </ProgressLabel>
                <ProgressValue className="text-sm" />
              </Progress>
            </div>
          ) : updatePhase === "error" ? (
            <p className="text-sm text-destructive">{updateError}</p>
          ) : null}
          <AlertDialogFooter>
            {updatePhase === "updating" ? null : updatePhase === "error" ? (
              <AlertDialogAction onClick={dismissStationUpdate}>Close</AlertDialogAction>
            ) : (
              <>
                <AlertDialogCancel onClick={dismissStationUpdate}>
                  Later
                </AlertDialogCancel>
                <AlertDialogAction
                  onClick={(e) => {
                    // Keep the dialog open while the updater downloads.
                    e.preventDefault();
                    void applyStationUpdate();
                  }}
                >
                  Install update
                </AlertDialogAction>
              </>
            )}
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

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