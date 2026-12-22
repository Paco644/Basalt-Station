"use client";

import {
  primeAvatarCache,
  primeDeviceInfo,
  primeModelBrowserCache,
  type DeviceInfo,
  type ModelSort,
  type SearchPage,
} from "@/components/model-browser";
import { primeLibraryCache, type LibraryModel } from "@/components/library";
import type { Pack, Preset } from "@/lib/config-types";
import { invoke } from "@/lib/tauri";

export interface StartupPrefetchOptions {
  presets: Preset[];
  autoUpdateModels: boolean;
  browserSort: ModelSort;
  onPacks: (packs: Pack[]) => void;
  onDefaultModel: (model: string) => void;
}

/** Start the non-blocking startup work after the initial state is available. */
export async function runStartupPrefetch({
  presets,
  autoUpdateModels,
  browserSort,
  onPacks,
  onDefaultModel,
}: StartupPrefetchOptions): Promise<void> {
  const packs = await invoke<Pack[]>("scan_models", { force: true });
  onPacks(packs);
  if (presets.length === 0) {
    const model = packs[0]?.file;
    if (model) onDefaultModel(model);
  }

  // These checks are best effort and must not delay the main window.
  void invoke("run_startup_diagnostics", {
    preset: presets[0] ?? null,
  }).catch(() => null);
  void invoke("check_for_basalt_update").catch(() => null);

  const libraryTask = (async (): Promise<LibraryModel[]> => {
    let models: LibraryModel[] = [];
    try {
      models = await invoke<LibraryModel[]>("library_scan");
      primeLibraryCache(models);
    } catch {
      // The library can retry when it opens if the network is unavailable.
    }
    if (autoUpdateModels) {
      await Promise.all(
        models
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
    return models;
  })();

  const officialTask = (async () => {
    const deviceInfo = await invoke<DeviceInfo>("device_info").catch(() => null);
    primeDeviceInfo(deviceInfo);
    try {
      const page = await invoke<SearchPage>("hf_search", {
        query: "",
        mode: "official",
        sort: browserSort,
        cursor: null,
        limit: 30,
      });
      const officialPage: SearchPage = {
        ...page,
        models: page.models.filter((model) => model.author === "jesdga"),
      };
      primeModelBrowserCache("official", browserSort, officialPage);
      const authors = [
        ...new Set(
          officialPage.models
            .filter((model) => model.basalt_files.length > 0)
            .map((model) => model.author),
        ),
      ];
      const avatarTasks = authors.map(async (author) => {
        try {
          const url = await invoke<string | null>("author_avatar", { author });
          primeAvatarCache(author, url);
        } catch {
          primeAvatarCache(author, null);
        }
      });
      // Avatar cache warming is optional and runs in the background.
      void Promise.all(avatarTasks).catch(() => {});
    } catch {
      // The browser can retry its first search when it opens.
    }
  })();

  await Promise.all([libraryTask, officialTask]);
}
