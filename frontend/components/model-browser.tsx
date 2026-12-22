"use client";

import { invoke } from "@tauri-apps/api/core";
import { Check, Download, Heart, Package, Search, TriangleAlert, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import Markdown from "@/components/markdown";
import { Badge } from "@/components/ui/badge";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/components/ui/input-group";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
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
  Item,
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Skeleton } from "@/components/ui/skeleton";

import { Spinner } from "@/components/ui/spinner";

export interface HfFile {
  name: string;
  size: number;
  is_basalt: boolean;
}

export interface HfModel {
  id: string;
  author: string;
  name: string;
  downloads: number;
  likes: number;
  tags: string[];
  pipeline_tag: string | null;
  library_name: string | null;
  gated: boolean;
  private: boolean;
  last_modified: string | null;
  created_at: string | null;
  basalt_files: string[];
  file_count: number;
  min_basalt_size: number | null;
}

export interface DeviceInfo {
  gpu_name: string | null;
  vram_mb: number | null;
  ram_mb: number | null;
}

export interface SearchPage {
  models: HfModel[];
  next_cursor: string | null;
}

export interface HfDetail {
  model: HfModel;
  files: HfFile[];
  total_size: number;
  description: string;
}

export type FilterMode = "all" | "official" | "recommended";

type ModelSort = "downloads" | "likes" | "release" | "relevance";

let initialSearchCache: { mode: FilterMode; sort: ModelSort; page: SearchPage } | null = null;
let initialDeviceCache: DeviceInfo | null = null;

export function primeDeviceInfo(info: DeviceInfo | null) {
  initialDeviceCache = info;
}

export function primeModelBrowserCache(
  mode: FilterMode,
  sort: ModelSort,
  page: SearchPage,
) {
  initialSearchCache = { mode, sort, page };
}

export { formatBytes, formatCount, fitLevel } from "@/lib/format";
import { fitLevel, formatBytes, formatCount } from "@/lib/format";
import { cn } from "@/lib/utils";

// Two layers: in-memory (instant remounts) + localStorage (instant
// restarts, no backend call at all). The backend DB cache sits behind both.
const avatarCache = new Map<string, string | null>();
const avatarStorageKey = (author: string) => `avatar:${author}`;
export function primeAvatarCache(author: string, src: string | null) {
  avatarCache.set(author, src);
  try {
    localStorage.setItem(avatarStorageKey(author), src ?? "none");
  } catch {
    /* storage unavailable */
  }
}

function readAvatarCache(author: string): string | null | undefined {
  if (avatarCache.has(author)) return avatarCache.get(author) ?? null;
  try {
    const raw = localStorage.getItem(avatarStorageKey(author));
    if (raw === "none") {
      avatarCache.set(author, null);
      return null;
    }
    if (raw) {
      avatarCache.set(author, raw);
      return raw;
    }
  } catch {
    /* storage unavailable */
  }
  return undefined;
}

/** Publisher avatar like LM Studio shows: the author's Hugging Face
 *  profile picture (resolved by the backend), initials as fallback. */
export function AuthorAvatar({ author }: { author: string }) {
  const [src, setSrc] = useState<string | null>(() => readAvatarCache(author) ?? null);
  useEffect(() => {
    if (!author || readAvatarCache(author) !== undefined) return;
    let cancelled = false;
    invoke<string | null>("author_avatar", { author })
      .then((url) => {
        primeAvatarCache(author, url);
        if (!cancelled) setSrc(url);
      })
      .catch(() => {
        primeAvatarCache(author, null);
        if (!cancelled) setSrc(null);
      });
    return () => {
      cancelled = true;
    };
  }, [author]);
  if (src) {
    return (
      // eslint-disable-next-line @next/next/no-img-element
      <img
        src={src}
        alt={author}
        title={author || "unknown author"}
        className="size-12 shrink-0 rounded-md border object-cover"
        onError={() => setSrc(null)}
      />
    );
  }
  const hue = [...author].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const initial = (author || "?").charAt(0).toUpperCase();
  return (
    <span
      className="flex size-12 shrink-0 items-center justify-center rounded-md text-base font-semibold text-white"
      style={{ backgroundColor: `hsl(${hue} 45% 38%)` }}
      title={author || "unknown author"}
    >
      {initial}
    </span>
  );
}

