"use client";

import type { ReactNode } from "react";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { CircularProgress } from "@/components/ui/circular-progress";
import {
  Progress,
  ProgressLabel,
  ProgressValue,
} from "@/components/ui/progress";

export function ProgressDialog({
  open,
  onOpenChange,
  title,
  description,
  showProgress = false,
  variant = "bar",
  value = 0,
  label,
  progressAriaLabel,
  error,
  actions,
}: {
  open: boolean;
  onOpenChange?: (open: boolean) => void;
  title: string;
  description?: ReactNode;
  showProgress?: boolean;
  variant?: "circular" | "bar";
  value?: number;
  label?: string;
  progressAriaLabel?: string;
  error?: string | null;
  actions?: ReactNode;
}) {
  return (
    <AlertDialog open={open} onOpenChange={onOpenChange}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{title}</AlertDialogTitle>
          {description ? (
            <AlertDialogDescription>{description}</AlertDialogDescription>
          ) : null}
        </AlertDialogHeader>
        {showProgress && variant === "circular" ? (
          <div className="flex flex-col items-center gap-3 py-2">
            <CircularProgress value={value} label={progressAriaLabel} />
            {label ? (
              <p className="text-sm text-muted-foreground" aria-live="polite">
                {label}
              </p>
            ) : null}
          </div>
        ) : null}
        {showProgress && variant === "bar" ? (
          <div className="flex flex-col gap-2 py-2">
            <Progress value={value}>
              <ProgressLabel className="text-sm">
                {label ?? "Working…"}
              </ProgressLabel>
              <ProgressValue className="text-sm" />
            </Progress>
          </div>
        ) : null}
        {error ? (
          <p className="text-sm text-destructive" role="alert">
            {error}
          </p>
        ) : null}
        {actions ? <AlertDialogFooter>{actions}</AlertDialogFooter> : null}
      </AlertDialogContent>
    </AlertDialog>
  );
}
