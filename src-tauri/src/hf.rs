//! Hugging Face model browser: search the HF Hub API, fetch model details,
//! and download `.basalt` packs into `models/`. Only repositories that ship
//! a `.basalt` pack are shown.

use crate::db;
use serde::Serialize;

pub(crate) const API: &str = "https://huggingface.co/api/models";
pub(crate) const HF_API_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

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

fn is_basalt(name: &str) -> bool {
    name.to_lowercase().ends_with(".basalt")
}

fn valid_repo_part(part: &str) -> bool {
    crate::validation::valid_repo_part(part)
}

pub(crate) fn valid_repo(repo: &str) -> bool {
    crate::validation::valid_repo(repo)
}

pub(crate) fn valid_file(file: &str) -> bool {
    crate::validation::valid_basalt_path(file)
}

pub(crate) fn encode_path(path: &str) -> String {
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

pub(crate) fn encode(s: &str) -> String {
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
    let mut builder =
        reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(10));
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

pub(crate) fn hf_client() -> reqwest::Client {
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

/// Non-secret user settings are persisted in `studio.db`; the token is kept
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
        .header(reqwest::header::USER_AGENT, "basalt-studio")
        .timeout(HF_API_TIMEOUT)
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

pub(crate) async fn fetch_json(
    client: &reqwest::Client,
    url: &str,
) -> Result<serde_json::Value, String> {
    client
        .get(url)
        .header(reqwest::header::USER_AGENT, "basalt-studio")
        .timeout(HF_API_TIMEOUT)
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
        .timeout(HF_API_TIMEOUT)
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
    Ok(HfDetail {
        model,
        files,
        total_size,
        description,
    })
}

/// Strip the YAML frontmatter; keep the Markdown body (capped so a
/// 50 KB README does not flood the detail pane).
pub(crate) fn readme_body(md: &str) -> String {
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

#[cfg(test)]
mod sync_tests {
    use crate::hf_library::library_scan;

    /// One-off sync of the local packs into studio.db. Ignored by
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
    use crate::hf_downloads::{pause_job, resolve_url, resume_job, DownloadInfo, DownloadJob};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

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
                file: "pack.basalt".into(),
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
