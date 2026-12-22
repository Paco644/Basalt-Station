//! Hugging Face model browser: search the HF Hub API, fetch model details
//! and download `.basalt` packs into `models/`. Only repos that ship a
//! `.basalt` pack are shown — GGUF/safetensors conversion was removed:
//! `convert.py` only ingests already-quantized inputs, so most repos
//! could never convert anyway.

use crate::{commands, db, install, models, presets};
use serde::Serialize;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const API: &str = "https://huggingface.co/api/models";

/// One downloadable file of a repo (from the `tree` endpoint, sizes included).
#[derive(Clone, Serialize, serde::Deserialize)]
pub struct HfFile {
    pub name: String,
    pub size: u64,
    pub is_basalt: bool,
}

/// A search result / recommended repo. Sizes are unknown from the list
/// endpoint (no `lfs` info), so `total_size` is 0 there.
#[derive(Clone, Serialize, serde::Deserialize)]
pub struct HfModel {
    pub id: String,
    pub author: String,
    /// Last `/`-segment of the repo id, for display.
    pub name: String,
    pub downloads: u64,
    pub likes: u64,
    pub tags: Vec<String>,
    pub pipeline_tag: Option<String>,
    pub library_name: Option<String>,
    pub gated: bool,
    pub private: bool,
    pub last_modified: Option<String>,
    pub created_at: Option<String>,
    pub basalt_files: Vec<String>,
    pub file_count: usize,
    /// Smallest `.basalt` file in the repo (from the tree endpoint), used
    /// for the "fits in VRAM + RAM" check. `None` when unknown.
    #[serde(default)]
    pub min_basalt_size: Option<u64>,
}

#[derive(Serialize, serde::Deserialize)]
pub struct SearchPage {
    pub models: Vec<HfModel>,
    /// Cursor for the next page (HF `Link: rel="next"`), if any.
    pub next_cursor: Option<String>,
}

#[derive(Serialize, serde::Deserialize)]
pub struct HfDetail {
    pub model: HfModel,
    pub files: Vec<HfFile>,
    pub total_size: u64,
    pub description: String,
}

#[derive(Serialize)]
pub struct Recommended {
    pub models: Vec<HfModel>,
    pub gpu_name: Option<String>,
    /// Total VRAM in MiB (first GPU from `nvidia-smi`, if available).
    pub vram_mb: Option<u64>,
}

#[derive(Clone, Serialize)]
pub struct DownloadInfo {
    pub id: String,
    pub repo: String,
    /// Single file being downloaded, or `None` for a whole-checkpoint
    /// (safetensors) conversion download.
    pub file: Option<String>,
    pub downloaded: u64,
    pub total: u64,
    /// "downloading" | "converting" | "paused" | "done" | "error" | "cancelled"
    pub status: String,
    pub error: Option<String>,
}

pub struct DownloadJob {
    pub info: DownloadInfo,
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
}

fn is_basalt(name: &str) -> bool {
    name.to_lowercase().ends_with(".basalt")
}

fn valid_repo_part(part: &str) -> bool {
    crate::validation::valid_repo_part(part)
}

fn valid_repo(repo: &str) -> bool {
    crate::validation::valid_repo(repo)
}

fn valid_file(file: &str) -> bool {
    crate::validation::valid_basalt_path(file)
}

