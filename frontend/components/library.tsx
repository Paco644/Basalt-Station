"use client";

import { invoke, isTauri } from "@/lib/tauri";
import { Download, FolderOpen, Heart, RefreshCw, Trash2 } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import Markdown from "@/components/markdown";
import { AuthorAvatar } from "@/components/model-browser";
import type { Pack } from "@/lib/config-types";
import { formatBytes, formatCount } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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
  ContextMenu,
  ContextMenuContent,
  ContextMenuGroup,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import {
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemGroup,
  ItemMedia,
  ItemTitle,
} from "@/components/ui/item";
import {
  ResizableHandle,
  ResizablePanel,
  ResizablePanelGroup,
} from "@/components/ui/resizable";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Skeleton } from "@/components/ui/skeleton";
import { Spinner } from "@/components/ui/spinner";

export interface LibraryModel {
  file: string;
  arch: string | null;
  vision: boolean;
  size_bytes: number;
  modified_unix: number;
  repo: string | null;
  author: string | null;
  name: string | null;
  downloads: number;
  likes: number;
  last_modified: string | null;
  description: string;
  hf_size: number | null;
  update_available: boolean;
  compatible: boolean;
  compatibility_reason: string | null;
}

function dateOf(unix: number): string {
  return unix ? new Date(unix * 1000).toLocaleDateString() : "";
}

// Module-level cache: the backend DB cache already makes a scan cheap,
// but re-invoking on every view switch still re-scans the pack metas.
// Serve the last result for 5 minutes unless the user hits Refresh.
let cachedModels: LibraryModel[] | null = null;
let cachedAt = 0;

export function clearLibraryCache() {
  cachedModels = null;
  cachedAt = 0;
}

export function primeLibraryCache(models: LibraryModel[]) {
  cachedModels = models;
  cachedAt = Date.now();
}

