"use client";

import { MoreHorizontal, Pencil, Plus, Trash2 } from "lucide-react";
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
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import type { Preset } from "@/lib/config-types";

export default function Configs({
  presets,
  activeName,
  onNew,
  onEdit,
  onDelete,
}: {
  presets: Preset[];
  activeName?: string;
  onNew: () => void;
  onEdit: (preset: Preset) => void;
  onDelete: (name: string) => void;
}) {
  return (
    <ScrollArea className="min-h-0 flex-1">
      <main className="mx-auto flex w-full max-w-5xl flex-col gap-6 p-4 sm:p-6">
        <div className="flex flex-col gap-2">
          <h1 className="text-2xl font-semibold tracking-tight">Configs</h1>
          <p className="max-w-prose text-sm text-muted-foreground">
            Save model and engine settings, then serve them from the Serve page.
          </p>
        </div>

        {presets.length === 0 ? (
          <Empty className="flex-none border py-12">
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <Plus />
              </EmptyMedia>
              <EmptyTitle>No configurations yet</EmptyTitle>
              <EmptyDescription>
                Create a configuration to save a model and its engine settings.
              </EmptyDescription>
            </EmptyHeader>
            <EmptyContent>
              <Button onClick={onNew}>
                <Plus data-icon="inline-start" /> New config
              </Button>
            </EmptyContent>
          </Empty>
        ) : (
          <Card>
            <CardHeader>
              <CardTitle>Saved configurations</CardTitle>
              <CardDescription>
                Use the row actions to edit or delete a configuration.
              </CardDescription>
              <CardAction>
                <Button
                  variant="default"
                  size="icon"
                  className="text-primary-foreground"
                  aria-label="New config"
                  title="New config"
                  onClick={onNew}
                >
                  <Plus />
                </Button>
              </CardAction>
            </CardHeader>
            <CardContent>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Config</TableHead>
                    <TableHead>Model</TableHead>
                    <TableHead>Port</TableHead>
                    <TableHead>Max context</TableHead>
                    <TableHead className="w-24 text-right">Actions</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {presets.map((preset) => (
                    <TableRow
                      key={preset.name}
                      data-state={activeName === preset.name ? "selected" : undefined}
                    >
                      <TableCell className="font-medium">{preset.name}</TableCell>
                      <TableCell className="max-w-64 truncate" title={preset.model}>
                        {preset.model}
                      </TableCell>
                      <TableCell>{preset.port || 8080}</TableCell>
                      <TableCell>{preset.max_context.toLocaleString()}</TableCell>
                      <TableCell className="text-right">
                        <DropdownMenu>
                          <DropdownMenuTrigger
                            render={
                              <Button
                                variant="ghost"
                                size="icon"
                                className="text-white"
                                aria-label={`Actions for ${preset.name}`}
                              >
                                <MoreHorizontal />
                              </Button>
                            }
                          />
                          <DropdownMenuContent align="end">
                            <DropdownMenuGroup>
                              <DropdownMenuLabel>Actions</DropdownMenuLabel>
                              <DropdownMenuSeparator />
                              <DropdownMenuItem
                                className="text-white"
                                onClick={() => onEdit(preset)}
                              >
                                <Pencil /> Edit
                              </DropdownMenuItem>
                              <DropdownMenuItem
                                variant="destructive"
                                onClick={() => onDelete(preset.name)}
                              >
                                <Trash2 /> Delete
                              </DropdownMenuItem>
                            </DropdownMenuGroup>
                          </DropdownMenuContent>
                        </DropdownMenu>
                      </TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </CardContent>
          </Card>
        )}
      </main>
    </ScrollArea>
  );
}