fn encode_path(path: &str) -> String {
    path.split('/').map(encode).collect::<Vec<_>>().join("/")
}
fn parse_model(v: &serde_json::Value) -> Option<HfModel> {
    let id = v.get("id")?.as_str()?.to_string();
    let name = id.rsplit('/').next().unwrap_or(&id).to_string();
    let siblings: Vec<String> = v
        .get("siblings")
        .and_then(|s| s.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|f| {
                    f.get("rfilename")
                        .and_then(|n| n.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    Some(HfModel {
        basalt_files: siblings.iter().filter(|n| is_basalt(n)).cloned().collect(),
        file_count: siblings.len(),
        min_basalt_size: None,
        author: v
            .get("author")
            .and_then(|a| a.as_str())
            .unwrap_or_default()
            .to_string(),
        downloads: v.get("downloads").and_then(|d| d.as_u64()).unwrap_or(0),
        likes: v.get("likes").and_then(|d| d.as_u64()).unwrap_or(0),
        tags: v
            .get("tags")
            .and_then(|t| t.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| t.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        pipeline_tag: v
            .get("pipeline_tag")
            .and_then(|p| p.as_str())
            .map(str::to_string),
        library_name: v
            .get("library_name")
            .and_then(|p| p.as_str())
            .map(str::to_string),
        gated: v.get("gated").and_then(|g| g.as_bool()).unwrap_or(false),
        private: v.get("private").and_then(|p| p.as_bool()).unwrap_or(false),
        last_modified: v
            .get("lastModified")
            .and_then(|p| p.as_str())
            .map(str::to_string),
        created_at: v
            .get("createdAt")
            .and_then(|p| p.as_str())
            .map(str::to_string),
        id,
        name,
    })
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// HF client with the user's token (if one is stored) attached, so API
/// calls and downloads run authenticated: higher rate limits and access
/// to gated repos. Without a token it behaves exactly like before.
/// One shared client for all HF traffic: reusing the connection pool
/// (keep-alive) matters when enriching a page fires ~30 tree fetches.
/// Rebuilt only when the saved HF token changes.
static HF_CLIENT: std::sync::Mutex<Option<(String, reqwest::Client)>> = std::sync::Mutex::new(None);

fn build_hf_client(token: &str) -> reqwest::Client {
    let mut builder = reqwest::Client::builder();
    if !token.trim().is_empty() {
        builder = builder.default_headers({
            let mut h = reqwest::header::HeaderMap::new();
            if let Ok(value) = format!("Bearer {}", token.trim()).parse() {
                h.insert(reqwest::header::AUTHORIZATION, value);
            }
            h
        });
    }
    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

pub fn hf_client() -> reqwest::Client {
    let token = crate::credentials::get().unwrap_or_default();
    let mut guard = crate::sync::lock_recover(&HF_CLIENT);
    if let Some((saved, client)) = guard.as_ref() {
        if saved == &token {
            return client.clone();
        }
    }
    let client = build_hf_client(&token);
    *guard = Some((token, client.clone()));
    client
}

/// Non-secret user settings are persisted in `station.db`; the token is kept
/// separately in the OS credential manager.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct AppSettings {
    /// Token supplied when saving. It is stored in the OS credential manager
    /// and is never returned by get_app_settings.
    pub hf_token: Option<String>,
    /// Whether a token is stored without exposing its value to the webview.
    #[serde(default)]
    pub hf_token_set: bool,
    /// Model Browser filter on open: "all" | "official".
    pub browser_mode: String,
    /// Model Browser sort on open: "downloads" | "likes".
    pub browser_sort: String,
    /// Confirm before downloading a non-.basalt model (conversion).
    /// Root font-size multiplier (1.0 = 100%). Tailwind measures in rem,
    /// so this scales the whole UI — handy on 4K displays.
    pub ui_scale: f64,
    /// Check GitHub Releases for application updates at startup.
    #[serde(default = "default_check_for_updates_on_startup")]
    pub check_for_updates_on_startup: bool,
    /// Download available model updates during startup initialization.
    #[serde(default = "default_auto_update_models_on_startup")]
    pub auto_update_models_on_startup: bool,
}

fn default_check_for_updates_on_startup() -> bool {
    true
}

fn default_auto_update_models_on_startup() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            hf_token: None,
            hf_token_set: false,
            browser_mode: "all".into(),
            browser_sort: "relevance".into(),
            ui_scale: 1.0,
            check_for_updates_on_startup: true,
            auto_update_models_on_startup: true,
        }
    }
}

#[tauri::command]
pub fn get_app_settings() -> AppSettings {
    let mut s = AppSettings {
        hf_token_set: crate::credentials::get().is_some(),
        ..AppSettings::default()
    };
    if let Ok(conn) = db::open() {
        if let Some(v) = db::meta_get(&conn, "browser_mode") {
            if matches!(v.as_str(), "all" | "official" | "recommended") {
                s.browser_mode = v;
            }
        }
        if let Some(v) = db::meta_get(&conn, "browser_sort") {
            if matches!(v.as_str(), "downloads" | "likes" | "release" | "relevance") {
                s.browser_sort = v;
            }
        }
        if let Some(v) = db::meta_get(&conn, "ui_scale") {
            if let Ok(scale) = v.parse::<f64>() {
                if (0.8..=1.6).contains(&scale) {
                    s.ui_scale = scale;
                }
            }
        }
        if let Some(v) = db::meta_get(&conn, "check_for_updates_on_startup") {
            if let Ok(value) = v.parse::<bool>() {
                s.check_for_updates_on_startup = value;
            }
        }
        if let Some(v) = db::meta_get(&conn, "auto_update_models_on_startup") {
            if let Ok(value) = v.parse::<bool>() {
                s.auto_update_models_on_startup = value;
            }
        }
    }
    s
}

#[tauri::command]
pub fn save_app_settings(settings: AppSettings) -> Result<(), String> {
    let conn = db::open().map_err(|error| error.to_string())?;
    if let Some(token) = &settings.hf_token {
        crate::credentials::set(token)?;
    }
    // Stats opening is always enabled; remove the legacy opt-out.
    conn.execute("DELETE FROM meta WHERE key = 'auto_open_stats'", [])
        .map_err(|error| error.to_string())?;
    db::meta_set(&conn, "browser_mode", &settings.browser_mode)
        .map_err(|error| error.to_string())?;
    db::meta_set(&conn, "browser_sort", &settings.browser_sort)
        .map_err(|error| error.to_string())?;
    db::meta_set(&conn, "ui_scale", &settings.ui_scale.to_string())
        .map_err(|error| error.to_string())?;
    db::meta_set(
        &conn,
        "check_for_updates_on_startup",
        if settings.check_for_updates_on_startup {
            "true"
        } else {
            "false"
        },
    )
    .map_err(|error| error.to_string())?;
    db::meta_set(
        &conn,
        "auto_update_models_on_startup",
        if settings.auto_update_models_on_startup {
            "true"
        } else {
            "false"
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// Drop the HF API cache (search/detail/avatar/device). Installed-model
/// rows are kept — they refresh on their own TTL.
#[tauri::command]
pub fn clear_hf_cache() {
    if let Ok(conn) = db::open() {
        let _ = conn.execute("DELETE FROM hf_cache", []);
    }
}

fn next_cursor_from_link(link: &str) -> Option<String> {
    link.split(',').find_map(|part| {
        if !part.contains("rel=\"next\"") {
            return None;
        }
        let url = part
            .split(';')
            .next()?
            .trim()
            .trim_start_matches('<')
            .trim_end_matches('>');
        let url = reqwest::Url::parse(url).ok()?;
        url.query_pairs()
            .find(|(key, _)| key == "cursor")
            .map(|(_, value)| value.into_owned())
    })
}

/// Like `fetch_json`, but also returns the pagination cursor from the
/// `Link: <...>; rel="next"` header (HF paginates by cursor, not offset).
async fn fetch_json_page(
    client: &reqwest::Client,
    url: &str,
) -> Result<(serde_json::Value, Option<String>), String> {
    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let next_cursor = resp
        .headers()
        .get(reqwest::header::LINK)
        .and_then(|v| v.to_str().ok())
        .and_then(next_cursor_from_link);
    let value = resp.json().await.map_err(|e| e.to_string())?;
    Ok((value, next_cursor))
}

async fn fetch_json(client: &reqwest::Client, url: &str) -> Result<serde_json::Value, String> {
    client
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())
}

/// Search the Hub. `mode` is "all", "official" (the basalt author's own
/// packs, `author=jesdga`) or "basalt" (any repo shipping a `.basalt`
/// file — the list API has no extension filter, so that one filters
/// client-side on `siblings`).
/// The author's Hugging Face profile picture (CDN URL). The
/// `/api/users/{author}/avatar` endpoint only knows regular users, so for
/// orgs (Qwen, Meta, …) fall back to the avatar embedded in the profile
/// page's HTML. `None` when nothing is found — callers show initials.
#[tauri::command]
pub async fn author_avatar(author: String) -> Option<String> {
    if !valid_repo_part(&author) {
        return None;
    }
    if let Ok(conn) = db::open() {
        if let Some(cached) = db::cache_get(&conn, "avatar", &author, 86_400) {
            return cached.as_str().map(str::to_string);
        }
    }
    let result = resolve_author_avatar(&author).await;
    if let Ok(conn) = db::open() {
        let cache_result = match &result {
            Some(url) => db::cache_put(&conn, "avatar", &author, &serde_json::json!(url)),
            None => db::cache_put(&conn, "avatar", &author, &serde_json::Value::Null),
        };
        if let Err(error) = cache_result {
            eprintln!("could not cache avatar: {error}");
        }
    }
    result
}

async fn resolve_author_avatar(author: &str) -> Option<String> {
    let client = hf_client();
    if let Ok(v) = fetch_json(
        &client,
        &format!("https://huggingface.co/api/users/{author}/avatar"),
    )
    .await
    {
        if let Some(url) = v.get("avatarUrl").and_then(|u| u.as_str()) {
            if !url.is_empty() {
                return Some(url.to_string());
            }
        }
    }
    let html = client
        .get(format!("https://huggingface.co/{author}"))
        .header(reqwest::header::USER_AGENT, "Mozilla/5.0")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    let marker = "https://cdn-avatars.huggingface.co/";
    let start = html.find(marker)?;
    let rest = &html[start..];
    let end = rest.find(|c: char| c == '"' || c == '\\' || c.is_whitespace())?;
    Some(rest[..end].to_string())
}

#[tauri::command]
pub async fn hf_search(
    query: String,
    mode: String,
    sort: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> Result<SearchPage, String> {
    if !matches!(mode.as_str(), "all" | "official" | "recommended") {
        return Err("invalid search mode".into());
    }
    if sort
        .as_deref()
        .is_some_and(|value| !matches!(value, "downloads" | "likes" | "release" | "relevance"))
    {
        return Err("invalid search sort".into());
    }
    // v2: pages cached before multi-page "recommended" support are stale.
    let cache_key = format!(
        "v6|{}|{}|{}|{}|{}",
        mode,
        sort.as_deref().unwrap_or("downloads"),
        query,
        cursor.as_deref().unwrap_or(""),
        limit.unwrap_or(30)
    );
    if let Ok(conn) = db::open() {
        if let Some(cached) = db::cache_get(&conn, "search", &cache_key, 900) {
            if let Ok(page) = serde_json::from_value::<SearchPage>(cached) {
                return Ok(page);
            }
        }
    }
    let result = hf_search_fetch(query, mode, sort, cursor, limit).await;
    if let Ok(page) = &result {
        if let Ok(conn) = db::open() {
            db::cache_put_best_effort(
                &conn,
                "search",
                &cache_key,
                &serde_json::to_value(page).unwrap_or_default(),
            );
        }
    }
    result
}

// Smallest .basalt file per repo, for the "fits in VRAM + RAM" pill.
// Fetched in parallel from the tree endpoint (the list API has no sizes).
// File sizes come from the tree endpoint (24 h cache per repo, so
// paging through results does not re-fetch the same repos).
async fn enrich_min_sizes(out: &mut [HfModel]) {
    let client = hf_client();
    let mut set = tokio::task::JoinSet::new();
    for (idx, m) in out.iter().enumerate() {
        if m.basalt_files.is_empty() {
            continue;
        }
        let id = m.id.clone();
        let wanted: Vec<String> = m.basalt_files.clone();
        let client = client.clone();
        set.spawn(async move {
            let sizes: std::collections::HashMap<String, u64> = db::open()
                .ok()
                .and_then(|conn| {
                    db::cache_get(&conn, "tree", &id, 86_400).and_then(|v| {
                        serde_json::from_value::<std::collections::HashMap<String, u64>>(v).ok()
                    })
                })
                .unwrap_or_default();
            let sizes = if sizes.is_empty() {
                let fetched = fetch_json(&client, &format!("{API}/{id}/tree/main?recursive=true"))
                    .await
                    .ok()
                    .and_then(|v| {
                        v.as_array().map(|arr| {
                            arr.iter()
                                .filter_map(|e| {
                                    let path = e.get("path")?.as_str()?.to_string();
                                    let size = e.get("size")?.as_u64()?;
                                    Some((path, size))
                                })
                                .collect::<std::collections::HashMap<String, u64>>()
                        })
                    })
                    .unwrap_or_default();
                if !fetched.is_empty() {
                    if let Ok(conn) = db::open() {
                        db::cache_put_best_effort(
                            &conn,
                            "tree",
                            &id,
                            &serde_json::to_value(&fetched).unwrap_or_default(),
                        );
                    }
                }
                fetched
            } else {
                sizes
            };
            let min = wanted.iter().filter_map(|w| sizes.get(w).copied()).min();
            (idx, min)
        });
    }
    while let Some(joined) = set.join_next().await {
        if let Ok((idx, min)) = joined {
            out[idx].min_basalt_size = min;
        }
    }
}

async fn hf_search_fetch(
    query: String,
    mode: String,
    sort: Option<String>,
    cursor: Option<String>,
    limit: Option<usize>,
) -> Result<SearchPage, String> {
    let limit = limit.unwrap_or(30).clamp(1, 100);
    let official = mode == "official";
    let basalt = mode == "recommended";
    // "relevance" omits `sort` entirely: HF then ranks by relevance.
    // "release" sorts by lastModified (newest release first).
    let sort_param = match sort.as_deref() {
        Some("likes") => Some("likes"),
        Some("release") => Some("lastModified"),
        Some("relevance") => None,
        _ => Some("downloads"),
    };
    let fetch = if basalt { 100 } else { limit };
    let mut url = format!("{API}?limit={fetch}&full=true");
    if let Some(s) = sort_param {
        url.push_str(&format!("&sort={s}&direction=-1"));
    }
    if official {
        url.push_str("&author=jesdga");
    }
    if basalt || official {
        // Basalt packs carry the `basalt` tag, so the API can filter
        // server-side instead of wasting pages on non-basalt repos.
        url.push_str("&filter=basalt");
    }
    if !query.trim().is_empty() {
        url.push_str(&format!("&search={}", encode(query.trim())));
    } else {
        // Every mode only surfaces .basalt packs now; without a term
        // the unranked API list is mostly non-basalt repos and a page
        // would yield only a handful of usable results.
        url.push_str("&search=basalt");
    }
    if let Some(cursor) = &cursor {
        if !cursor.is_empty() {
            url.push_str(&format!("&cursor={}", encode(cursor)));
        }
    }
    // Filtered results can leave a page nearly empty, so keep paging
    // until `limit` usable repos are collected (max 5 pages). The base
    // URL (without cursor) is reused so `&cursor=` is never duplicated.
    let mut out: Vec<HfModel> = Vec::new();
    let mut next_cursor = None;
    let mut page_url = url.clone();
    let base_url = url.split("&cursor=").next().unwrap_or(&url).to_string();
    for _ in 0..5 {
        let (arr, next) = fetch_json_page(&hf_client(), &page_url).await?;
        // Only repos that ship a .basalt pack can be used.
        let mut page: Vec<HfModel> = arr
            .as_array()
            .map(|a| a.iter().filter_map(parse_model).collect())
            .unwrap_or_default();
        page.retain(|m| !m.basalt_files.is_empty());
        out.append(&mut page);
        next_cursor = next;
        if mode == "recommended" || out.len() >= limit || next_cursor.is_none() {
            break;
        }
        match &next_cursor {
            Some(cursor) if !cursor.is_empty() => {
                page_url = format!("{base_url}&cursor={}", encode(cursor));
            }
            _ => break,
        }
    }
    // "recommended" needs sizes first, so it filters after enrichment.
    if mode != "recommended" {
        out.truncate(limit);
    }
    enrich_min_sizes(&mut out).await;
    if mode == "recommended" {
        // Keep paging through the relevance ranking until enough fitting
        // packs are found (the first page is dominated by huge models).
        let info = tokio::task::spawn_blocking(device_info_sync)
            .await
            .unwrap_or_default();
        let capacity = info
            .vram_mb
            .zip(info.ram_mb)
            .map(|(v, r)| (v + r) * 1024 * 1024);
        let mut pages = 1;
        loop {
            if let Some(capacity) = capacity {
                out.retain(|m| m.min_basalt_size.is_some_and(|size| size <= capacity));
            }
            if out.len() >= limit || next_cursor.is_none() || pages >= 4 {
                break;
            }
            pages += 1;
            let mut page_url = format!("{API}?limit=100&full=true");
            if let Some(s) = sort_param {
                page_url.push_str(&format!("&sort={s}&direction=-1"));
            }
            page_url.push_str("&filter=basalt");
            if !query.trim().is_empty() {
                page_url.push_str(&format!("&search={}", encode(query.trim())));
            }
            if let Some(cursor) = &next_cursor {
                if !cursor.is_empty() {
                    page_url.push_str(&format!("&cursor={}", encode(cursor)));
                }
            }
            let Ok((arr, next)) = fetch_json_page(&hf_client(), &page_url).await else {
                break;
            };
            let mut more: Vec<HfModel> = arr
                .as_array()
                .map(|a| a.iter().filter_map(parse_model).collect())
                .unwrap_or_default();
            more.retain(|m| !m.basalt_files.is_empty());
            enrich_min_sizes(&mut more).await;
            out.append(&mut more);
            next_cursor = next;
        }
        out.truncate(limit);
    }
    Ok(SearchPage {
        models: out,
        next_cursor,
    })
}

/// GPU VRAM + system RAM, for the "fits in VRAM + RAM" pill.
#[derive(Serialize, serde::Deserialize, Default)]
pub struct DeviceInfo {
    pub gpu_name: Option<String>,
    pub vram_mb: Option<u64>,
    pub ram_mb: Option<u64>,
}

#[tauri::command]
pub async fn device_info() -> DeviceInfo {
    tokio::task::spawn_blocking(device_info_sync)
        .await
        .unwrap_or_default()
}

fn device_info_sync() -> DeviceInfo {
    if let Ok(conn) = db::open() {
        if let Some(cached) = db::cache_get(&conn, "device", "local", 86_400) {
            // A cached failure (no GPU/RAM detected) must not stick.
            if let Ok(info) = serde_json::from_value::<DeviceInfo>(cached) {
                if info.vram_mb.is_some() && info.ram_mb.is_some() {
                    return info;
                }
            }
        }
    }
    let (gpu_name, vram_mb) = gpu_info();
    let info = DeviceInfo {
        gpu_name,
        vram_mb,
        ram_mb: system_ram_mb(),
    };
    if let Ok(conn) = db::open() {
        db::cache_put_best_effort(
            &conn,
            "device",
            "local",
            &serde_json::to_value(&info).unwrap_or_default(),
        );
    }
    info
}

fn system_ram_mb() -> Option<u64> {
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("powershell");
        command.args([
            "-NoProfile",
            "-Command",
            "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = command.output().ok()?;
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse::<u64>()
            .ok()
            .map(|b| b / (1024 * 1024))
    }
    #[cfg(not(windows))]
    {
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = meminfo.lines().next()?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024)
    }
}

/// Basalt packs from the basalt author's Hub namespace, most downloaded
/// first — the station's own "recommended" list, since those are the packs
/// known to run on this engine. Also reports the detected GPU, when any.
#[tauri::command]
pub async fn hf_recommended() -> Result<Recommended, String> {
    let url = format!("{API}?author=jesdga&limit=20&sort=downloads&direction=-1&full=true");
    let arr = fetch_json(&hf_client(), &url).await?;
    let models: Vec<HfModel> = arr
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(parse_model)
                .filter(|m| !m.basalt_files.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let (gpu_name, vram_mb) = gpu_info();
    Ok(Recommended {
        models,
        gpu_name,
        vram_mb,
    })
}

fn gpu_info() -> (Option<String>, Option<u64>) {
    let mut command = std::process::Command::new("nvidia-smi");
    command.args(["--query-gpu=name,memory.total", "--format=csv,noheader"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = command.output();
    let Ok(out) = out else { return (None, None) };
    if !out.status.success() {
        return (None, None);
    }
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let line = stdout.lines().next().unwrap_or_default().to_string();
    let mut parts = line.splitn(2, ',');
    let name = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let vram = parts
        .next()
        .map(str::trim)
        .and_then(|s| s.trim_end_matches(" MiB").parse::<u64>().ok());
    (name, vram)
}

#[tauri::command]
pub async fn hf_detail(id: String) -> Result<HfDetail, String> {
    if let Ok(conn) = db::open() {
        // v2: pre-.basalt-only entries still listed .gguf/.safetensors.
        if let Some(cached) = db::cache_get(&conn, "detail", &format!("v2|{id}"), 3600) {
            if let Ok(detail) = serde_json::from_value::<HfDetail>(cached) {
                return Ok(detail);
            }
        }
    }
    let result = hf_detail_fetch(id).await;
    if let Ok(detail) = &result {
        if let Ok(conn) = db::open() {
            db::cache_put_best_effort(
                &conn,
                "detail",
                &format!("v2|{}", detail.model.id),
                &serde_json::to_value(detail).unwrap_or_default(),
            );
        }
    }
    result
}

async fn hf_detail_fetch(id: String) -> Result<HfDetail, String> {
    if !valid_repo(&id) {
        return Err("invalid model id".into());
    }
    let client = hf_client();
    let meta = fetch_json(&client, &format!("{API}/{id}")).await?;
    let model = parse_model(&meta).ok_or("unexpected model response")?;
    // File sizes from the file tree (list endpoint has neither).
    let tree = fetch_json(&client, &format!("{API}/{id}/tree/main?recursive=true"))
        .await
        .unwrap_or(serde_json::Value::Null);
    let mut files: Vec<HfFile> = Vec::new();
    if let Some(arr) = tree.as_array() {
        for e in arr {
            if e.get("type").and_then(|t| t.as_str()) != Some("file") {
                continue;
            }
            let Some(path) = e.get("path").and_then(|p| p.as_str()) else {
                continue;
            };
            let lower = path.to_lowercase();
            if lower.ends_with(".basalt") {
                files.push(HfFile {
                    name: path.to_string(),
                    size: e.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                    is_basalt: is_basalt(path),
                });
            }
        }
    }
    let total_size: u64 = files.iter().map(|f| f.size).sum();
    // README body as description; best effort — some repos have none.
    // Raw README body (frontmatter stripped) — the frontend renders it
    // as Markdown, so headings/links/tables must survive intact.
    let description = match client
        .get(format!("https://huggingface.co/{id}/raw/main/README.md"))
        .header(reqwest::header::USER_AGENT, "basalt-station")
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
    Ok(HfDetail {
        model,
        files,
        total_size,
        description,
    })
}

/// Strip the YAML frontmatter; keep the Markdown body (capped so a
/// 50 KB README does not flood the detail pane).
fn readme_body(md: &str) -> String {
    let mut body = md;
    if let Some(rest) = body.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            body = &rest[end + 4..];
        }
    }
    body.chars()
        .take(8000)
        .collect::<String>()
        .trim()
        .to_string()
}

// ---------------------------------------------------------------- downloads

type Downloads = Arc<Mutex<HashMap<String, DownloadJob>>>;

fn set_job(map: &Downloads, id: &str, f: impl FnOnce(&mut DownloadJob)) {
    if let Ok(mut guard) = map.lock() {
        if let Some(job) = guard.get_mut(id) {
            f(job);
        }
    }
}

/// Stream `url` to `dest` (via a `.part` file), updating the job's progress.
/// Returns an error on cancel / HTTP failure; the `.part` file is removed.
async fn stream_to_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    map: &Downloads,
    id: &str,
    cancel: &Arc<AtomicBool>,
    paused: &Arc<AtomicBool>,
) -> Result<(), String> {
    let mut resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-station")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let total = resp.content_length().unwrap_or(0);
    if total > 0 {
        set_job(map, id, |j| j.info.total += total);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut got: u64 = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&part);
            return Err("cancelled".into());
        }
        while paused.load(Ordering::Relaxed) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if cancel.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&part);
                return Err("cancelled".into());
            }
        }
        let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? else {
            break;
        };
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&part);
            return Err("cancelled".into());
        }
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        got += chunk.len() as u64;
        set_job(map, id, |j| j.info.downloaded += chunk.len() as u64);
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
    let _ = got;
    Ok(())
}