export default function Library({
  onPacksChanged,
}: {
  onPacksChanged: (packs: Pack[]) => void;
}) {
  const [models, setModels] = useState<LibraryModel[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);
  const [busyFile, setBusyFile] = useState<string | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<LibraryModel | null>(null);
  const [deleting, setDeleting] = useState(false);

  const load = useCallback(async (force = false) => {
    if (!isTauri()) return;
    if (!force && cachedModels && Date.now() - cachedAt < 5 * 60 * 1000) {
      setModels(cachedModels);
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const fresh = await invoke<LibraryModel[]>("library_scan");
      cachedModels = fresh;
      cachedAt = Date.now();
      setModels(fresh);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    load();
  }, [load]);

  const selected = models.find((m) => m.file === selectedFile) ?? models[0];

  const update = async (m: LibraryModel) => {
    if (!m.repo) return;
    setBusyFile(m.file);
    try {
      await invoke("start_download", { repo: m.repo, file: m.file });
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyFile(null);
    }
  };

  const openModelsFolder = async () => {
    setError(null);
    try {
      await invoke("open_models_folder");
    } catch (e) {
      setError(String(e));
    }
  };

  const deleteModel = async () => {
    if (!deleteTarget) return;
    setDeleting(true);
    setError(null);
    try {
      await invoke("delete_pack", { file: deleteTarget.file });
      clearLibraryCache();
      setDeleteTarget(null);
      setSelectedFile(null);
      const packs = await invoke<Pack[]>("scan_models", { force: true });
      onPacksChanged(packs);
      await load(true);
    } catch (e) {
      setError(String(e));
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <ResizablePanelGroup orientation="horizontal" className="min-h-0 flex-1">
        <ResizablePanel defaultSize={520} minSize={260} maxSize={520} className="flex min-w-0 flex-col overflow-hidden">
          <div className="flex min-h-0 flex-1 flex-col">
            <div className="flex items-center justify-between p-3">
              <h2 className="text-sm font-medium">Installed models</h2>
              <div className="flex items-center gap-1">
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => void openModelsFolder()}
                  aria-label="Open models folder"
                  title="Open models folder"
                >
                  <FolderOpen data-icon="inline-start" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => {
                    clearLibraryCache();
                    void load(true);
                  }}
                  disabled={loading}
                  aria-label="Refresh library"
                  title="Refresh library"
                >
                  <RefreshCw className={cn(loading && "animate-spin")} data-icon="inline-start" />
                </Button>
              </div>
            </div>
            <ScrollArea className="min-h-0 flex-1">
              {loading ? (
                <div className="flex flex-col gap-2 py-2 pl-2 pr-4">
                  {Array.from({ length: 6 }).map((_, i) => (
                    <div key={i} className="flex items-center gap-3 rounded-md px-2 py-2">
                      <Skeleton className="size-9 rounded-md" />
                      <div className="flex-1">
                        <Skeleton className="h-4 w-3/4" />
                        <Skeleton className="mt-2 h-3 w-1/2" />
                      </div>
                    </div>
                  ))}
                </div>
              ) : error ? (
                <p className="p-4 text-sm text-destructive">{error}</p>
              ) : models.length === 0 ? (
                <Empty className="p-4">
                  <EmptyHeader>
                    <EmptyMedia variant="icon"><Download /></EmptyMedia>
                    <EmptyTitle>No models installed</EmptyTitle>
                    <EmptyDescription>
                      Download a model from the Model browser first.
                    </EmptyDescription>
                  </EmptyHeader>
                </Empty>
              ) : (
                <ItemGroup className="gap-1 py-2 pl-2 pr-4">
                  {models.map((m) => (
                    <ContextMenu key={m.file}>
                      <ContextMenuTrigger className="block">
                        <Item
                          size="sm"
                          render={<div />}
                          role="button"
                          tabIndex={0}
                          aria-pressed={selected?.file === m.file}
                          onClick={() => setSelectedFile(m.file)}
                          onKeyDown={(event) => {
                            if (event.key === "Enter" || event.key === " ") {
                              event.preventDefault();
                              setSelectedFile(m.file);
                            }
                          }}
                          className={cn(
                            "cursor-pointer hover:bg-accent",
                            selected?.file === m.file && "bg-accent",
                          )}
                        >
                          <ItemMedia>
                            <AuthorAvatar author={m.author ?? ""} />
                          </ItemMedia>
                          <ItemContent>
                            <ItemTitle>{m.name ?? m.file}</ItemTitle>
                            <ItemDescription>
                              {m.file} · {formatBytes(m.size_bytes)}
                            </ItemDescription>
                          </ItemContent>
                          {(m.update_available && m.repo) && (
                            <ItemActions className="shrink-0">
                              {m.update_available && m.repo && (
                                <Button
                                  size="icon-sm"
                                  variant="default"
                                  disabled={busyFile !== null || deleting}
                                  aria-label={`Download update for ${m.name ?? m.file}`}
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    void update(m);
                                  }}
                                >
                                  {busyFile === m.file ? <Spinner /> : <Download />}
                                </Button>
                              )}
                            </ItemActions>
                          )}
                        </Item>
                      </ContextMenuTrigger>
                      <ContextMenuContent>
                        <ContextMenuGroup>
                          <ContextMenuLabel>Model actions</ContextMenuLabel>
                          <ContextMenuSeparator />
                          <ContextMenuItem
                            variant="destructive"
                            disabled={busyFile !== null || deleting}
                            onClick={() => setDeleteTarget(m)}
                          >
                            <Trash2 /> Delete
                          </ContextMenuItem>
                        </ContextMenuGroup>
                      </ContextMenuContent>
                    </ContextMenu>
                  ))}
                </ItemGroup>
              )}
            </ScrollArea>
          </div>
        </ResizablePanel>
        <ResizableHandle withHandle />
        <ResizablePanel minSize={320} className="min-w-0 overflow-hidden">
          <div className="flex min-h-0 flex-1 flex-col">
            <ScrollArea className="min-h-0 flex-1">
              {loading && !selected ? (
                <div className="mx-auto flex max-w-3xl flex-col gap-4 p-4">
                  <Skeleton className="h-48 w-full rounded-lg" />
                  <Skeleton className="h-7 w-1/2" />
                  <Skeleton className="h-4 w-1/3" />
                  <Skeleton className="h-4 w-full" />
                  <Skeleton className="h-4 w-full" />
                  <Skeleton className="h-4 w-2/3" />
                </div>
              ) : !selected ? (
                <Empty className="py-16">
                  <EmptyHeader>
                    <EmptyMedia variant="icon"><Download /></EmptyMedia>
                    <EmptyTitle>Select a model</EmptyTitle>
                    <EmptyDescription>
                      Pick an installed model to read its Hugging Face description
                      and check for updates.
                    </EmptyDescription>
                  </EmptyHeader>
                </Empty>
              ) : (
                <div className="mx-auto flex max-w-3xl flex-col gap-4 p-4">
                  <div className="flex items-start gap-3">
                    <AuthorAvatar author={selected.author ?? ""} />
                    <div className="flex min-w-0 flex-col gap-1">
                      <h2 className="text-xl font-semibold leading-tight">{selected.name ?? selected.file}</h2>
                      <p className="break-all font-mono text-xs text-muted-foreground">{selected.file}</p>
                      <div className="mt-1 flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-muted-foreground">
                        {selected.arch && <Badge variant="outline">{selected.arch}</Badge>}
                        {!selected.compatible && (
                          <Badge variant="destructive" title={selected.compatibility_reason ?? undefined}>
                            Incompatible engine
                          </Badge>
                        )}
                        {selected.vision && <Badge variant="outline">Vision</Badge>}
                        <span>{formatBytes(selected.size_bytes)} · installed {dateOf(selected.modified_unix)}</span>
                        {selected.repo ? (
                          <>
                            <span className="inline-flex items-center gap-1.5">
                              <Download className="size-4 text-muted-foreground" /> {formatCount(selected.downloads)} downloads
                            </span>
                            <span className="inline-flex items-center gap-1.5">
                              <Heart className="size-4 fill-destructive/20 text-destructive" /> {formatCount(selected.likes)} likes
                            </span>
                            {selected.last_modified && (
                              <span>Hugging Face updated {new Date(selected.last_modified).toLocaleDateString()}</span>
                            )}
                          </>
                        ) : (
                          <span>No Hugging Face repository matches this model.</span>
                        )}
                      </div>
                    </div>
                  </div>

                  {!selected.compatible && selected.compatibility_reason && (
                    <p className="text-sm text-destructive" role="alert">
                      {selected.compatibility_reason}
                    </p>
                  )}

                  {selected.description ? (
                    <Markdown source={selected.description} repo={selected.repo} />
                  ) : (
                    <p className="text-sm text-muted-foreground">
                      {selected.repo
                        ? "This repository has no README description."
                        : "No Hugging Face repository matches this model, so there is no description to show."}
                    </p>
                  )}
                </div>
              )}
            </ScrollArea>
          </div>
        </ResizablePanel>
      </ResizablePanelGroup>

      <AlertDialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete &quot;{deleteTarget?.file}&quot;?</AlertDialogTitle>
            <AlertDialogDescription>
              This removes the model files from your library. Saved configurations are not changed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive" disabled={deleting} onClick={() => void deleteModel()}>
              {deleting ? <Spinner data-icon="inline-start" /> : null}
              Delete
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