const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function FitIcon({ level, large }: { level: "recommended" | "works" | "too_big" | null; large?: boolean }) {
  const cls = cn(large ? "size-3.5 shrink-0" : "size-2.5 shrink-0");
  if (level === "recommended") {
    return <Check className={cn(cls, "text-success")} aria-label="Fits comfortably" />;
  }
  if (level === "works") {
    return <TriangleAlert className={cn(cls, "text-warning")} aria-label="Fits, but close to the limit" />;
  }
  if (level === "too_big") {
    return <X className={cn(cls, "text-destructive")} strokeWidth={2.5} aria-label="Too big for this machine" />;
  }
  return null;
}

export default function ModelBrowser({
  packs,
  initialMode = "all",
  initialSort = "relevance",
}: {
  packs: { file: string }[];
  initialMode?: FilterMode;
  initialSort?: "downloads" | "likes" | "release" | "relevance";
}) {
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<FilterMode>(initialMode);
  const [sortBy, setSortBy] = useState<"downloads" | "likes" | "release" | "relevance">(initialSort);
  const [device, setDevice] = useState<DeviceInfo | null>(() => initialDeviceCache);
  const [results, setResults] = useState<HfModel[]>([]);
  const [isSearch, setIsSearch] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<HfDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const [filesOpen, setFilesOpen] = useState(false);
  const [busyDownload, setBusyDownload] = useState<string | null>(null);
  const seqRef = useRef(0);

  const load = useCallback(async (q: string, m: FilterMode, sort: "downloads" | "likes" | "release" | "relevance") => {
    if (!isTauri()) return;
    const seq = ++seqRef.current;
    if (
      !q.trim() &&
      initialSearchCache?.mode === m &&
      initialSearchCache.sort === sort
    ) {
      if (seq === seqRef.current) {
        prefetchedRef.current = null;
        setIsSearch(false);
        setResults(
          initialSearchCache.page.models.filter((model) => model.basalt_files.length > 0),
        );
        setNextCursor(initialSearchCache.page.next_cursor);
        setError(null);
        setLoading(false);
      }
      return;
    }
    setLoading(true);
    setError(null);
    try {
      const page = await invoke<SearchPage>("hf_search", {
        query: q,
        mode: m,
        sort,
        cursor: null,
        limit: 30,
      });
      if (seq === seqRef.current) {
        setIsSearch(!!q.trim());
        prefetchedRef.current = null;
        // Belt and braces: only repos shipping a .basalt pack belong here.
        setResults(page.models.filter((m) => m.basalt_files.length > 0));
        setNextCursor(page.next_cursor);
      }
    } catch (e) {
      if (seq === seqRef.current) setError(String(e));
    } finally {
      if (seq === seqRef.current) setLoading(false);
    }
  }, []);

  // Infinite scroll: fetch the next cursor page when the sentinel is seen.
  // Hover prefetch: warm the (backend-cached) detail + avatar while the
  // user is deciding whether to click. Deduplicated per session.
  const hoverPrefetchedRef = useRef(new Set<string>());
  const prefetchDetail = useCallback((m: HfModel) => {
    if (!isTauri() || hoverPrefetchedRef.current.has(m.id)) return;
    hoverPrefetchedRef.current.add(m.id);
    invoke("hf_detail", { id: m.id }).catch(() => {});
    invoke("author_avatar", { author: m.author }).catch(() => {});
  }, []);

  // Optimistic prefetch: fetch the next page when the user gets within
  // 2000 px of the bottom, then append it instantly at 200 px (like
  // Instagram/TikTok feed prefetching).
  const prefetchedRef = useRef<{ cursor: string; page: SearchPage } | null>(null);
  const prefetchPromiseRef = useRef<Promise<SearchPage> | null>(null);
  const fetchPage = useCallback(
    async (cursor: string | null) =>
      invoke<SearchPage>("hf_search", { query, mode, sort: sortBy, cursor, limit: 30 }),
    [query, mode, sortBy],
  );
  const prefetchNext = useCallback(async () => {
    if (!nextCursor || prefetchPromiseRef.current || prefetchedRef.current?.cursor === nextCursor) return;
    const promise = fetchPage(nextCursor).then((page) => {
      prefetchedRef.current = { cursor: nextCursor, page };
      return page;
    });
    prefetchPromiseRef.current = promise;
    try {
      await promise;
    } catch {
      /* next real load will retry */
    } finally {
      if (prefetchPromiseRef.current === promise) prefetchPromiseRef.current = null;
    }
  }, [nextCursor, fetchPage]);

  const loadMore = useCallback(async () => {
    if (!isTauri() || !nextCursor || loadingMore) return;
    const seq = seqRef.current;
    setLoadingMore(true);
    try {
      const buffered = prefetchedRef.current;
      const page =
        buffered?.cursor === nextCursor
          ? buffered.page
          : await (prefetchPromiseRef.current ?? fetchPage(nextCursor));
      // eslint-disable-next-line react-hooks/immutability -- consume prefetch buffer
      prefetchedRef.current = null;
      if (seq === seqRef.current) {
        setResults((prev) => {
          const seen = new Set(prev.map((m) => m.id));
          return [...prev, ...page.models.filter((m) => m.basalt_files.length > 0 && !seen.has(m.id))];
        });
        setNextCursor(page.next_cursor);
      }
    } catch (e) {
      if (seq === seqRef.current) setError(String(e));
    } finally {
      if (seq === seqRef.current) setLoadingMore(false);
    }
  }, [nextCursor, loadingMore, fetchPage]);

  // Infinite scroll via the ScrollArea viewport's own scroll events
  // (IntersectionObserver with root: null is unreliable inside a
  // clipped Radix viewport).
  const listRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const viewport = listRef.current?.querySelector<HTMLElement>(
      '[data-slot="scroll-area-viewport"]',
    );
    if (!viewport) return;
    const onScroll = () => {
      const remaining = viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight;
      if (remaining < 2000) void prefetchNext();
      if (remaining < 200) void loadMore();
    };
    viewport.addEventListener("scroll", onScroll, { passive: true });
    return () => viewport.removeEventListener("scroll", onScroll);
  }, [loadMore, prefetchNext]);

  useEffect(() => {
    const id = setTimeout(() => load(query, mode, sortBy), query.trim() ? 400 : 0);
    return () => clearTimeout(id);
  }, [query, mode, sortBy, load]);

  useEffect(() => {
    if (!isTauri() || initialDeviceCache) return;
    invoke<DeviceInfo>("device_info").then(setDevice).catch(() => {});
  }, []);

  // Fit classification against VRAM + system RAM combined (the engine
  // offloads experts to RAM): "recommended" = comfortable headroom,
  // "works" = fits, but close to the limit.
  const capacityBytes =
    device && device.vram_mb != null && device.ram_mb != null
      ? (device.vram_mb + device.ram_mb) * 1024 * 1024
      : null;
  const fit = (minSize: number | null | undefined) => fitLevel(minSize, capacityBytes);
  const select = useCallback(async (id: string) => {
    if (!isTauri()) return;
    setFilesOpen(false);
    setSelectedId(id);
    setDetail(null);
    setDetailError(null);
    setDetailLoading(true);
    try {
      setDetail(await invoke<HfDetail>("hf_detail", { id }));
    } catch (e) {
      setDetailError(String(e));
    } finally {
      setDetailLoading(false);
    }
  }, []);

  const startDownload = async (repo: string, file: string | null) => {
    if (!isTauri()) return;
    const key = `${repo}:${file ?? "checkpoint"}`;
    setBusyDownload(key);
    try {
      await invoke("start_download", { repo, file });
      setFilesOpen(false);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyDownload(null);
    }
  };

  const onDownloadFile = (repo: string, f: HfFile) => {
    void startDownload(repo, f.name);
  };

  const installed = (file: string) => packs.some((p) => p.file === file);
  return (
    <ResizablePanelGroup orientation="horizontal" className="min-h-0 flex-1">
      {/* Left: search + list (recommended / filtered by default) */}
      <ResizablePanel defaultSize={520} minSize={260} maxSize={520} className="flex min-w-0 flex-col overflow-hidden">
        <div ref={listRef} className="flex min-h-0 flex-1 flex-col">
        <div className="flex items-center gap-2 p-3">
          <div className="min-w-0 flex-1">
            <InputGroup>
              <InputGroupInput
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search Hugging Face…"
                aria-label="Search Hugging Face models"
              />
              <InputGroupAddon align="inline-start">
                <Search />
              </InputGroupAddon>
            </InputGroup>
          </div>
          <Select
            items={[
              { label: "Relevance", value: "relevance" },
              { label: "Downloads", value: "downloads" },
              { label: "Likes", value: "likes" },
              { label: "Release", value: "release" },
            ]}
            value={sortBy}
            onValueChange={(v) =>
              setSortBy(v as "downloads" | "likes" | "release" | "relevance")
            }
          >
            <SelectTrigger className="w-32 shrink-0" aria-label="Sort models">
              <SelectValue placeholder="Relevance" />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                <SelectLabel>Sort by</SelectLabel>
                <SelectItem value="relevance">Relevance</SelectItem>
                <SelectItem value="downloads">Downloads</SelectItem>
                <SelectItem value="likes">Likes</SelectItem>
                <SelectItem value="release">Release</SelectItem>
              </SelectGroup>
            </SelectContent>
          </Select>
        </div>
        <div className="px-3 pb-3">
          <Tabs value={mode} onValueChange={(v) => setMode(v as FilterMode)}>
            <TabsList className="w-full">
              <TabsTrigger value="all" className="flex-1">All</TabsTrigger>
              <TabsTrigger value="official" className="flex-1">Official Only</TabsTrigger>
              <TabsTrigger value="recommended" className="flex-1">Recommended</TabsTrigger>
            </TabsList>
          </Tabs>
        </div>
        <ScrollArea className="min-h-0 flex-1">
          {loading && results.length === 0 ? (
            <div className="flex flex-col gap-2 py-2 pl-2 pr-4">
              {Array.from({ length: 8 }).map((_, i) => (
                <div key={i} className="flex items-center gap-3 rounded-md px-2 py-2">
                  <Skeleton className="size-9 shrink-0 rounded-md" />
                  <div className="min-w-0 flex-1">
                    <Skeleton className="h-4 w-3/4" />
                    <Skeleton className="mt-2 h-3 w-1/2" />
                    <Skeleton className="mt-2 h-3 w-1/3" />
                  </div>
                </div>
              ))}
            </div>
          ) : error ? (
            <p className="p-4 text-sm text-destructive">{error}</p>
          ) : results.length === 0 ? (
            <Empty className="p-4">
              <EmptyHeader>
                <EmptyMedia variant="icon"><Search /></EmptyMedia>
                <EmptyTitle>No models found</EmptyTitle>
                <EmptyDescription>
                  {isSearch
                    ? "Try a different search term or a different filter."
                    : "Nothing matches this filter right now."}
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <ItemGroup className="gap-1 py-2 pl-2 pr-4">
              {results.map((m) => (
                <Item
                  key={m.id}
                  size="sm"
                  render={<button type="button" />}
                  aria-pressed={selectedId === m.id}
                  onClick={() => select(m.id)}
                  onMouseEnter={() => prefetchDetail(m)}
                  className={cn(
                    "cursor-pointer hover:bg-accent",
                    selectedId === m.id && "bg-accent",
                  )}
                >
                  <ItemMedia>
                    <AuthorAvatar author={m.author} />
                  </ItemMedia>
                  <ItemContent>
                    <ItemTitle>
                      {m.name}
                      <FitIcon level={fit(m.min_basalt_size)} />
                    </ItemTitle>
                    <ItemDescription>
                      {m.author}
                      {m.last_modified && (
                        <> · released {new Date(m.last_modified).toLocaleDateString()}</>
                      )}
                    </ItemDescription>
                    <span className="mt-1 flex items-center gap-3 text-xs text-muted-foreground">
                      <span className="inline-flex items-center gap-1">
                        <Download className="size-3 text-muted-foreground" /> {formatCount(m.downloads)}
                      </span>
                      <span className="inline-flex items-center gap-1">
                        <Heart className="size-3 fill-destructive/20 text-destructive" /> {formatCount(m.likes)}
                      </span>
                    </span>
                  </ItemContent>
                </Item>
              ))}
              {nextCursor && (
                <div className="flex items-center justify-center py-3">
                  {loadingMore && <Spinner />}
                </div>
              )}
            </ItemGroup>
          )}
        </ScrollArea>
      </div>
      </ResizablePanel>
      <ResizableHandle withHandle />
      {/* Right: detail (files live in their own drawer) */}
      <ResizablePanel minSize={320} className="min-w-0 overflow-hidden">
        <div className="flex min-h-0 flex-1 flex-col">
        <ScrollArea className="min-h-0 flex-1">
          {filesOpen && detail ? (
            <FilesPanel
              detail={detail}
              installed={installed}
              busyDownload={busyDownload}
              onDownload={onDownloadFile}
              onClose={() => setFilesOpen(false)}
            />
          ) : detailLoading ? (
            <div className="mx-auto flex max-w-3xl flex-col gap-4 p-4">
              <Skeleton className="h-48 w-full rounded-lg" />
              <div className="flex items-start gap-3">
                <Skeleton className="size-9 shrink-0 rounded-md" />
                <div className="flex-1">
                  <Skeleton className="h-7 w-1/2" />
                  <Skeleton className="mt-2 h-4 w-1/3" />
                  <Skeleton className="mt-2 h-4 w-2/5" />
                </div>
              </div>
              <Skeleton className="h-4 w-full" />
              <Skeleton className="h-4 w-full" />
              <Skeleton className="h-4 w-2/3" />
            </div>
          ) : detailError ? (
            <Alert variant="destructive" className="m-4">
              <TriangleAlert />
              <AlertTitle>Could not load model</AlertTitle>
              <AlertDescription>{detailError}</AlertDescription>
              <Button
                variant="outline"
                size="sm"
                disabled={!selectedId}
                onClick={() => selectedId && void select(selectedId)}
              >
                Retry
              </Button>
            </Alert>
          ) : !detail ? (
            <Empty className="py-16">
              <EmptyHeader>
                <EmptyMedia variant="icon"><Search /></EmptyMedia>
                <EmptyTitle>Select a model</EmptyTitle>
                <EmptyDescription>
                  {isSearch
                    ? "Pick a search result to see stats and description."
                    : "Pick a model to see stats and description."}
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <div className="mx-auto flex max-w-3xl flex-col gap-4 p-4">
              <div className="flex items-start gap-3">
                <AuthorAvatar author={detail.model.author} />
                <div className="flex min-w-0 flex-col gap-1">
                  <h2 className="flex items-center gap-2 text-xl font-semibold leading-tight">
                    {detail.model.name}
                    <FitIcon level={fit(detail.files.filter((f) => f.is_basalt).map((f) => f.size).reduce((a, b) => (a === null || b < a ? b : a), null as number | null))} large />
                  </h2>
                  <p className="text-sm text-muted-foreground">
                    by <span className="text-foreground">{detail.model.author || "unknown"}</span>
                    {detail.model.last_modified && (
                      <> · updated {new Date(detail.model.last_modified).toLocaleDateString()}</>
                    )}
                  </p>
                  <div className="mt-1 flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground">
                    <span className="inline-flex items-center gap-1.5">
                      <Download className="size-4 text-muted-foreground" /> {formatCount(detail.model.downloads)} downloads
                    </span>
                    <span className="inline-flex items-center gap-1.5">
                      <Heart className="size-4 fill-destructive/20 text-destructive" /> {formatCount(detail.model.likes)} likes
                    </span>
                    {detail.total_size > 0 && <span>{formatBytes(detail.total_size)} total</span>}
                    {detail.model.gated && <Badge variant="destructive">Gated</Badge>}
                  </div>
                  {detail.model.tags.length > 0 && (
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {detail.model.tags
                        .filter((t) => !t.startsWith("base_model:") && !t.startsWith("region:"))
                        .slice(0, 12)
                        .map((t) => (
                          <Badge key={t} variant="outline" className="font-normal">
                            {t}
                          </Badge>
                        ))}
                    </div>
                  )}
                </div>
                <Button
                  variant="default"
                  className="ml-auto shrink-0"
                  onClick={() => setFilesOpen(true)}
                >
                  <Package data-icon="inline-start" /> Files
                </Button>
              </div>

              {detail.description && (
                <Markdown source={detail.description} repo={detail.model.id} />
              )}
            </div>
          )}
        </ScrollArea>
        </div>
      </ResizablePanel>


    </ResizablePanelGroup>
  );
}

