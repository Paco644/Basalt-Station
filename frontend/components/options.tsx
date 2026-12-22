"use client";

import { zodResolver } from "@hookform/resolvers/zod";
import { invoke } from "@/lib/tauri";
import { useEffect, useState } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { useTheme } from "next-themes";
import * as z from "zod";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Slider } from "@/components/ui/slider";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";

export interface AppSettings {
  hf_token: string | null;
  hf_token_set: boolean;
  browser_mode: "all" | "official" | "recommended";
  browser_sort: "downloads" | "likes" | "release" | "relevance";
  ui_scale: number;
  check_for_updates_on_startup: boolean;
  auto_update_models_on_startup: boolean;
}

export const DEFAULT_SETTINGS: AppSettings = {
  hf_token: null,
  hf_token_set: false,
  browser_mode: "all",
  browser_sort: "relevance",
  ui_scale: 1.0,
  check_for_updates_on_startup: true,
  auto_update_models_on_startup: true,
};

const formSchema = z.object({
  hf_token: z
    .string()
    .nullable()
    .refine(
      (v) => !v || /^hf_[A-Za-z0-9]{20,}$/.test(v.trim()),
      "Tokens look like hf_ followed by at least 20 characters.",
    ),
  hf_token_set: z.boolean(),
  browser_mode: z.enum(["all", "official", "recommended"]),
  browser_sort: z.enum(["downloads", "likes", "release", "relevance"]),
  ui_scale: z.number().min(0.8, "The minimum UI scale is 80%.").max(1.6, "The maximum UI scale is 160%."),
  check_for_updates_on_startup: z.boolean(),
  auto_update_models_on_startup: z.boolean(),
});

type FormValues = z.infer<typeof formSchema>;

