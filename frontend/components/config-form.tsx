"use client";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import {
  Accordion,
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion";
import type { ReactNode } from "react";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Field as FieldShadcn,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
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
import { Switch } from "@/components/ui/switch";
import type {
  Capabilities,
  Pack,
  ParamDef,
  Preset,
} from "@/lib/config-types";
import { cn } from "@/lib/utils";

function ConfigField({
  label,
  id,
  required = false,
  orientation = "vertical",
  children,
}: {
  label: string;
  id: string;
  required?: boolean;
  orientation?: "vertical" | "horizontal";
  children: ReactNode;
}) {
  return (
    <FieldShadcn orientation={orientation}>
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
  onChange: (value: unknown) => void;
}) {
  const strValue = typeof value === "string" ? value : "";
  if (def.kind === "bool") {
    return (
      <FieldShadcn orientation="horizontal">
        <Switch
          id={def.key}
          checked={value === true}
          onCheckedChange={onChange}
        />
        <FieldLabel htmlFor={def.key}>{def.label}</FieldLabel>
      </FieldShadcn>
    );
  }
  return (
    <ConfigField label={def.label} id={def.key}>
      {def.kind === "int" || def.kind === "float" ? (
        <Input
          id={def.key}
          type="number"
          step={def.kind === "float" ? "any" : "1"}
          value={typeof value === "number" && value !== 0 ? value : ""}
          onChange={(event) => {
            if (event.target.value === "") {
              onChange(0);
              return;
            }
            const next =
              def.kind === "int"
                ? parseInt(event.target.value, 10)
                : parseFloat(event.target.value);
            if (!Number.isNaN(next)) onChange(next);
          }}
        />
      ) : def.kind === "kv" ? (
        <>
          <Select
            items={caps.kv.map((kv) => ({ label: kv, value: kv }))}
            value={caps.kv.includes(strValue) ? strValue : (caps.kv[0] ?? "fp16")}
            onValueChange={(next) => {
              if (next) onChange(next);
            }}
          >
            <SelectTrigger id={def.key} className="w-full">
              <SelectValue placeholder="Select KV format" />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                <SelectLabel>KV formats</SelectLabel>
                {caps.kv.map((kv) => (
                  <SelectItem key={kv} value={kv}>
                    {kv}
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
            ...(caps.efforts ?? []).map((effort) => ({ label: effort, value: effort })),
          ]}
          value={strValue || "auto"}
          onValueChange={(next) => {
            if (next) onChange(next);
          }}
        >
          <SelectTrigger id={def.key} className="w-full">
            <SelectValue placeholder="Select effort" />
          </SelectTrigger>
          <SelectContent>
            <SelectGroup>
              <SelectLabel>Effort levels</SelectLabel>
              <SelectItem value="auto">auto</SelectItem>
              {(caps.efforts ?? []).map((effort) => (
                <SelectItem key={effort} value={effort}>
                  {effort}
                </SelectItem>
              ))}
            </SelectGroup>
          </SelectContent>
        </Select>
      ) : def.kind === "choice" ? (
        <Select
          items={def.choices.map((choice) => ({ label: choice, value: choice }))}
          value={strValue || null}
          onValueChange={(next) => {
            if (next) onChange(next);
          }}
        >
          <SelectTrigger id={def.key} className="w-full">
            <SelectValue placeholder={`Select ${def.label.toLowerCase()}`} />
          </SelectTrigger>
          <SelectContent>
            <SelectGroup>
              <SelectLabel>{def.label}</SelectLabel>
              {def.choices.map((choice) => (
                <SelectItem key={choice} value={choice}>
                  {choice}
                </SelectItem>
              ))}
            </SelectGroup>
          </SelectContent>
        </Select>
      ) : (
        <Input
          id={def.key}
          value={strValue}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </ConfigField>
  );
}

export default function ConfigForm({
  mode,
  draft,
  packs,
  draftCaps,
  optionalOpen,
  modelsDir,
  onDraftChange,
  onOptionalOpenChange,
  onModelChange,
  onScanModels,
  onSave,
  saveCardVisible,
}: {
  mode: "new" | "edit";
  draft: Preset;
  packs: Pack[];
  draftCaps: Capabilities | null;
  optionalOpen: boolean;
  modelsDir: string;
  onDraftChange: (partial: Partial<Preset>) => void;
  onOptionalOpenChange: (open: boolean) => void;
  onModelChange: (model: string, pack?: Pack | null) => void;
  onScanModels: () => void;
  onSave: () => void;
  saveCardVisible: boolean;
}) {
  const draftGroups = [
    ...new Set(
      (draftCaps?.params ?? [])
        .filter((param) => param.key !== "kv")
        .map((param) => param.group),
    ),
  ];
  const draftKv =
    typeof draft.extra["kv"] === "string" ? draft.extra["kv"] : null;

  return (
    <ScrollArea className="min-h-0 flex-1">
      <form
        id="config-form"
        onSubmit={(event) => {
          event.preventDefault();
          onSave();
        }}
      >
        <main
          className={cn(
            "mx-auto flex w-full max-w-3xl flex-col gap-6 p-4 sm:p-6",
            saveCardVisible && "pb-24",
          )}
        >
          <div className="flex flex-col gap-2">
            <h1 className="text-2xl font-semibold tracking-tight">
              {mode === "new" ? "New config" : "Edit config"}
            </h1>
            <p className="max-w-prose text-sm text-muted-foreground">
              Save a model and its engine settings as a reusable configuration.
            </p>
          </div>

          {draftCaps && !draftCaps.supported && (
            <Alert variant="destructive">
              <AlertTitle>Engine compatibility</AlertTitle>
              <AlertDescription>
                {draftCaps.compatibility_warnings.join(" ") ||
                  "The installed Basalt engine cannot run this model architecture."}
              </AlertDescription>
            </Alert>
          )}

          <Card>
            <CardHeader>
              <CardTitle>Model</CardTitle>
              <CardDescription>
                Choose the pack and the main serving values.
              </CardDescription>
            </CardHeader>
            <CardContent>
              <FieldGroup>
                <ConfigField label="Name" id="draft-name" required>
                  <Input
                    id="draft-name"
                    value={draft.name}
                    onChange={(event) => onDraftChange({ name: event.target.value })}
                    placeholder="my-config"
                  />
                </ConfigField>

                <ConfigField label="Model pack" id="draft-model" required>
                  <Select
                    items={packs.map((pack) => ({
                      label: pack.arch ? `${pack.file} (${pack.arch})` : pack.file,
                      value: pack.file,
                    }))}
                    value={draft.model || null}
                    onOpenChange={(open) => {
                      if (open) onScanModels();
                    }}
                    onValueChange={(value) => {
                      if (!value) return;
                      onModelChange(
                        value,
                        packs.find((pack) => pack.file === value),
                      );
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
                          {packs.map((pack) => (
                            <SelectItem key={pack.file} value={pack.file}>
                              {pack.file}
                              {pack.arch ? ` (${pack.arch})` : ""}
                            </SelectItem>
                          ))}
                        </SelectGroup>
                      )}
                    </SelectContent>
                  </Select>
                </ConfigField>

                {draftCaps && draftCaps.kv.length > 0 && (
                  <ConfigField label="KV cache" id="draft-kv" required>
                    <Select
                      items={draftCaps.kv.map((kv) => ({ label: kv, value: kv }))}
                      value={
                        draftKv && draftCaps.kv.includes(draftKv) ? draftKv : null
                      }
                      onValueChange={(value) => {
                        if (value) onDraftChange({ extra: { ...draft.extra, kv: value } });
                      }}
                    >
                      <SelectTrigger id="draft-kv" className="w-full">
                        <SelectValue placeholder="Select a KV format" />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectGroup>
                          <SelectLabel>KV formats</SelectLabel>
                          {draftCaps.kv.map((kv) => (
                            <SelectItem key={kv} value={kv}>
                              {kv}
                            </SelectItem>
                          ))}
                        </SelectGroup>
                      </SelectContent>
                    </Select>
                  </ConfigField>
                )}

                <ConfigField label="Max context" id="draft-max-context">
                  <Input
                    id="draft-max-context"
                    type="number"
                    value={draft.max_context || ""}
                    onChange={(event) =>
                      onDraftChange({
                        max_context:
                          event.target.value === "" ? 0 : Number(event.target.value),
                      })
                    }
                    placeholder="1048576"
                  />
                </ConfigField>
              </FieldGroup>
            </CardContent>
          </Card>

          <Accordion
            value={optionalOpen ? ["advanced"] : []}
            onValueChange={(value) => onOptionalOpenChange(value.includes("advanced"))}
            className="border-0 bg-transparent"
          >
            <AccordionItem value="advanced" className="border-0">
              <AccordionTrigger className="border-0 bg-transparent px-0 py-2 hover:no-underline">
                Advanced parameters
              </AccordionTrigger>
              <AccordionContent className="px-0 pb-0">
                <div className="flex flex-col gap-4 pt-2">
          <Card>
            <CardHeader>
              <CardTitle>General</CardTitle>
              <CardDescription>Alias, port, and parallelism.</CardDescription>
            </CardHeader>
            <CardContent>
              <FieldGroup>
                <ConfigField label="Alias" id="draft-alias">
                  <Input
                    id="draft-alias"
                    value={draft.alias}
                    onChange={(event) => onDraftChange({ alias: event.target.value })}
                    placeholder="alias"
                  />
                </ConfigField>
                <ConfigField label="Port" id="draft-port">
                  <Input
                    id="draft-port"
                    type="number"
                    value={draft.port || ""}
                    onChange={(event) =>
                      onDraftChange({
                        port: event.target.value === "" ? 0 : Number(event.target.value),
                      })
                    }
                    placeholder="8080"
                  />
                </ConfigField>
                {(!draftCaps || draftCaps.max_running) && (
                  <ConfigField label="Parallel" id="draft-max-running">
                    <Input
                      id="draft-max-running"
                      type="number"
                      value={draft.max_running || ""}
                      onChange={(event) =>
                        onDraftChange({
                          max_running:
                            event.target.value === "" ? 0 : Number(event.target.value),
                        })
                      }
                      placeholder="1"
                    />
                  </ConfigField>
                )}
              </FieldGroup>
            </CardContent>
          </Card>

          {draftCaps &&
            draftGroups.map((group) => (
              <Card key={group}>
                <CardHeader>
                  <CardTitle>{group}</CardTitle>
                  <CardDescription>
                    Adjust {group.toLowerCase()} values for this configuration.
                  </CardDescription>
                </CardHeader>
                <CardContent>
                  <div className="grid gap-3 sm:grid-cols-2">
                    {draftCaps.params
                      .filter((param) => param.group === group && param.key !== "kv")
                      .map((param) => (
                        <ParamField
                          key={param.key}
                          def={param}
                          value={draft.extra[param.key] ?? param.default}
                          caps={draftCaps}
                          onChange={(value) =>
                            onDraftChange({
                              extra: { ...draft.extra, [param.key]: value },
                            })
                          }
                        />
                      ))}
                  </div>
                </CardContent>
              </Card>
            ))}
                </div>
              </AccordionContent>
            </AccordionItem>
          </Accordion>

        </main>
      </form>
    </ScrollArea>
  );
}
