use crate::hf::{encode_path, hf_client, valid_file, valid_repo};
use crate::{commands, install, models, presets};
use serde::Serialize;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Serialize)]
pub struct DownloadInfo {
    pub id: String,
    pub repo: String,
    /// Single `.basalt` file being downloaded.
    pub file: String,
    pub downloaded: u64,
    pub total: u64,
    /// "downloading" | "paused" | "done" | "error" | "cancelled"
    pub status: String,
    pub error: Option<String>,
}

pub struct DownloadJob {
    pub info: DownloadInfo,
    pub cancel: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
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
        .header(reqwest::header::USER_AGENT, "basalt-studio")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    // Xet-backed files redirect to us.aws.cdn.hf.co; the final response
    // usually carries Content-Length, but fall back to the resolver's
    // X-Linked-Size header so the progress bar is not stuck at 0%.
    let total = resp
        .content_length()
        .filter(|len| *len > 0)
        .or_else(|| {
            resp.headers()
                .get("x-linked-size")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok())
                .filter(|size| *size > 0)
        })
        .unwrap_or(0);
    if total > 0 {
        set_job(map, id, |j| j.info.total = total);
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
    file: String,
    state: tauri::State<'_, commands::AppState>,
) -> Result<String, String> {
    if !valid_repo(&repo) {
        return Err("invalid model id".into());
    }
    if !valid_file(&file) {
        return Err("invalid file name".into());
    }
    let id = format!("{}:{}", repo, file);
    {
        let map = crate::sync::lock(&state.downloads)?;
        if let Some(job) = map.get(&id) {
            if matches!(job.info.status.as_str(), "downloading" | "paused") {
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
    file: String,
    map: &Downloads,
    id: &str,
    cancel: &Arc<AtomicBool>,
    paused: &Arc<AtomicBool>,
    log_buf: &install::LogBuf,
) -> Result<(), String> {
    let client = hf_client();
    let models_dir = presets::models_dir();
    if !valid_repo(repo) || !valid_file(&file) {
        return Err("invalid download target".into());
    }
    let dest = models_dir.join(&file);
    stream_to_file(
        &client,
        &resolve_url(repo, &file),
        &dest,
        map,
        id,
        cancel,
        paused,
    )
    .await?;
    install::push_line(log_buf, format!("downloaded {repo}/{file}"));
    refresh_pack_cache();
    Ok(())
}

pub(crate) fn resolve_url(repo: &str, file: &str) -> String {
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

pub(crate) fn pause_job(job: &mut DownloadJob) -> Result<(), String> {
    if job.info.status != "downloading" {
        return Err("download is not active".into());
    }
    job.paused.store(true, Ordering::Relaxed);
    job.info.status = "paused".into();
    Ok(())
}

pub(crate) fn resume_job(job: &mut DownloadJob) -> Result<(), String> {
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