export default function Options({
  initial,
  onSaved,
  onDirtyChange,
  onScaleChange,
  onSavingChange,
}: {
  initial: AppSettings;
  onSaved: (settings: AppSettings) => void;
  onDirtyChange: (dirty: boolean) => void;
  onScaleChange: (scale: number) => void;
  onSavingChange: (saving: boolean) => void;
}) {
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [themeMounted, setThemeMounted] = useState(false);
  const { theme, setTheme } = useTheme();
  const form = useForm<FormValues>({
    resolver: zodResolver(formSchema),
    mode: "onChange",
    defaultValues: initial,
  });

  useEffect(() => {
    form.reset(initial);
  }, [initial, form]);

  useEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setThemeMounted(true);
  }, []);

  useEffect(() => {
    onDirtyChange(form.formState.isDirty);
  }, [form.formState.isDirty, onDirtyChange]);

  const uiScale = useWatch({ control: form.control, name: "ui_scale" });
  const tokenSet = useWatch({ control: form.control, name: "hf_token_set" });
  useEffect(() => {
    onScaleChange(uiScale);
  }, [uiScale, onScaleChange]);

  useEffect(() => {
    onSavingChange(saving);
  }, [saving, onSavingChange]);

  async function onSubmit(values: FormValues) {
    const rawToken = values.hf_token;
    const trimmedToken = rawToken?.trim();
    const nextTokenSet = trimmedToken
      ? true
      : rawToken === ""
        ? false
        : values.hf_token_set;
    const settings: AppSettings = {
      ...values,
      hf_token: rawToken ?? null,
      hf_token_set: nextTokenSet,
    };
    setSaving(true);
    setSaveError(null);
    try {
      await invoke("save_app_settings", { settings });
      onSaved({ ...settings, hf_token: null, hf_token_set: nextTokenSet });
    } catch (error) {
      setSaveError(String(error));
    } finally {
      setSaving(false);
    }
  }

  return (
    <ScrollArea className="min-h-0 flex-1">
      <form id="options-form" onSubmit={form.handleSubmit(onSubmit)}>
        <main
          className={cn(
            "mx-auto flex w-full max-w-3xl flex-col gap-6 p-4 sm:p-6",
            form.formState.isDirty && "pb-24",
          )}
        >
          <div className="flex flex-col gap-2">
            <h1 className="text-2xl font-semibold tracking-tight">Options</h1>
            <p className="max-w-prose text-sm text-muted-foreground">
              Manage model discovery, updates, and appearance.
            </p>
          </div>
          {saveError && (
            <p className="text-sm text-destructive" role="alert">
              {saveError}
            </p>
          )}
          <Card>
            <CardHeader>
              <CardTitle>Hugging Face</CardTitle>
              <CardDescription>Add a token for higher rate limits and access to gated models.</CardDescription>
            </CardHeader>
            <CardContent>
              <FieldGroup>
                <Controller
                  name="hf_token"
                  control={form.control}
                  render={({ field, fieldState }) => (
                    <Field data-invalid={fieldState.invalid}>
                      <FieldLabel htmlFor="options-hf-token">Access token</FieldLabel>
                      <FieldDescription>
                        Leave the field unchanged to keep the saved token. Use Clear saved token to remove it.
                      </FieldDescription>
                      <Input
                        {...field}
                        id="options-hf-token"
                        type="password"
                        autoComplete="off"
                        spellCheck={false}
                        value={field.value ?? ""}
                        placeholder="hf_..."
                        aria-invalid={fieldState.invalid}
                      />
                      {fieldState.invalid && <FieldError errors={[fieldState.error]} />}
                      {tokenSet && (
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          onClick={() => field.onChange("")}
                        >
                          Clear saved token
                        </Button>
                      )}
                    </Field>
                  )}
                />
              </FieldGroup>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Model browser</CardTitle>
              <CardDescription>Choose the defaults for the model browser.</CardDescription>
            </CardHeader>
            <CardContent>
              <FieldGroup className="grid gap-4 sm:grid-cols-2">
                  <Controller
                    name="browser_mode"
                    control={form.control}
                    render={({ field, fieldState }) => (
                      <Field data-invalid={fieldState.invalid}>
                        <FieldLabel htmlFor="options-browser-mode">Default filter</FieldLabel>
                        <Select items={[{ label: "All", value: "all" }, { label: "Official only", value: "official" }, { label: "Recommended", value: "recommended" }]} value={field.value} onValueChange={field.onChange}>
                          <SelectTrigger id="options-browser-mode" className="w-full" aria-invalid={fieldState.invalid}>
                            <SelectValue placeholder="All models" />
                          </SelectTrigger>
                          <SelectContent>
                            <SelectGroup>
                              <SelectLabel>Filter</SelectLabel>
                              <SelectItem value="all">All</SelectItem>
                              <SelectItem value="official">Official only</SelectItem>
                              <SelectItem value="recommended">Recommended</SelectItem>
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                        {fieldState.invalid && <FieldError errors={[fieldState.error]} />}
                      </Field>
                    )}
                  />
                  <Controller
                    name="browser_sort"
                    control={form.control}
                    render={({ field, fieldState }) => (
                      <Field data-invalid={fieldState.invalid}>
                        <FieldLabel htmlFor="options-browser-sort">Default sort</FieldLabel>
                        <Select items={[{ label: "Relevance", value: "relevance" }, { label: "Downloads", value: "downloads" }, { label: "Likes", value: "likes" }, { label: "Release", value: "release" }]} value={field.value} onValueChange={field.onChange}>
                          <SelectTrigger id="options-browser-sort" className="w-full" aria-invalid={fieldState.invalid}>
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
                        {fieldState.invalid && <FieldError errors={[fieldState.error]} />}
                      </Field>
                    )}
                  />
              </FieldGroup>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Updates</CardTitle>
              <CardDescription>Check for Basalt Studio and model updates when the application starts.</CardDescription>
            </CardHeader>
            <CardContent>
              <FieldGroup>
                <Controller
                  name="check_for_updates_on_startup"
                  control={form.control}
                  render={({ field }) => (
                    <Field orientation="horizontal">
                      <Switch
                        id="options-check-updates"
                        checked={field.value}
                        onCheckedChange={field.onChange}
                      />
                      <FieldLabel htmlFor="options-check-updates">
                        Check for updates on Startup
                      </FieldLabel>
                    </Field>
                  )}
                />
                <Controller
                  name="auto_update_models_on_startup"
                  control={form.control}
                  render={({ field }) => (
                    <Field orientation="horizontal">
                      <Switch
                        id="options-auto-update-models"
                        checked={field.value}
                        onCheckedChange={field.onChange}
                      />
                      <FieldLabel htmlFor="options-auto-update-models">
                        Automatically update models on Startup
                      </FieldLabel>
                    </Field>
                  )}
                />
              </FieldGroup>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>Appearance</CardTitle>
              <CardDescription>UI size changes take effect as you adjust the slider.</CardDescription>
            </CardHeader>
            <CardContent>
              <FieldGroup>
                <Field>
                  <FieldLabel htmlFor="options-theme">Theme</FieldLabel>
                  <Select
                    items={[
                      { label: "Dark", value: "dark" },
                      { label: "Light", value: "light" },
                    ]}
                    value={themeMounted && theme === "light" ? "light" : "dark"}
                    onValueChange={(value) => {
                      if (value) setTheme(value);
                    }}
                  >
                    <SelectTrigger id="options-theme" className="w-full">
                      <SelectValue placeholder="Dark" />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectGroup>
                        <SelectLabel>Theme</SelectLabel>
                        <SelectItem value="dark">Dark</SelectItem>
                        <SelectItem value="light">Light</SelectItem>
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </Field>
                <Controller
                  name="ui_scale"
                  control={form.control}
                  render={({ field, fieldState }) => (
                    <Field data-invalid={fieldState.invalid}>
                      <FieldLabel htmlFor="options-ui-scale">
                        UI scale: {Math.round(field.value * 100)}%
                      </FieldLabel>
                      <Slider
                        id="options-ui-scale"
                        min={0.8}
                        max={1.6}
                        step={0.05}
                        value={[field.value]}
                        onValueChange={(v) => field.onChange(Array.isArray(v) ? v[0] : v)}
                        aria-invalid={fieldState.invalid}
                      />
                      {fieldState.invalid && <FieldError errors={[fieldState.error]} />}
                    </Field>
                  )}
                />
              </FieldGroup>
            </CardContent>
          </Card>
        </main>
      </form>
    </ScrollArea>
  );
}