function FilesPanel({
  detail,
  installed,
  busyDownload,
  onDownload,
  onClose,
}: {
  detail: HfDetail;
  installed: (file: string) => boolean;
  busyDownload: string | null;
  onDownload: (repo: string, file: HfFile) => void;
  onClose: () => void;
}) {
  return (
    <div className="mx-auto flex w-full max-w-3xl flex-col gap-4 p-4">
      <Card>
        <CardHeader>
          <CardTitle>Files</CardTitle>
          <CardDescription className="break-all">
            {detail.total_size > 0
              ? `${detail.model.id} · ${formatBytes(detail.total_size)} total`
              : detail.model.id}
          </CardDescription>
          <CardAction>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Close files"
              onClick={onClose}
            >
              <X />
            </Button>
          </CardAction>
        </CardHeader>
        <CardContent>
          {detail.files.length === 0 ? (
            <Empty className="p-4">
              <EmptyHeader>
                <EmptyMedia variant="icon">
                  <Package />
                </EmptyMedia>
                <EmptyTitle>No downloadable files</EmptyTitle>
                <EmptyDescription>
                  No .basalt packs in this repo.
                </EmptyDescription>
              </EmptyHeader>
            </Empty>
          ) : (
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>File</TableHead>
                  <TableHead>Size</TableHead>
                  <TableHead className="text-right">Action</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {detail.files.map((file) => {
                  const key = `${detail.model.id}:${file.name}`;
                  const isInstalled = file.is_basalt && installed(file.name);
                  return (
                    <TableRow key={file.name}>
                      <TableCell
                        className="max-w-64 truncate font-mono text-xs"
                        title={file.name}
                      >
                        {file.name}
                      </TableCell>
                      <TableCell>{formatBytes(file.size)}</TableCell>
                      <TableCell className="text-right">
                        {!file.is_basalt ? (
                          <Badge variant="outline">Not a .basalt pack</Badge>
                        ) : isInstalled ? (
                          <Badge variant="secondary">Installed</Badge>
                        ) : (
                          <Button
                            size="sm"
                            disabled={busyDownload === key}
                            onClick={() => onDownload(detail.model.id, file)}
                          >
                            {busyDownload === key ? (
                              <Spinner data-icon="inline-start" />
                            ) : (
                              <Download data-icon="inline-start" />
                            )}
                            Download
                          </Button>
                        )}
                      </TableCell>
                    </TableRow>
                  );
                })}
              </TableBody>
            </Table>
          )}
        </CardContent>
      </Card>
    </div>
  );
}
