//! The **speech model** for voice on this computer: download it once, check
//! it, keep it loaded.
//!
//! The file comes from the pinned address in `kairo_audio::stt::MODELS`, is
//! written as `<name>.part`, checked against its SHA-256, and only then
//! renamed into place. A file that fails the check is deleted.
//! Models live in the app's data folder, under `models/`:
//! - Linux: `~/.local/share/dev.kairo.desktop/models/`
//! - Windows: `%APPDATA%\dev.kairo.desktop\models\`

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use kairo_audio::stt::{self, LocalStt, ModelInfo};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;

/// Event: download progress (payload [`Progress`]).
pub const PROGRESS_EVENT: &str = "voice://model-progress";

/// Payload of [`PROGRESS_EVENT`].
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    /// Model id.
    pub id: String,
    /// Bytes so far.
    pub done: u64,
    /// Bytes in all.
    pub total: u64,
    /// Finished and checked.
    pub finished: bool,
    /// What went wrong, if it stopped.
    pub error: Option<String>,
}

/// One model as the Settings window shows it.
#[derive(Debug, Clone, Serialize)]
pub struct ModelStatus {
    /// "base", "small", …
    pub id: &'static str,
    /// "Base · 60 MB · fast".
    pub label: &'static str,
    /// Already downloaded.
    pub downloaded: bool,
}

fn dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("models"))
        .map_err(|e| format!("no data folder: {e}"))
}

/// Where model `m` lives (whether or not it's there yet).
pub fn path(app: &AppHandle, m: &ModelInfo) -> Result<PathBuf, String> {
    Ok(dir(app)?.join(m.file))
}

/// Every model and whether it's on disk.
pub fn status(app: &AppHandle) -> Vec<ModelStatus> {
    stt::MODELS
        .iter()
        .map(|m| ModelStatus {
            id: m.id,
            label: m.label,
            downloaded: path(app, m).is_ok_and(|p| p.is_file()),
        })
        .collect()
}

/// Download model `id`, reporting progress. Only one download runs at a time.
pub async fn download(app: &AppHandle, id: &str) -> Result<(), String> {
    static BUSY: Mutex<bool> = Mutex::new(false);
    let m = stt::model(id).ok_or_else(|| format!("unknown speech model {id:?}"))?;
    {
        let mut busy = BUSY.lock().expect("download flag");
        if *busy {
            return Err("a speech model is already downloading".into());
        }
        *busy = true;
    }
    let result = fetch(app, m).await;
    *BUSY.lock().expect("download flag") = false;
    let _ = app.emit(
        PROGRESS_EVENT,
        Progress {
            id: m.id.into(),
            done: if result.is_ok() { m.bytes } else { 0 },
            total: m.bytes,
            finished: result.is_ok(),
            error: result.as_ref().err().cloned(),
        },
    );
    result
}

async fn fetch(app: &AppHandle, m: &ModelInfo) -> Result<(), String> {
    let final_path = path(app, m)?;
    if final_path.is_file() {
        return Ok(());
    }
    let folder = dir(app)?;
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|e| format!("could not create {}: {e}", folder.display()))?;
    let part = folder.join(format!("{}.part", m.file));
    tracing::info!(model = m.id, bytes = m.bytes, "downloading speech model");

    let client = reqwest::Client::builder()
        .user_agent(concat!("kairo/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let mut resp = client
        .get(m.url)
        .send()
        .await
        .map_err(|e| format!("could not reach Hugging Face: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "the download failed (HTTP {})",
            resp.status().as_u16()
        ));
    }
    let total = resp.content_length().unwrap_or(m.bytes);
    let mut file = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("could not write {}: {e}", part.display()))?;
    let mut hash = Sha256::new();
    let mut done = 0u64;
    let mut last_report = 0u64;
    let written: Result<(), String> = async {
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("the download stopped: {e}"))?
        {
            hash.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|e| format!("could not save the model (disk full?): {e}"))?;
            done += chunk.len() as u64;
            if done - last_report >= 1 << 20 {
                last_report = done;
                let _ = app.emit(
                    PROGRESS_EVENT,
                    Progress {
                        id: m.id.into(),
                        done,
                        total,
                        finished: false,
                        error: None,
                    },
                );
            }
        }
        file.flush().await.map_err(|e| e.to_string())?;
        Ok(())
    }
    .await;
    drop(file);
    let checked = written.and_then(|()| {
        let got = hex::encode(hash.finalize());
        if got == m.sha256 {
            Ok(())
        } else {
            Err(
                "the downloaded model didn't match its checksum, so it was deleted. Try again."
                    .into(),
            )
        }
    });
    if let Err(e) = checked {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    tokio::fs::rename(&part, &final_path)
        .await
        .map_err(|e| format!("could not finish saving the model: {e}"))?;
    tracing::info!(model = m.id, "speech model ready");
    Ok(())
}

/// The loaded model, kept between sentences (loading takes a moment).
static LOADED: Mutex<Option<(PathBuf, Arc<LocalStt>)>> = Mutex::new(None);

/// Load model `id` (or reuse it). Blocking: call from a worker thread.
pub fn load(app: &AppHandle, id: &str) -> Result<Arc<LocalStt>, String> {
    let m = stt::model(id).ok_or_else(|| format!("unknown speech model {id:?}"))?;
    let p = path(app, m)?;
    if !p.is_file() {
        return Err(format!(
            "Voice on this computer needs its speech model ({}). Download it in Settings → Voice.",
            m.label
        ));
    }
    let mut g = LOADED.lock().expect("speech model");
    if let Some((loaded, stt)) = g.as_ref() {
        if loaded == &p {
            return Ok(stt.clone());
        }
    }
    let t = std::time::Instant::now();
    let stt = Arc::new(LocalStt::load(&p, m).map_err(|e| e.to_string())?);
    tracing::info!(
        model = m.id,
        ms = t.elapsed().as_millis() as u64,
        "speech model loaded"
    );
    *g = Some((p, stt.clone()));
    Ok(stt)
}
