//! 自动更新（Gitee 发行版，无服务端）
//!
//! 原则（与项目调性一致）：
//!   - 不做静默安装——下载的安装包由用户手动点击"立即安装"拉起向导（知情式更新，
//!     避免"后台悄悄执行 exe"的杀软误报动作）
//!   - 启动自动检查默认关闭（项目主打纯本地不联网），设置面板可开
//!
//! 数据源：Gitee 公开 API `releases/latest`（匿名）；安装包从发行版附件直链流式
//! 下载到 %TEMP%，进度经事件推送前端；size 校验防下载中断。

use serde::Serialize;
use tauri::Emitter;

const RELEASE_API: &str = "https://gitee.com/api/v5/repos/wyler_admin/pixlens/releases/latest";
const UA: &str = "PixLens-Updater";

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// 当前运行版本
    pub current: String,
    /// 最新版本（None = 已是最新）
    pub latest: Option<String>,
    /// 发行说明（release body 原文）
    pub notes: Option<String>,
    /// 安装包直链
    pub download_url: Option<String>,
    /// 安装包字节数（size 校验用）
    pub size: Option<u64>,
}

fn agent() -> ureq::Agent {
    use std::sync::Arc;
    // ureq 的 native-tls 必须显式挂载（快捷调用不自动启用）——schannel 系统证书，包体增量最小
    let connector: Arc<ureq::native_tls::TlsConnector> =
        Arc::new(ureq::native_tls::TlsConnector::new().expect("TLS 初始化失败"));
    ureq::AgentBuilder::new()
        .tls_connector(connector)
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout_read(std::time::Duration::from_secs(60))
        .user_agent(UA)
        .build()
}

/// "v1.4.2" / "1.4.2" → [1,4,2]（只取数字段，忽略后缀）
fn parse_ver(s: &str) -> Vec<u32> {
    let s = s.trim().trim_start_matches('v');
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .take(3)
        .collect()
}

fn ver_newer(latest: &str, current: &str) -> bool {
    let (l, c) = (parse_ver(latest), parse_ver(current));
    for i in 0..3 {
        let lv = l.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if lv != cv {
            return lv > cv;
        }
    }
    false
}

fn http_get(url: &str) -> Result<ureq::Response, String> {
    agent()
        .get(url)
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, resp) => {
                let body = resp.into_string().unwrap_or_default();
                format!("HTTP {code}: {}", body.chars().take(200).collect::<String>())
            }
            other => format!("网络错误: {other}"),
        })
}

fn http_get_string(url: &str) -> Result<String, String> {
    http_get(url)?.into_string().map_err(|e| format!("读取响应失败: {e}"))
}

#[tauri::command]
pub fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub fn check_update(app: tauri::AppHandle) -> Result<UpdateCheck, String> {
    fetch_latest(&app.package_info().version.to_string())
}

/// 查询 Gitee 最新发行版并与 current 比较（无新版时 latest=None）
fn fetch_latest(current: &str) -> Result<UpdateCheck, String> {
    let mut out = UpdateCheck {
        current: current.to_string(),
        latest: None,
        notes: None,
        download_url: None,
        size: None,
    };

    let body = http_get_string(RELEASE_API)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("响应解析失败: {e}"))?;
    let tag = v["tag_name"].as_str().unwrap_or_default().to_string();
    if tag.is_empty() {
        return Err("发行版数据缺失 tag_name".into());
    }
    if !ver_newer(&tag, current) {
        return Ok(out); // 已是最新
    }
    out.latest = Some(tag.trim_start_matches('v').to_string());
    out.notes = v["body"].as_str().map(|s| s.to_string());

    // 找安装包附件（PixLens_x.y.z_x64-setup.exe）；兼容 assets 为数组或 {list:[...]}
    let assets = match v["assets"].as_array() {
        Some(arr) => Some(arr.clone()),
        None => v["assets"]["list"].as_array().cloned(),
    };
    if let Some(arr) = assets {
        for a in &arr {
            let name = a["name"].as_str().unwrap_or_default();
            if name.starts_with("PixLens_") && name.ends_with("_x64-setup.exe") {
                out.download_url = a["browser_download_url"].as_str().map(String::from);
                out.size = a["size"].as_u64();
                break;
            }
        }
    }
    if out.download_url.is_none() {
        return Err("最新发行版没有安装包附件".into());
    }
    Ok(out)
}

