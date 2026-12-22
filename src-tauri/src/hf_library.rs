use crate::hf::{encode, fetch_json, hf_client, readme_body, API, HF_API_TIMEOUT};
use crate::{db, models, presets};
use serde::Serialize;

// ------------------------------------------------------------------ library

/// An installed pack, matched against its Hugging Face repo when one can be
/// found by exact filename. `update_available` is true when the Hub copy
/// differs from the local file (different size, or the repo was modified
/// after the local file) — a size + mtime check, no hashing of GBs.
#[derive(Serialize)]
pub struct LibraryModel {
    pub file: String,
    pub arch: Option<String>,
    pub vision: bool,
    pub size_bytes: u64,
    pub modified_unix: u64,
    pub repo: Option<String>,
    pub author: Option<String>,
    pub name: Option<String>,
    pub downloads: u64,
    pub likes: u64,
    pub last_modified: Option<String>,
    pub description: String,
    pub hf_size: Option<u64>,
    pub update_available: bool,
    pub compatible: bool,
    pub compatibility_reason: Option<String>,
}

#[tauri::command]
pub async fn library_scan() -> Result<Vec<LibraryModel>, String> {
    let dir = presets::models_dir();
    // Reuse the in-memory pack scan (refreshed on downloads / sheet open);
    // a force rescan re-reads ~70 MB of pack metas for no gain here.
    let packs = models::scan_cached(&dir, false);
    let client = hf_client();
    let manifest = crate::engine::capability_manifest_for(&presets::basalt_dir());
    // The official author's repos first: a plain stem search ranks them
    // below community forks, so index jesdga once (cached) and match by
    // exact filename before falling back to a general search.
    let official_index: std::collections::HashMap<String, serde_json::Value> = {
        let cached = db::open().ok().and_then(|conn| {
            db::cache_get(&conn, "official_index", "jesdga", 3600)
                .and_then(|v| serde_json::from_value::<Vec<serde_json::Value>>(v).ok())
        });
        let list = match cached {
            Some(list) => list,
            None => {
                let list = fetch_json(&client, "https://huggingface.co/api/models?author=jesdga&limit=100&full=true&sort=downloads&direction=-1")
                    .await
                    .ok()
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                if let Ok(conn) = db::open() {
                    db::cache_put_best_effort(
                        &conn,
                        "official_index",
                        "jesdga",
                        &serde_json::json!(list),
                    );
                }
                list
            }
        };
        let mut map = std::collections::HashMap::new();
        for entry in list {
            if let Some(files) = entry.get("siblings").and_then(|s| s.as_array()) {
                for f in files {
                    if let Some(name) = f.get("rfilename").and_then(|n| n.as_str()) {
                        map.entry(name.to_string()).or_insert_with(|| entry.clone());
                    }
                }
            }
        }
        map
    };
    let mut out = Vec::with_capacity(packs.len());
    for pack in packs {
        let compatible = manifest.architecture_supported(pack.arch.as_deref());
        let compatibility_reason = (!compatible).then(|| {
            format!(
                "The installed Basalt engine does not include the {} architecture.",
                pack.arch.as_deref().unwrap_or("unknown")
            )
        });
        let path = dir.join(&pack.file);
        let (size_bytes, modified_unix) = std::fs::metadata(&path)
            .map(|m| {
                (
                    m.len(),
                    m.modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0),
                )
            })
            .unwrap_or((0, 0));
        // Reuse the persisted row while the local file is untouched and
        // the row is fresh; otherwise re-match against the Hub.
        let existing_row = db::open()
            .ok()
            .and_then(|conn| db::installed_get(&conn, &pack.file));
        if let Some(row) = existing_row {
            if row.size_bytes == size_bytes
                && row.modified_unix == modified_unix
                && db::now_unix().saturating_sub(row.updated_at) <= 86_400
            {
                out.push(LibraryModel {
                    file: row.file.clone(),
                    arch: row.arch.clone(),
                    vision: row.vision,
                    size_bytes: row.size_bytes,
                    modified_unix: row.modified_unix,
                    repo: row.hf_repo.clone(),
                    author: row
                        .hf_repo
                        .as_deref()
                        .and_then(|r| r.split('/').next())
                        .map(str::to_string),
                    name: row
                        .hf_repo
                        .as_deref()
                        .and_then(|r| r.rsplit('/').next())
                        .map(str::to_string),
                    downloads: row.downloads,
                    likes: row.likes,
                    last_modified: row.last_modified,
                    description: row.description,
                    hf_size: row.hf_size,
                    update_available: row.update_available,
                    compatible,
                    compatibility_reason: compatibility_reason.clone(),
                });
                continue;
            }
        }
        let stem = pack.file.trim_end_matches(".basalt").to_string();
        // Find the Hub repo that ships this exact filename: official
        // index first, general search as fallback.
        let mut matched: Option<(serde_json::Value, Option<u64>)> = official_index
            .get(&pack.file)
            .cloned()
            .map(|entry| (entry, None));
        if matched.is_none() {
            // HF search is relevance-ranked, so the exact-file repo often
            // does not surface for the full stem ("…-NVFP4"). Retry with
            // the quant suffix dropped, then with two tokens dropped.
            let tokens: Vec<&str> = stem.split('-').collect();
            let mut queries: Vec<String> = vec![stem.clone()];
            for drop in [1usize, 2] {
                if tokens.len() > drop + 1 {
                    let q = tokens[..tokens.len() - drop].join("-");
                    if !queries.contains(&q) {
                        queries.push(q);
                    }
                }
            }
            'search: for q in &queries {
                if let Ok(arr) = fetch_json(
                    &client,
                    &format!(
                        "{API}?search={}&limit=20&full=true&sort=downloads&direction=-1",
                        encode(q)
                    ),
                )
                .await
                {
                    if let Some(list) = arr.as_array() {
                        for entry in list {
                            let has_file = entry
                                .get("siblings")
                                .and_then(|s| s.as_array())
                                .is_some_and(|arr| {
                                    arr.iter().any(|f| {
                                        f.get("rfilename").and_then(|n| n.as_str())
                                            == Some(pack.file.as_str())
                                    })
                                });
                            if has_file {
                                matched = Some((entry.clone(), None));
                                break 'search;
                            }
                        }
                    }
                }
            }
        }
        let (
            repo,
            author,
            name,
            downloads,
            likes,
            last_modified,
            description,
            hf_size,
            update_available,
        ) = if let Some((entry, _)) = matched {
            let repo = entry
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let author = entry
                .get("author")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let downloads = entry.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0);
            let likes = entry.get("likes").and_then(|v| v.as_u64()).unwrap_or(0);
            let last_modified = entry
                .get("lastModified")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            // Exact Hub size of this file, from the tree endpoint.
            let hf_size = fetch_json(&client, &format!("{API}/{repo}/tree/main?recursive=true"))
                .await
                .ok()
                .and_then(|t| {
                    t.as_array().map(|arr| {
                        arr.iter().find_map(|e| {
                            (e.get("path").and_then(|p| p.as_str()) == Some(pack.file.as_str()))
                                .then(|| e.get("size").and_then(|s| s.as_u64()))
                                .flatten()
                        })
                    })
                })
                .flatten();
            let description = match client
                .get(format!("https://huggingface.co/{repo}/raw/main/README.md"))
                .header(reqwest::header::USER_AGENT, "basalt-studio")
                .timeout(HF_API_TIMEOUT)
                .send()
                .await
            {
                Ok(resp) => match resp.error_for_status() {
                    Ok(resp) => resp
                        .text()
                        .await
                        .map(|t| readme_body(&t))
                        .unwrap_or_default(),
                    Err(_) => String::new(),
                },
                Err(_) => String::new(),
            };
            // Only a size difference counts: a repo-level
            // lastModified may just be another file in the repo.
            let update_available = hf_size.is_some_and(|s| s != size_bytes);
            (
                Some(repo),
                author,
                Some(stem.clone()),
                downloads,
                likes,
                last_modified,
                description,
                hf_size,
                update_available,
            )
        } else {
            (None, None, None, 0, 0, None, String::new(), None, false)
        };
        let model = LibraryModel {
            file: pack.file.clone(),
            arch: pack.arch.clone(),
            vision: pack.vision,
            size_bytes,
            modified_unix,
            repo: repo.clone(),
            author: author.clone(),
            name: name.clone(),
            downloads,
            likes,
            last_modified: last_modified.clone(),
            description: description.clone(),
            hf_size,
            update_available,
            compatible,
            compatibility_reason: compatibility_reason.clone(),
        };
        if let Ok(conn) = db::open() {
            db::installed_upsert(
                &conn,
                &db::InstalledRow {
                    file: model.file.clone(),
                    arch: model.arch.clone(),
                    vision: model.vision,
                    size_bytes: model.size_bytes,
                    modified_unix: model.modified_unix,
                    hf_repo: model.repo.clone(),
                    hf_size: model.hf_size,
                    downloads: model.downloads,
                    likes: model.likes,
                    last_modified: model.last_modified.clone(),
                    description: model.description.clone(),
                    update_available: model.update_available,
                    updated_at: db::now_unix(),
                },
            )
            .map_err(|error| error.to_string())?;
        }
        out.push(model);
    }
    let keep: Vec<String> = out.iter().map(|m| m.file.clone()).collect();
    if let Ok(conn) = db::open() {
        db::installed_prune(&conn, &keep).map_err(|error| error.to_string())?;
    }
    Ok(out)
}
