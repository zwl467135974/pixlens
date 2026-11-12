//! 应用设置（doc/05 M7：缓存上限 256MB~8GB、默认排序、主题）
//!
//! 持久化于 %APPDATA%\com.pixlens.app\settings.json；缓存上限经原子量即时生效。

use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use tauri::Manager;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 缩略图/预览磁盘缓存上限（MB），256..8192
    pub cache_limit_mb: u32,
    /// name | mtime | size | type
    pub default_sort: String,
    /// dark | light
    pub theme: String,
    /// 窗口几何（Rust 侧维护，set_settings 合并保留）
    pub window: Option<crate::window_state::WindowGeom>,
    /// 上次浏览的文件夹（启动恢复；旧字段，新字段 last_folders 优先）
    pub last_folder: Option<String>,
    /// 上次的工作集（多文件夹合并浏览；启动按序恢复）
    pub last_folders: Vec<String>,
    /// Explorer 缓存提示横幅已展示过（每台机器一次；旧文件装完不重试是缓存特性）
    pub thumb_hint_shown: bool,
    /// 缩略图尺寸（px，96..=512；网格浏览密度个人习惯）
    pub tile_size: u32,
    /// 用户在 PixLens 内为文件夹选的排序（freshest-wins 与 Explorer 记忆合并）
    pub folder_sorts: std::collections::HashMap<String, crate::folderview::FolderSortMem>,
    /// 启动时自动检查更新（默认关——项目主打纯本地不联网，联网须用户授权）
    pub auto_check_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cache_limit_mb: 1024,
            default_sort: "name".into(),
            theme: "dark".into(),
            window: None,
            last_folder: None,
            last_folders: Vec::new(),
            thumb_hint_shown: false,
            tile_size: 160,
            folder_sorts: std::collections::HashMap::new(),
            auto_check_update: false,
        }
    }
}

fn settings_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("settings.json"))
}

pub fn load(app: &tauri::AppHandle) -> Settings {
    let Some(p) = settings_path(app) else { return Settings::default() };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub(crate) fn save(app: &tauri::AppHandle, s: &Settings) -> Result<(), String> {
    let Some(p) = settings_path(app) else { return Err("配置目录不可用".into()) };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(p, json).map_err(|e| e.to_string())
}

fn validate(s: &Settings) -> Result<(), String> {
    if !(256..=8192).contains(&s.cache_limit_mb) {
        return Err("缓存上限需在 256~8192 MB 之间".into());
    }
    if !["name", "mtime", "size", "type", "folder"].contains(&s.default_sort.as_str()) {
        return Err("排序键非法".into());
    }
    if !["dark", "light"].contains(&s.theme.as_str()) {
        return Err("主题非法".into());
    }
    if !(96..=512).contains(&s.tile_size) {
        return Err("缩略图尺寸需在 96~512 之间".into());
    }
    Ok(())
}

/// 记住缩略图尺寸（滑块/Ctrl+滚轮改的浏览密度；轻量落盘不触发缓存淘汰）
#[tauri::command]
pub fn remember_tile_size(app: tauri::AppHandle, size: u32) {
    if !(96..=512).contains(&size) {
        return;
    }
    let mut s = load(&app);
    if s.tile_size != size {
        s.tile_size = size;
        let _ = save(&app, &s);
    }
}

#[tauri::command]
pub fn get_settings(app: tauri::AppHandle) -> Settings {
    load(&app)
}

/// 记住上次浏览的文件夹（openFolder 时调用；变化才写盘）
#[tauri::command]
pub fn remember_folder(app: tauri::AppHandle, path: String) {
    let mut s = load(&app);
    if s.last_folder.as_deref() != Some(path.as_str()) {
        s.last_folder = Some(path);
        let _ = save(&app, &s);
    }
}

/// 记住工作集（多文件夹合并浏览；单文件夹工作集亦然）
#[tauri::command]
pub fn remember_workset(app: tauri::AppHandle, paths: Vec<String>) {
    let mut s = load(&app);
    if s.last_folders != paths {
        s.last_folder = paths.first().cloned(); // 同步旧字段（兼容旧逻辑读取）
        s.last_folders = paths;
        let _ = save(&app, &s);
    }
}

/// Explorer 缓存提示横幅已读（用户点"知道了"；每台机器只展示一次）
#[tauri::command]
pub fn mark_thumb_hint_shown(app: tauri::AppHandle) {
    let mut s = load(&app);
    if !s.thumb_hint_shown {
        s.thumb_hint_shown = true;
        let _ = save(&app, &s);
    }
}

/// 记住用户在 PixLens 内为某文件夹选的排序（与 Explorer 记忆 freshest-wins 合并，上限 100 个）
#[tauri::command]
pub fn remember_folder_sort(app: tauri::AppHandle, path: String, key: String, dir: i32) {
    if !["name", "mtime", "size", "type"].contains(&key.as_str()) || (dir != 1 && dir != -1) {
        return;
    }
    let mut s = load(&app);
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    s.folder_sorts.insert(
        path,
        crate::folderview::FolderSortMem { key, dir, at },
    );
    // 超上限淘汰最旧的
    if s.folder_sorts.len() > 100 {
        let oldest = s
            .folder_sorts
            .iter()
            .min_by_key(|(_, m)| m.at)
            .map(|(p, _)| p.clone());
        if let Some(p) = oldest {
            s.folder_sorts.remove(&p);
        }
    }
    let _ = save(&app, &s);
}

/// 应用设置并即时生效（缓存上限原子更新 + 触发 LRU 淘汰），返回当前缓存占用 MB。
/// 窗口几何/上次文件夹由 Rust 侧维护——前端传入的值不采纳，保留盘上现值。
#[tauri::command]
pub fn set_settings(app: tauri::AppHandle, state: tauri::State<crate::AppState>, settings: Settings) -> Result<f64, String> {
    validate(&settings)?;
    let mut merged = load(&app);
    merged.cache_limit_mb = settings.cache_limit_mb;
    merged.default_sort = settings.default_sort;
    merged.theme = settings.theme;
    merged.auto_check_update = settings.auto_check_update;
    // tile_size 不在此处合并：单一写入口是 remember_tile_size（避免旧值覆盖滚轮/滑块的修改）
    let limit = merged.cache_limit_mb as u64 * 1024 * 1024;
    state.thumb.max_cache_bytes.store(limit, Ordering::Relaxed);
    save(&app, &merged)?;
    let dir = state.thumb.cache_dir.clone();
    crate::thumb::evict_if_needed(&dir, limit);
    Ok(dir_size_mb(&dir))
}

fn dir_size_mb(dir: &std::path::Path) -> f64 {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                .sum::<u64>() as f64 / 1_048_576.0
        })
        .unwrap_or(0.0)
}
