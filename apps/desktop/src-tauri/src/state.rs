//! Shared app state, managed by Tauri and handed to every command.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;

use kairo_core::session::State as SessionState;
use kairo_input::HumanWatcher;
use kairo_keys::KeyStore;
use tokio::sync::{oneshot, watch, Mutex};

use crate::settings::Settings;

/// Everything the app keeps in memory while running.
pub struct AppState {
    /// Folder where `settings.json` lives.
    pub config_dir: PathBuf,
    /// Current settings (saved to disk on change).
    pub settings: Mutex<Settings>,
    /// Latest session state (mirrors the agent's state machine, for windows that open mid-run).
    pub status: Mutex<SessionState>,
    /// Kill switch of the task that's running, if any.
    pub run: Mutex<Option<watch::Sender<bool>>>,
    /// What the running task was asked (for "change of plan" by voice).
    pub task: std::sync::Mutex<Option<String>>,
    /// Commands that arrived while a task ran, done one after another.
    pub queue: std::sync::Mutex<VecDeque<String>>,
    /// Open "are you sure?" questions, by id.
    pub confirms: std::sync::Mutex<HashMap<u64, oneshot::Sender<bool>>>,
    /// Next confirmation id.
    pub next_confirm: AtomicU64,
    /// Real mouse/keyboard activity (fed by `kairo-input`'s platform hooks).
    pub human: HumanWatcher,
    /// API key storage (OS keyring).
    pub keys: KeyStore,
    /// The last 30 minutes of tasks (in memory only).
    pub memory: crate::memory::Memory,
}

impl AppState {
    /// Load settings from `config_dir`.
    pub fn load(config_dir: PathBuf) -> std::io::Result<Self> {
        let settings = Settings::load(&config_dir)?;
        Ok(Self {
            config_dir,
            settings: Mutex::new(settings),
            status: Mutex::new(SessionState::Idle),
            run: Mutex::new(None),
            task: std::sync::Mutex::new(None),
            queue: std::sync::Mutex::new(VecDeque::new()),
            confirms: std::sync::Mutex::new(HashMap::new()),
            next_confirm: AtomicU64::new(1),
            human: HumanWatcher::default(),
            keys: KeyStore::default(),
            memory: crate::memory::Memory::default(),
        })
    }
}
