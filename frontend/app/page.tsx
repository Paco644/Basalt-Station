"use client";

import { invoke } from "@tauri-apps/api/core";
import {
  BookOpen,
  Download,
  Pencil,
  Play,
  Plus,
  Settings,
  Square,
  Store,
  Trash2,
  Zap,
} from "lucide-react";
import ModelBrowser from "@/components/model-browser";
import Library, { type LibraryModel } from "@/components/library";
import Downloads, { DownloadInfo } from "@/components/downloads";
import Options, { AppSettings, DEFAULT_SETTINGS } from "@/components/options";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import {
  Accordion,
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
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
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import {
  Progress,
  ProgressLabel,
  ProgressValue,
} from "@/components/ui/progress";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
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
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast";

type Json = Record<string, unknown>;

interface Preset {
  name: string;
  alias: string;
  model: string;
  port: number;
  max_context: number;
  max_running: number;
  extra: Json;
  raw_model: Json;
  raw_engine: Json;
}

interface Pack {
  file: string;
  arch: string | null;
  vision: boolean;
  chat_protocol: string | null;
}

interface ParamDef {
  key: string;
  label: string;
  group: string;
  kind: "bool" | "int" | "float" | "text" | "choice" | "kv" | "effort";
  choices: string[];
  scope: "model" | "engine";
  default: unknown;
  always: boolean;
}

interface Capabilities {
  pack: Pack | null;
  kv: string[];
  ple_io: boolean;
  max_running: boolean;
  efforts: string[] | null;
  params: ParamDef[];
}

interface Status {
  running: boolean;
  pid: number | null;
  installed_version: string;
}

interface BasaltUpdate {
  tag: string;
  url: string;
  installed: string;
  sha256: string;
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

const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export default function Page() {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [packs, setPacks] = useState<Pack[]>([]);
  const [preset, setPreset] = useState<Preset>(DEFAULT_PRESET);
  const [caps, setCaps] = useState<Capabilities | null>(null);
  const [modelsDir, setModelsDir] = useState("");
  const [status, setStatus] = useState<Status>({
    running: false,
    pid: null,
    installed_version: "",
  });
  const [progress, setProgress] = useState<{ text: string; pct: number } | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [sheetOpen, setSheetOpen] = useState(false);
  const [sheetMode, setSheetMode] = useState<"new" | "edit">("new");
  const [editingName, setEditingName] = useState("");
  const [draft, setDraft] = useState<Preset>(DEFAULT_PRESET);
  const [draftCaps, setDraftCaps] = useState<Capabilities | null>(null);
  const [optionalOpen, setOptionalOpen] = useState(false);
  const [delOpen, setDelOpen] = useState(false);
  const [view, setView] = useState<"serve" | "browser" | "library" | "downloads" | "options">("serve");
  const [savedSettings, setSavedSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [settingsDirty, setSettingsDirty] = useState(false);
  const [settingsSaving, setSettingsSaving] = useState(false);
  const [basaltUpdate, setBasaltUpdate] = useState<BasaltUpdate | null>(null);
  const [updatePhase, setUpdatePhase] = useState<"idle" | "updating" | "error">("idle");
  const [updateError, setUpdateError] = useState<string | null>(null);
  const dismissedUpdateTag = useRef<string | null>(null);
  const [downloads, setDownloads] = useState<DownloadInfo[]>([]);
  const [libraryUpdateCount, setLibraryUpdateCount] = useState(0);
  const [runningPort, setRunningPort] = useState<number | null>(null);
  const contentRef = useRef<HTMLDivElement>(null);

  // Check for a newer Basalt release on startup (and hourly). A
  // newer tag opens the update modal, once per tag per session.
  useEffect(() => {
    if (!isTauri()) return;
    const check = () =>
      invoke<BasaltUpdate | null>("check_for_basalt_update")
        .then((update) => {
          if (update && update.tag !== dismissedUpdateTag.current) {
            setUpdatePhase("idle");
            setUpdateError(null);
            setBasaltUpdate(update);
          }
        })
        .catch(() => {});
    check();
    const id = setInterval(check, 60 * 60 * 1000);
    return () => clearInterval(id);
  }, []);

  const dismissBasaltUpdate = () => {
    if (basaltUpdate) dismissedUpdateTag.current = basaltUpdate.tag;
    setBasaltUpdate(null);
  };

  const applyBasaltUpdate = async () => {
    if (!basaltUpdate) return;
    setUpdatePhase("updating");
    try {
      await invoke("apply_basalt_update", {
        tag: basaltUpdate.tag,
        url: basaltUpdate.url,
      });
      // Fresh install picked up on relaunch.
      await invoke("restart_app");
    } catch (e) {
      setUpdateError(String(e));
      setUpdatePhase("error");
    }
  };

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

  const refreshCaps = useCallback(async (model: string) => {
    if (!isTauri()) return;
    try {
      setCaps(
        await invoke<Capabilities>("get_capabilities", {
          model: model || null,
        }),
      );
    } catch (e) {
      fail(String(e));
    }
  }, [fail]);

  const refreshDraftCaps = useCallback(async (model: string) => {
    if (!isTauri()) return;
    try {
      setDraftCaps(
        await invoke<Capabilities>("get_capabilities", {
          model: model || null,
        }),
      );
    } catch (e) {
      fail(String(e));
    }
  }, [fail]);

  const load = useCallback(async () => {
    if (!isTauri()) return;
    try {
      const init = await invoke<{
        presets: Preset[];
        packs: Pack[];
        installed_version: string;
        running: boolean;
        models_dir: string;
        configs_dir: string;
        basalt_dir: string;
        db_path: string;
      }>("get_initial_state");
      setPresets(init.presets);
      setPacks(init.packs);
      setModelsDir(init.models_dir);
      setStatus({
        running: init.running,
        pid: null,
        installed_version: init.installed_version,
      });
      const first = init.presets[0] ?? {
        ...DEFAULT_PRESET,
        model: init.packs[0]?.file ?? "",
      };
      setPreset(first);
      await refreshCaps(first.model);
    } catch (e) {
      fail(String(e));
    }
  }, [refreshCaps, fail]);

  // Initial load from the Tauri backend (async, not a render cascade).
  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    load();
  }, [load]);

  useEffect(() => {
    if (!isTauri()) return;
    invoke<AppSettings>("get_app_settings")
      .then((s) => {
        setSavedSettings(s);
      })
      .catch(() => {});
  }, []);

  // UI scale: root font size drives rem-based Tailwind sizing everywhere.
  // Applied live from the Options slider; persisted on Save.
  const applyUiScale = useCallback((scale: number) => {
    document.documentElement.style.fontSize = `${16 * scale}px`;
  }, []);
  useEffect(() => {
    applyUiScale(savedSettings.ui_scale);
  }, [savedSettings.ui_scale, applyUiScale]);

  const refreshLibraryUpdates = useCallback(async () => {
    if (!isTauri()) return;
    try {
      const models = await invoke<LibraryModel[]>("library_scan");
      setLibraryUpdateCount(
        models.filter((model) => model.update_available).length,
      );
    } catch {
      // Keep the last known count while the backend is restarting.
    }
  }, []);

  // Re-check after download state changes and periodically while the app is open.
  const downloadStatusKey = downloads
    .map((download) => `${download.id}:${download.status}`)
    .join("|");

  useEffect(() => {
    if (!isTauri()) return;
    // eslint-disable-next-line react-hooks/set-state-in-effect
    void refreshLibraryUpdates();
    const id = setInterval(() => void refreshLibraryUpdates(), 60_000);
    return () => clearInterval(id);
  }, [downloadStatusKey, refreshLibraryUpdates]);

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
    ["downloading", "converting"].includes(d.status),
  ).length;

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
    refreshCaps(p.model);
  };

  const openSheet = (mode: "new" | "edit") => {
    // Force a fresh scan so packs added mid-session show up; the
    // backend caches the result for all other lookups.
    if (isTauri()) {
      invoke<Pack[]>("scan_models", { force: true })
        .then(setPacks)
        .catch((e) => fail(String(e)));
    }
    setSheetMode(mode);
    if (mode === "new") {
      setDraft({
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
      });
      setDraftCaps(null);
    } else {
      setDraft({
        ...preset,
        extra: { ...preset.extra },
        raw_model: { ...preset.raw_model },
        raw_engine: { ...preset.raw_engine },
      });
      setDraftCaps(caps);
      setEditingName(preset.name);
    }
    setOptionalOpen(false);
    setSheetOpen(true);
  };

  const patchDraft = (partial: Partial<Preset>) =>
    setDraft((d) => ({ ...d, ...partial }));

  const setDraftExtra = (key: string, value: unknown) =>
    setDraft((d) => ({ ...d, extra: { ...d.extra, [key]: value } }));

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
      refreshCaps(final.model);
      setSheetOpen(false);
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
      setSheetOpen(false);
      if (next[0]) loadPreset(next[0]);
      else setPreset({ ...DEFAULT_PRESET, name: "", alias: "", model: "" });
    } catch (e) {
      fail(`delete failed: ${e}`, "Delete failed");
    }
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

  const draftGroups = [
    ...new Set(
      (draftCaps?.params ?? [])
        .filter((d) => d.key !== "kv")
        .map((d) => d.group),
    ),
  ];
  const kvRequired = (draftCaps?.kv.length ?? 0) > 0;
  const draftKv =
    typeof draft.extra["kv"] === "string" ? draft.extra["kv"] : null;
  const canSave =
    !!draft.name.trim() &&
    !!draft.model &&
    (!kvRequired || !!draft.extra["kv"]);
  const isActivePreset = presets.some((p) => p.name === preset.name);

  return (
    <SidebarProvider
      className="h-svh overflow-hidden"
      style={{ "--sidebar-width": "clamp(16rem, 22vw, 24rem)" } as CSSProperties}
    >
      <Sidebar collapsible="icon">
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
                    <Zap />
                    <span>Serve</span>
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
                  {libraryUpdateCount > 0 && (
                    <SidebarMenuBadge
                      className="bg-primary text-primary-foreground group-data-[collapsible=icon]:right-0! group-data-[collapsible=icon]:top-0! group-data-[collapsible=icon]:flex! group-data-[collapsible=icon]:size-2! group-data-[collapsible=icon]:min-w-2! group-data-[collapsible=icon]:rounded-full! group-data-[collapsible=icon]:p-0!"
                      title={`${libraryUpdateCount} model update${libraryUpdateCount === 1 ? "" : "s"} available`}
                      aria-label={`${libraryUpdateCount} model update${libraryUpdateCount === 1 ? "" : "s"} available`}
                    >
                      <span className="group-data-[collapsible=icon]:hidden">
                        {libraryUpdateCount}
                      </span>
                    </SidebarMenuBadge>
                  )}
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
                  tooltip="Options"
                  isActive={view === "options"}
                  onClick={() => setView("options")}
                >
                  <Settings />
                  <span>Options</span>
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
          {view === "options" ? (
            <Button
              className="ml-auto"
              type="submit"
              form="options-form"
              disabled={!settingsDirty || settingsSaving}
            >
              {settingsSaving ? "Saving…" : "Save"}
            </Button>
          ) : view === "serve" ? (
            status.running ? (
              <Button
                variant="destructive"
                className="ml-auto"
                onClick={() => void toggleServe()}
                disabled={busy}
              >
                {busy ? <Spinner data-icon="inline-start" /> : <Square data-icon="inline-start" />}
                {busy ? "Stopping…" : "Stop server"}
              </Button>
            ) : presets.length > 0 ? (
              <Button variant="outline" className="ml-auto" onClick={() => openSheet("new")}>
                <Plus data-icon="inline-start" /> New config
              </Button>
            ) : null
          ) : null}
        </header>
        <Separator />


        {view === "browser" ? (
          <ModelBrowser
            packs={packs}
            initialMode={savedSettings.browser_mode}
            initialSort={savedSettings.browser_sort as "downloads" | "likes" | "release" | "relevance"}
          />
        ) : view === "library" ? (
          <Library onUpdateCountChange={setLibraryUpdateCount} />
        ) : view === "downloads" ? (
          <Downloads
            downloads={downloads}
            onCancel={cancelDownload}
            onBrowseModels={() => setView("browser")}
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
                    <Button onClick={() => openSheet("new")}>
                      <Plus data-icon="inline-start" /> New config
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
                            : "Ready to start the local server."}
                      </p>
                      <div className="flex gap-2">
                        <Button
                          variant="outline"
                          onClick={() => openSheet("edit")}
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

              {progress && (
                <Progress value={progress.pct}>
                  <ProgressLabel>{progress.text}</ProgressLabel>
                  <ProgressValue />
                </Progress>
              )}
            </main>
          </ScrollArea>
          )}
        </div>
        )}
        {/* Config form (right sheet) */}
        <Sheet open={sheetOpen} onOpenChange={setSheetOpen}>
          <SheetContent side="right" className="gap-0 overflow-y-auto sm:max-w-md">
            <SheetHeader>
              <SheetTitle>
                {sheetMode === "new" ? "New config" : "Edit config"}
              </SheetTitle>
              <SheetDescription>
                Required fields are marked with *. Everything else is optional.
              </SheetDescription>
            </SheetHeader>

            <div className="flex flex-col gap-4 px-4 py-4">
              <Field label="Name" id="draft-name" required>
                <Input
                  id="draft-name"
                  value={draft.name}
                  onChange={(e) => patchDraft({ name: e.target.value })}
                  placeholder="my-config"
                />
              </Field>

              <Field label="Model pack" id="draft-model" required>
                <Select
                  items={packs.map((p) => ({
                    label: p.arch ? `${p.file} (${p.arch})` : p.file,
                    value: p.file,
                  }))}
                  value={draft.model || null}
                  onOpenChange={(open) => {
                    // Use the backend's cached scan (instant) so a
                    // stale/empty list never lingers in the dropdown.
                    if (open && isTauri()) {
                      invoke<Pack[]>("scan_models")
                        .then(setPacks)
                        .catch((e) => fail(String(e)));
                    }
                  }}
                  onValueChange={(v) => {
                    if (!v) return;
                    patchDraft({ model: v });
                    refreshDraftCaps(v);
                  }}
                >
                  <SelectTrigger id="draft-model" className="w-full">
                    <SelectValue placeholder="Select a model pack" />
                  </SelectTrigger>
                  <SelectContent>
                    {packs.length === 0 ? (
                      <div className="px-2 py-1.5 text-sm text-muted-foreground">
                        No .basalt packs in the models folder
                        {modelsDir && (
                          <span className="block break-all font-mono text-xs">
                            {modelsDir}
                          </span>
                        )}
                      </div>
                    ) : (
                      <SelectGroup>
                        <SelectLabel>Model packs</SelectLabel>
                        {packs.map((p) => (
                          <SelectItem key={p.file} value={p.file}>
                            {p.file}
                            {p.arch ? ` (${p.arch})` : ""}
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    )}
                  </SelectContent>
                </Select>
              </Field>

              {draftCaps && draftCaps.kv.length > 0 && (
                <Field label="KV cache" id="draft-kv" required>
                  <Select
                    items={draftCaps.kv.map((k) => ({ label: k, value: k }))}
                    value={
                      draftKv && draftCaps.kv.includes(draftKv) ? draftKv : null
                    }
                    onValueChange={(v) => {
                      if (v) setDraftExtra("kv", v);
                    }}
                  >
                    <SelectTrigger id="draft-kv" className="w-full">
                      <SelectValue placeholder="Select a KV format" />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        <SelectLabel>KV formats</SelectLabel>
                        {draftCaps.kv.map((k) => (
                          <SelectItem key={k} value={k}>
                            {k}
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>
              )}

              {/* Optional parameters: borderless accordion */}
              <Accordion
                value={optionalOpen ? ["optional"] : []}
                onValueChange={(value) =>
                  setOptionalOpen(value.includes("optional"))
                }
              >
                <AccordionItem value="optional" className="not-last:border-b-0">
                  <AccordionTrigger className="px-0 py-2 text-sm font-medium hover:no-underline">
                    Optional parameters
                  </AccordionTrigger>
                  <AccordionContent className="px-0 pb-0">
                    <div className="flex flex-col gap-4 pt-2">
                      <Field label="Alias" id="draft-alias">
                        <Input
                          id="draft-alias"
                          value={draft.alias}
                          onChange={(e) => patchDraft({ alias: e.target.value })}
                          placeholder="alias"
                        />
                      </Field>
                      <Field label="Port" id="draft-port">
                        <Input
                          id="draft-port"
                          type="number"
                          value={draft.port || ""}
                          onChange={(e) =>
                            patchDraft({
                              port: e.target.value === "" ? 0 : Number(e.target.value),
                            })
                          }
                          placeholder="8080"
                        />
                      </Field>
                      <Field label="Max context" id="draft-max-context">
                        <Input
                          id="draft-max-context"
                          type="number"
                          value={draft.max_context || ""}
                          onChange={(e) =>
                            patchDraft({
                              max_context:
                                e.target.value === "" ? 0 : Number(e.target.value),
                            })
                          }
                          placeholder="1048576"
                        />
                      </Field>
                      {(!draftCaps || draftCaps.max_running) && (
                        <Field label="Parallel" id="draft-max-running">
                          <Input
                            id="draft-max-running"
                            type="number"
                            value={draft.max_running || ""}
                            onChange={(e) =>
                              patchDraft({
                                max_running:
                                  e.target.value === "" ? 0 : Number(e.target.value),
                              })
                            }
                            placeholder="1"
                          />
                        </Field>
                      )}

                      {draftCaps &&
                        draftGroups.map((g) => (
                          <div key={g}>
                            <h3 className="mb-2 text-xs font-medium uppercase tracking-wide text-muted-foreground">
                              {g}
                            </h3>
                            <div className="grid gap-3 sm:grid-cols-2">
                              {draftCaps.params
                                .filter((d) => d.group === g && d.key !== "kv")
                                .map((d) => (
                                  <ParamField
                                    key={d.key}
                                    def={d}
                                    value={draft.extra[d.key] ?? d.default}
                                    caps={draftCaps}
                                    onChange={(v) => setDraftExtra(d.key, v)}
                                  />
                                ))}
                            </div>
                          </div>
                        ))}

                    </div>
                  </AccordionContent>
                </AccordionItem>
              </Accordion>
            </div>

            <SheetFooter>
              <div className="flex w-full items-center justify-between">
                {sheetMode === "edit" ? (
                  <AlertDialog open={delOpen} onOpenChange={setDelOpen}>
                    <AlertDialogTrigger
                      render={
                        <Button
                          variant="outline"
                          size="icon"
                          title="Delete config"
                          aria-label="Delete config"
                        />
                      }
                    >
                      <Trash2 data-icon="inline-start" />
                    </AlertDialogTrigger>
                    <AlertDialogContent>
                      <AlertDialogHeader>
                        <AlertDialogTitle>
                          Delete “{editingName}”?
                        </AlertDialogTitle>
                        <AlertDialogDescription>
                          This config will be removed. This cannot be
                          undone.
                        </AlertDialogDescription>
                      </AlertDialogHeader>
                      <AlertDialogFooter>
                        <AlertDialogCancel>Cancel</AlertDialogCancel>
                        <AlertDialogAction
                          variant="destructive"
                          onClick={del}
                        >
                          Delete
                        </AlertDialogAction>
                      </AlertDialogFooter>
                    </AlertDialogContent>
                  </AlertDialog>
                ) : (
                  <span />
                )}
                <div className="flex gap-2">
                  <Button variant="outline" onClick={() => setSheetOpen(false)}>
                    Cancel
                  </Button>
                  <Button onClick={saveDraft} disabled={!canSave}>
                    Save
                  </Button>
                </div>
              </div>
            </SheetFooter>
          </SheetContent>
        </Sheet>

      </SidebarInset>

      <AlertDialog
        open={!!basaltUpdate}
        onOpenChange={(open) => {
          if (!open && updatePhase !== "updating") dismissBasaltUpdate();
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Basalt update available</AlertDialogTitle>
            <AlertDialogDescription>
              {basaltUpdate &&
                `Basalt ${basaltUpdate.tag} is available (installed: ${basaltUpdate.installed}). `}
              Update now? The download, unpacking and file replacement run
              here, then the app restarts. Stop the server first if it is
              running.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {updatePhase === "updating" ? (
            <div className="flex flex-col gap-2 py-2">
              <Progress value={progress?.pct ?? 0}>
                <ProgressLabel className="text-sm">
                  {progress?.text ?? "Updating Basalt…"}
                </ProgressLabel>
                <ProgressValue className="text-sm" />
              </Progress>
            </div>
          ) : updatePhase === "error" ? (
            <p className="text-sm text-destructive">{updateError}</p>
          ) : null}
          <AlertDialogFooter>
            {updatePhase === "updating" ? null : updatePhase === "error" ? (
              <AlertDialogAction onClick={dismissBasaltUpdate}>Close</AlertDialogAction>
            ) : (
              <>
                <AlertDialogCancel onClick={dismissBasaltUpdate}>
                  No
                </AlertDialogCancel>
                <AlertDialogAction
                  onClick={(e) => {
                    // Keep the dialog open: it switches to the
                    // progress view instead of closing.
                    e.preventDefault();
                    void applyBasaltUpdate();
                  }}
                >
                  Yes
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

function ParamField({
  def,
  value,
  caps,
  onChange,
}: {
  def: ParamDef;
  value: unknown;
  caps: Capabilities;
  onChange: (v: unknown) => void;
}) {
  const strValue = typeof value === "string" ? value : "";
  // Docs pattern for switches: horizontal Field, Switch first, label after.
  if (def.kind === "bool") {
    return (
      <FieldShadcn orientation="horizontal">
        <Switch
          id={def.key}
          checked={value === true}
          onCheckedChange={(c) => onChange(c)}
        />
        <FieldLabel htmlFor={def.key}>{def.label}</FieldLabel>
      </FieldShadcn>
    );
  }
  return (
    <Field label={def.label} id={def.key}>
      {def.kind === "int" || def.kind === "float" ? (
        <Input
          id={def.key}
          type="number"
          step={def.kind === "float" ? "any" : "1"}
          value={typeof value === "number" && value !== 0 ? value : ""}
          onChange={(e) => {
            if (e.target.value === "") {
              onChange(0);
              return;
            }
            const n =
              def.kind === "int"
                ? parseInt(e.target.value, 10)
                : parseFloat(e.target.value);
            if (!Number.isNaN(n)) onChange(n);
          }}
        />
      ) : def.kind === "kv" ? (
        <>
          <Select
            items={caps.kv.map((k) => ({ label: k, value: k }))}
            // A preset saved for another arch may carry a KV format this
            // pack does not take; fall back to the pack's default instead
            // of rendering a Select with no matching option.
            value={caps.kv.includes(strValue) ? strValue : (caps.kv[0] ?? "fp16")}
            onValueChange={(v) => {
              if (v) onChange(v);
            }}
          >
            <SelectTrigger id={def.key} className="w-full">
              <SelectValue placeholder="Select KV format" />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                <SelectLabel>KV formats</SelectLabel>
                {caps.kv.map((k) => (
                  <SelectItem key={k} value={k}>
                    {k}
                  </SelectItem>
                ))}
              </SelectGroup>
            </SelectContent>
          </Select>
          {caps.kv.length <= 1 && (
            <FieldDescription>
              {caps.pack?.arch
                ? `This architecture only takes ${caps.kv[0] ?? "fp16"}.`
                : "This pack does not declare an architecture. Only the safe fp16 format is offered."}
            </FieldDescription>
          )}
        </>
      ) : def.kind === "effort" ? (
        <Select
          items={[
            { label: "auto", value: "auto" },
            ...(caps.efforts ?? []).map((e) => ({ label: e, value: e })),
          ]}
          value={strValue || "auto"}
          onValueChange={(v) => {
            if (v) onChange(v);
          }}
        >
          <SelectTrigger id={def.key} className="w-full">
            <SelectValue placeholder="Select effort" />
          </SelectTrigger>
          <SelectContent>
            <SelectGroup>
              <SelectLabel>Effort levels</SelectLabel>
              <SelectItem value="auto">auto</SelectItem>
              {(caps.efforts ?? []).map((e) => (
                <SelectItem key={e} value={e}>
                  {e}
                </SelectItem>
              ))}
            </SelectGroup>
          </SelectContent>
        </Select>
      ) : def.kind === "choice" ? (
        <Select
          items={def.choices.map((c) => ({ label: c, value: c }))}
          value={strValue || null}
          onValueChange={(v) => {
            if (v) onChange(v);
          }}
        >
          <SelectTrigger id={def.key} className="w-full">
            <SelectValue placeholder={`Select ${def.label.toLowerCase()}`} />
          </SelectTrigger>
          <SelectContent>
            <SelectGroup>
              <SelectLabel>{def.label}</SelectLabel>
              {def.choices.map((c) => (
                <SelectItem key={c} value={c}>
                  {c}
                </SelectItem>
              ))}
            </SelectGroup>
          </SelectContent>
        </Select>
      ) : (
        <Input id={def.key} value={strValue} onChange={(e) => onChange(e.target.value)} />
      )}
    </Field>
  );
}