/// 流式下载安装包到 %TEMP%，进度经 "update-progress" 事件推送；返回本地文件路径
#[tauri::command]
pub fn download_update(
    app: tauri::AppHandle,
    url: String,
    size: u64,
    version: String,
) -> Result<String, String> {
    let tmp = std::env::temp_dir().join(format!("PixLens_{version}_x64-setup.exe"));
    let on_progress = move |pct: f64| {
        let _ = app.emit(
            "update-progress",
            serde_json::json!({ "pct": pct }),
        );
    };
    download_to(&url, size, &tmp, &on_progress)?;
    Ok(tmp.to_string_lossy().into_owned())
}

/// 下载到指定路径：Content-Length 校验完整性；进度回调（百分比）
fn download_to(
    url: &str,
    fallback_size: u64,
    tmp: &std::path::Path,
    on_progress: &dyn Fn(f64),
) -> Result<(), String> {
    use std::io::{Read, Write};

    let resp = http_get(url)?;
    let total = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(fallback_size);

    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(tmp).map_err(|e| format!("创建文件失败: {e}"))?;
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_emit = 0f64;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("下载中断: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| format!("写入失败: {e}"))?;
        downloaded += n as u64;
        let pct = if total > 0 { downloaded as f64 / total as f64 * 100.0 } else { 0.0 };
        if pct - last_emit >= 2.0 || pct >= 100.0 {
            last_emit = pct;
            on_progress(pct);
        }
    }
    file.flush().ok();
    drop(file);

    if total > 0 && downloaded != total {
        let _ = std::fs::remove_file(tmp);
        return Err(format!("下载不完整（{downloaded}/{total} 字节），请重试"));
    }
    on_progress(100.0);
    Ok(())
}

/// 拉起安装向导（安装器自带 taskkill 旧进程钩子），随后退出本应用
#[tauri::command]
pub fn install_update(app: tauri::AppHandle, path: String) -> Result<(), String> {
    if !std::path::Path::new(&path).exists() {
        return Err("安装包不存在（可能已被清理），请重新下载".into());
    }
    std::process::Command::new(&path)
        .spawn()
        .map_err(|e| format!("启动安装器失败: {e}"))?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(ver_newer("v1.5.0", "1.4.2"));
        assert!(ver_newer("v1.10.0", "1.9.9")); // 逐段数值比较，非字符串
        assert!(ver_newer("2.0", "1.99.99"));
        assert!(!ver_newer("v1.4.2", "1.4.2"));
        assert!(!ver_newer("v1.4.1", "1.4.2"));
        assert!(!ver_newer("1.4", "1.4.2")); // 缺段按 0 补
    }

    /// 真实网络探针：Gitee latest 可达且结构完整（cargo test -- --ignored）
    #[test]
    #[ignore]
    fn live_check() {
        let r = fetch_latest("0.0.0").expect("检查失败");
        println!("latest={:?} url={:?}", r.latest, r.download_url);
        assert!(r.latest.is_some(), "应有最新发行版");
        assert!(r.download_url.is_some());
    }

    /// 探针：dump Gitee latest 的 assets 结构（确认 size 字段路径）
    #[test]
    #[ignore]
    fn probe_assets_shape() {
        let body = http_get_string(RELEASE_API).expect("请求失败");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        let a = &v["assets"];
        if let Some(arr) = a.as_array() {
            println!("assets: array, {} items", arr.len());
            for it in arr {
                println!("  name={} size={} url_ok={}", it["name"], it["size"], it["browser_download_url"].is_string());
            }
        } else if let Some(o) = a.as_object() {
            println!("assets: object keys={:?}", o.keys().collect::<Vec<_>>());
            if let Some(list) = o.get("list").and_then(|x| x.as_array()) {
                for it in list {
                    println!("  name={} size={} url_ok={}", it["name"], it["size"], it["browser_download_url"].is_string());
                }
            }
        } else {
            println!("assets: null");
        }
    }

    /// 真实下载探针：完整下载安装包到 %TEMP% 并校验 Content-Length（cargo test -- --ignored）
    #[test]
    #[ignore]
    fn live_download() {
        let r = fetch_latest("0.0.0").expect("检查失败");
        let url = r.download_url.expect("无下载链接");
        let tmp = std::env::temp_dir().join("pixlens_live_download_test.exe");
        download_to(&url, r.size.unwrap_or(0), &tmp, &|pct| {
            if pct as u32 % 20 == 0 {
                println!("  {pct:.0}%");
            }
        })
        .expect("下载失败");
        let sz = std::fs::metadata(&tmp).unwrap().len();
        println!("downloaded {} bytes -> {}", sz, tmp.display());
        assert!(sz > 1_000_000, "安装包体积异常");
        let _ = std::fs::remove_file(&tmp);
    }
}
