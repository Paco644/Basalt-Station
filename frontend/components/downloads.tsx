"use client";

import { Download, Pause, Play, Store, X } from "lucide-react";
import { formatBytes } from "@/components/model-browser";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardAction,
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
  Progress,
  ProgressLabel,
  ProgressValue,
} from "@/components/ui/progress";
import { ScrollArea } from "@/components/ui/scroll-area";

export interface DownloadInfo {
  id: string;
  repo: string;
  file: string | null;
  downloaded: number;
  total: number;
  status: "downloading" | "converting" | "paused" | "done" | "error" | "cancelled";
  error: string | null;
}

const ACTIVE = new Set(["downloading", "converting", "paused"]);

const STATUS_BADGE: Record<
  DownloadInfo["status"],
  "default" | "secondary" | "destructive" | "outline"
> = {
  downloading: "default",
  converting: "default",
  paused: "secondary",
  done: "secondary",
  error: "destructive",
  cancelled: "outline",
};

function statusLabel(status: DownloadInfo["status"]) {
  switch (status) {
    case "downloading":
      return "Downloading";
    case "converting":
      return "Converting…";
    case "paused":
      return "Paused";
    case "done":
      return "Completed";
    case "error":
      return "Failed";
    case "cancelled":
      return "Cancelled";
  }
}

function DownloadCard({
  download,
  onPause,
  onResume,
  onCancel,
}: {
  download: DownloadInfo;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
}) {
  const active = ACTIVE.has(download.status);
  return (
    <Card size="sm">
      <CardHeader>
        <CardTitle
          className="truncate"
          title={download.file ?? download.repo}
        >
          {download.file ?? `${download.repo} (checkpoint)`}
        </CardTitle>
        <CardDescription className="truncate">
          {download.repo}
        </CardDescription>
        <CardAction className="flex items-center gap-1">
          <Badge variant={STATUS_BADGE[download.status]}>
            {statusLabel(download.status)}
          </Badge>
          {active && download.status !== "paused" && (
            <Button
              variant="ghost"
              size="icon-xs"
              onClick={() => onPause(download.id)}
              aria-label="Pause download"
            >
              <Pause data-icon="inline-start" />
            </Button>
          )}
          {download.status === "paused" && (
            <Button
              variant="ghost"
              size="icon-xs"
              onClick={() => onResume(download.id)}
              aria-label="Resume download"
            >
              <Play data-icon="inline-start" />
            </Button>
          )}
          {active && (
            <Button
              variant="ghost"
              size="icon-xs"
              onClick={() => onCancel(download.id)}
              aria-label="Cancel download"
            >
              <X data-icon="inline-start" />
            </Button>
          )}
        </CardAction>
      </CardHeader>
      <CardContent className="flex flex-col gap-2">
        <Progress
          value={download.total > 0 ? (download.downloaded / download.total) * 100 : null}
        >
          <ProgressLabel className="text-xs">
            {statusLabel(download.status)}
          </ProgressLabel>
          <ProgressValue className="text-xs" />
        </Progress>
        <p className="text-xs text-muted-foreground tabular-nums">
          {formatBytes(download.downloaded)}
          {download.total > 0 && <> / {formatBytes(download.total)}</>}
        </p>
        {download.status === "error" && download.error && (
          <p className="text-xs text-destructive" role="alert">
            {download.error}
          </p>
        )}
      </CardContent>
    </Card>
  );
}

function Section({
  title,
  downloads,
  onPause,
  onResume,
  onCancel,
}: {
  title: string;
  downloads: DownloadInfo[];
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
}) {
  if (downloads.length === 0) return null;
  return (
    <section className="flex flex-col gap-3">
      <h2 className="flex items-center gap-2 text-base font-semibold">
        {title}
        <Badge variant="secondary">{downloads.length}</Badge>
      </h2>
      {downloads.map((d) => (
        <DownloadCard
          key={d.id}
          download={d}
          onPause={onPause}
          onResume={onResume}
          onCancel={onCancel}
        />
      ))}
    </section>
  );
}

export default function Downloads({
  downloads,
  onPause,
  onResume,
  onCancel,
  onBrowseModels,
}: {
  downloads: DownloadInfo[];
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onCancel: (id: string) => void;
  onBrowseModels?: () => void;
}) {
  const pageHeading = (
    <div className="flex flex-col gap-2">
      <h1 className="text-2xl font-semibold tracking-tight">Downloads</h1>
      <p className="max-w-prose text-sm text-muted-foreground">
        Track model downloads and review completed transfers.
      </p>
    </div>
  );

  if (downloads.length === 0) {
    return (
      <ScrollArea className="min-h-0 flex-1">
        <div className="mx-auto flex min-h-full w-full max-w-3xl flex-col gap-6 p-4 sm:p-6">
          {pageHeading}
          <Empty className="flex-none border py-12">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <Download />
              </EmptyMedia>
              <EmptyTitle>No downloads yet</EmptyTitle>
              <EmptyDescription>
                Start a download from the Model Browser or Library. It will
                appear here while it runs and after it finishes.
              </EmptyDescription>
            </EmptyHeader>
            {onBrowseModels && (
              <EmptyContent>
                <Button onClick={onBrowseModels}>
                  <Store data-icon="inline-start" />
                  Browse models
                </Button>
              </EmptyContent>
            )}
          </Empty>
        </div>
      </ScrollArea>
    );
  }

  const active = downloads.filter((d) => ACTIVE.has(d.status));
  const done = downloads.filter((d) => d.status === "done");
  const finished = downloads.filter(
    (d) => !ACTIVE.has(d.status) && d.status !== "done",
  );

  return (
    <ScrollArea className="min-h-0 flex-1">
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-6 p-4 sm:p-6">
        {pageHeading}
        <Section
          title="Active"
          downloads={active}
          onPause={onPause}
          onResume={onResume}
          onCancel={onCancel}
        />
        <Section
          title="Completed"
          downloads={done}
          onPause={onPause}
          onResume={onResume}
          onCancel={onCancel}
        />
        <Section
          title="Failed & cancelled"
          downloads={finished}
          onPause={onPause}
          onResume={onResume}
          onCancel={onCancel}
        />
      </div>
    </ScrollArea>
  );
}