fn refresh_pack_cache() {
    models::scan_cached(&presets::models_dir(), true);
}

/// Downloads one `.basalt` file. Returns the download id; progress
/// via `list_downloads`.
#[tauri::command]
pub async fn start_download(
    repo: String,
    file: Option<String>,
    state: tauri::State<'_, commands::AppState>,
) -> Result<String, String> {
    if !valid_repo(&repo) {
        return Err("invalid model id".into());
    }
    let Some(f) = &file else {
        return Err("only single .basalt files can be downloaded".into());
    };
    if !valid_file(f) {
        return Err("invalid file name".into());
    }
    let id = format!("{}:{}", repo, f);
    {
        let map = crate::sync::lock(&state.downloads)?;
        if let Some(job) = map.get(&id) {
            if matches!(
                job.info.status.as_str(),
                "downloading" | "converting" | "paused"
            ) {
                return Err("already downloading".into());
            }
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let job = DownloadJob {
        info: DownloadInfo {
            id: id.clone(),
            repo: repo.clone(),
            file: file.clone(),
            downloaded: 0,
            total: 0,
            status: "downloading".into(),
            error: None,
        },
        cancel: cancel.clone(),
        paused: paused.clone(),
    };
    crate::sync::lock(&state.downloads)?.insert(id.clone(), job);
    let map = state.downloads.clone();
    let log_buf = state.log_buf.clone();
    let task_id = id.clone();
    tokio::spawn(async move {
        let result = run_download(&repo, file, &map, &task_id, &cancel, &paused, &log_buf).await;
        match result {
            Ok(()) => {
                set_job(&map, &task_id, |j| j.info.status = "done".into());
            }
            Err(e) if e == "cancelled" => {
                set_job(&map, &task_id, |j| j.info.status = "cancelled".into());
            }
            Err(e) => set_job(&map, &task_id, |j| {
                j.info.status = "error".into();
                j.info.error = Some(e);
            }),
        }
    });
    Ok(id)
}

async fn run_download(
    repo: &str,
    file: Option<String>,
    map: &Downloads,
    id: &str,
    cancel: &Arc<AtomicBool>,
    paused: &Arc<AtomicBool>,
    log_buf: &install::LogBuf,
) -> Result<(), String> {
    let client = hf_client();
    let models_dir = presets::models_dir();
    let Some(f) = file else {
        return Err("only single .basalt files can be downloaded".into());
    };
    if !valid_repo(repo) || !valid_file(&f) {
        return Err("invalid download target".into());
    }
    let dest = models_dir.join(&f);
    stream_to_file(
        &client,
        &resolve_url(repo, &f),
        &dest,
        map,
        id,
        cancel,
        paused,
    )
    .await?;
    install::push_line(log_buf, format!("downloaded {repo}/{f}"));
    refresh_pack_cache();
    Ok(())
}

fn resolve_url(repo: &str, file: &str) -> String {
    format!(
        "https://huggingface.co/{}/resolve/main/{}?download=true",
        encode_path(repo),
        encode_path(file)
    )
}

#[tauri::command]
pub fn list_downloads(
    state: tauri::State<'_, commands::AppState>,
) -> Result<Vec<DownloadInfo>, String> {
    let guard = crate::sync::lock(&state.downloads)?;
    let mut out: Vec<DownloadInfo> = guard.values().map(|j| j.info.clone()).collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

#[tauri::command]
pub fn cancel_download(
    id: String,
    state: tauri::State<'_, commands::AppState>,
) -> Result<(), String> {
    let guard = crate::sync::lock(&state.downloads)?;
    let Some(job) = guard.get(&id) else {
        return Err("unknown download".into());
    };
    job.paused.store(false, Ordering::Relaxed);
    job.cancel.store(true, Ordering::Relaxed);
    Ok(())
}

fn pause_job(job: &mut DownloadJob) -> Result<(), String> {
    if !matches!(job.info.status.as_str(), "downloading" | "converting") {
        return Err("download is not active".into());
    }
    job.paused.store(true, Ordering::Relaxed);
    job.info.status = "paused".into();
    Ok(())
}

fn resume_job(job: &mut DownloadJob) -> Result<(), String> {
    if job.info.status != "paused" {
        return Err("download is not paused".into());
    }
    job.paused.store(false, Ordering::Relaxed);
    job.info.status = "downloading".into();
    job.info.error = None;
    Ok(())
}

#[tauri::command]
pub fn pause_download(
    id: String,
    state: tauri::State<'_, commands::AppState>,
) -> Result<(), String> {
    let mut guard = crate::sync::lock(&state.downloads)?;
    let Some(job) = guard.get_mut(&id) else {
        return Err("unknown download".into());
    };
    pause_job(job)
}

#[tauri::command]
pub fn resume_download(
    id: String,
    state: tauri::State<'_, commands::AppState>,
) -> Result<(), String> {
    let mut guard = crate::sync::lock(&state.downloads)?;
    let Some(job) = guard.get_mut(&id) else {
        return Err("unknown download".into());
    };
    resume_job(job)
}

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
        if let Ok(conn) = db::open() {
            if let Some(row) = db::installed_get(&conn, &pack.file) {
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
                .header(reqwest::header::USER_AGENT, "basalt-station")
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

#[cfg(test)]
mod sync_tests {
    use super::*;

    /// One-off sync of the local packs into station.db. Ignored by
    /// default (hits the network); run with:
    ///   cargo test --lib sync_installed_models_once -- --ignored --nocapture
    #[tokio::test]
    #[ignore]
    async fn sync_installed_models_once() {
        let models = library_scan().await.expect("library_scan");
        for m in &models {
            eprintln!(
                "{} -> {} (update={})",
                m.file,
                m.repo.as_deref().unwrap_or("-"),
                m.update_available
            );
        }
        assert!(!models.is_empty(), "no local packs found");
    }
}

#[cfg(test)]
mod pagination_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn hf_search_paginates_with_cursor() {
        let first = hf_search_fetch(
            "Qwen4".into(),
            "all".into(),
            Some("downloads".into()),
            None,
            Some(3),
        )
        .await
        .unwrap();
        eprintln!(
            "page1: {} models, next_cursor={:?}",
            first.models.len(),
            first.next_cursor
        );
        assert_eq!(first.models.len(), 3);
        let cursor = first.next_cursor.expect("expected a next cursor");
        let second = hf_search_fetch(
            "Qwen4".into(),
            "all".into(),
            Some("downloads".into()),
            Some(cursor),
            Some(3),
        )
        .await
        .unwrap();
        eprintln!(
            "page2: {} models, next_cursor={:?}",
            second.models.len(),
            second.next_cursor
        );
        assert_eq!(second.models.len(), 3);
        let ids1: Vec<_> = first.models.iter().map(|m| &m.id).collect();
        let ids2: Vec<_> = second.models.iter().map(|m| &m.id).collect();
        assert!(
            !ids1.iter().any(|id| ids2.contains(id)),
            "pages overlap: {ids1:?} vs {ids2:?}"
        );
    }
}

#[cfg(test)]
mod debug_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn debug_glimmer_fit() {
        let info = device_info().await;
        eprintln!(
            "device: gpu={:?} vram={:?} ram={:?}",
            info.gpu_name, info.vram_mb, info.ram_mb
        );
        let page = hf_search_fetch(
            "Muse-Glimmer".into(),
            "all".into(),
            Some("relevance".into()),
            None,
            Some(10),
        )
        .await
        .unwrap();
        for m in &page.models {
            eprintln!(
                "{} basalt_files={:?} min_basalt_size={:?}",
                m.id, m.basalt_files, m.min_basalt_size
            );
        }
    }
}

#[cfg(test)]
mod recommended_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn debug_recommended_mode() {
        let page = hf_search_fetch(
            String::new(),
            "recommended".into(),
            Some("relevance".into()),
            None,
            Some(30),
        )
        .await
        .unwrap();
        eprintln!("recommended count: {}", page.models.len());
        for m in &page.models {
            eprintln!("  {} min={:?}", m.id, m.min_basalt_size);
        }
    }
}

#[cfg(test)]
mod cached_search_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn debug_recommended_via_cached_wrapper() {
        let page = hf_search(
            String::new(),
            "recommended".into(),
            Some("relevance".into()),
            None,
            Some(30),
        )
        .await
        .unwrap();
        eprintln!("count: {}", page.models.len());
        for m in &page.models {
            eprintln!("  {} min={:?}", m.id, m.min_basalt_size);
        }
        assert!(page
            .models
            .iter()
            .any(|m| m.id == "jesdga/Muse-Glimmer-1.5-Basalt"));
        assert!(page
            .models
            .iter()
            .any(|m| m.id == "jesdga/Qwen4-35B-A3B-Basalt"));
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn debug_all_mode_fit_badges() {
        let page = hf_search_fetch(
            String::new(),
            "all".into(),
            Some("relevance".into()),
            None,
            Some(30),
        )
        .await
        .unwrap();
        let info = device_info().await;
        let capacity = info
            .vram_mb
            .zip(info.ram_mb)
            .map(|(v, r)| (v + r) * 1024 * 1024)
            .unwrap_or(0);
        eprintln!("capacity={capacity} models={}", page.models.len());
        for m in &page.models {
            eprintln!("  {} basalt_min={:?}", m.id, m.min_basalt_size);
        }
    }
}

#[cfg(test)]
mod pure_tests {
    use super::*;

    #[test]
    fn settings_default_to_checking_for_updates() {
        let settings = AppSettings::default();
        assert!(settings.check_for_updates_on_startup);
        assert!(settings.auto_update_models_on_startup);
        let mut value = serde_json::to_value(settings).expect("settings JSON");
        let object = value.as_object_mut().expect("settings object");
        object.remove("check_for_updates_on_startup");
        object.remove("auto_update_models_on_startup");
        let decoded: AppSettings = serde_json::from_value(value).expect("older settings JSON");
        assert!(decoded.check_for_updates_on_startup);
        assert!(decoded.auto_update_models_on_startup);
    }

    #[test]
    fn parse_model_extracts_fields_and_basalt_files() {
        let v = serde_json::json!({
            "id": "jesdga95/Muse-Glimmer-1.5-30B",
            "author": "jesdga95",
            "downloads": 1200,
            "likes": 42,
            "gated": true,
            "tags": ["text-generation", "basalt"],
            "pipeline_tag": "text-generation",
            "siblings": [
                {"rfilename": "Muse-Glimmer-1.5-30B-NVFP4.basalt"},
                {"rfilename": "README.md"},
                {"rfilename": "model-00001.safetensors"}
            ]
        });
        let m = parse_model(&v).expect("parses");
        assert_eq!(m.name, "Muse-Glimmer-1.5-30B");
        assert_eq!(m.author, "jesdga95");
        assert_eq!(m.basalt_files, vec!["Muse-Glimmer-1.5-30B-NVFP4.basalt"]);
        assert_eq!(m.file_count, 3);
        assert!(m.gated);
        assert_eq!(m.downloads, 1200);
    }

    #[test]
    fn parse_model_rejects_missing_id_and_defaults_rest() {
        assert!(parse_model(&serde_json::json!({"author": "x"})).is_none());
        let m = parse_model(&serde_json::json!({"id": "a/b"})).unwrap();
        assert_eq!(
            (m.author.as_str(), m.downloads, m.likes, m.file_count),
            ("", 0, 0, 0)
        );
        assert!(!m.gated && !m.private);
    }

    #[test]
    fn encode_percent_encodes_non_unreserved() {
        assert_eq!(encode("abc-DEF_123.txt~"), "abc-DEF_123.txt~");
        assert_eq!(encode("a b/c?d"), "a%20b%2Fc%3Fd");
    }

    #[test]
    fn pagination_cursor_is_decoded_before_reencoding() {
        let link =
            "<https://huggingface.co/api/models?limit=30&cursor=abc%2Bdef%3D%3D>; rel=\"next\"";
        let cursor = next_cursor_from_link(link).expect("cursor");
        assert_eq!(cursor, "abc+def==");
        assert_eq!(encode(&cursor), "abc%2Bdef%3D%3D");
    }

    #[test]
    fn is_basalt_and_resolve_url() {
        assert!(is_basalt("x.BASALT"));
        assert!(!is_basalt("x.basalt.zip"));
        assert_eq!(
            resolve_url("a/b", "x.basalt"),
            "https://huggingface.co/a/b/resolve/main/x.basalt?download=true"
        );
        assert_eq!(
            resolve_url("a/b", "folder/x y.basalt"),
            "https://huggingface.co/a/b/resolve/main/folder/x%20y.basalt?download=true"
        );
    }

    #[test]
    fn pause_and_resume_preserve_download_progress() {
        let mut job = DownloadJob {
            info: DownloadInfo {
                id: "owner/model:pack.basalt".into(),
                repo: "owner/model".into(),
                file: Some("pack.basalt".into()),
                downloaded: 123,
                total: 1000,
                status: "downloading".into(),
                error: None,
            },
            cancel: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
        };
        pause_job(&mut job).unwrap();
        assert_eq!(job.info.status, "paused");
        assert!(job.paused.load(Ordering::Relaxed));
        assert_eq!(job.info.downloaded, 123);
        resume_job(&mut job).unwrap();
        assert_eq!(job.info.status, "downloading");
        assert!(!job.paused.load(Ordering::Relaxed));
        assert_eq!(job.info.downloaded, 123);
    }

    #[test]
    fn download_paths_cannot_escape_the_models_directory() {
        assert!(valid_repo("author/model"));
        assert!(!valid_repo("author/model/extra"));
        assert!(!valid_repo("../model"));
        assert!(!valid_repo("author\\model"));
        assert!(valid_file("pack.basalt"));
        assert!(valid_file("nested/pack.basalt"));
        assert!(!valid_file("../pack.basalt"));
        assert!(!valid_file("..\\pack.basalt"));
        assert!(!valid_file("C:\\pack.basalt"));
        assert!(!valid_file("/tmp/pack.basalt"));
        assert!(!valid_file("pack.gguf"));
    }

    #[test]
    fn readme_body_strips_frontmatter_and_caps_length() {
        let md = "---\ntitle: X\n---\n# Hello\n";
        assert_eq!(readme_body(md), "# Hello");
        assert_eq!(readme_body("# Plain"), "# Plain");
        assert!(readme_body(&"x".repeat(9000)).chars().count() == 8000);
    }
}
