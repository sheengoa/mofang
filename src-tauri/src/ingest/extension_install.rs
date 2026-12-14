//! 浏览器扩展安装引导的文件侧（2026-12-13）：扩展产物随安装包落地，设置页
//! 的安装引导让用户在「加载已解压的扩展」里直接选它。
//!
//! 背景：此前插件只以 zip 挂在 GitHub Release——装了安装包的用户在应用内
//! 与官网都找不到插件包，只有翻 README 才知道去哪拿。现扩展产物由
//! scripts/build-extension.mjs 镜像到 src-tauri/resources/extension/，经
//! tauri.conf.json `bundle.resources` 落到安装目录 `extension/`（ffmpeg 同一
//! 先例）。
//!
//! 目录解析（[`resolve_blocking`]）：
//! - 常规安装（NSIS / MSI / deb）：安装目录即稳定路径，直接用；
//! - AppImage：资源目录在每次启动都不同的临时挂载点（`/tmp/.mount_*`）下，
//!   而浏览器记住的是绝对路径——直接指过去，下次开机插件即坏。落一份到
//!   应用数据目录，随包内容变了才重新同步（[`sync_dir`]）；
//! - 开发构建：落位目录可能只有占位文件，回退仓库内 tsc 直出的
//!   `extension/dist`。
//!
//! 命令壳一律 async + spawn_blocking（架构守卫规则 32）：同步命令跑在 UI
//! 线程，目录比对 / 复制会卡住窗口拖拽与全部 IPC。

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, Runtime};

/// 扩展目录里必然存在的清单文件：以此判定目录是「完整的扩展」而非只有
/// 占位文件的空壳。
const MANIFEST: &str = "manifest.json";
/// AppImage 同步目标在应用数据目录下的子目录名。
const APPIMAGE_DIR: &str = "browser-extension";

/// 可供「加载已解压的扩展」直接选中的目录（设置页安装引导展示与打开）。
#[tauri::command]
pub async fn get_extension_dir(app: AppHandle) -> Result<String, String> {
    tokio::task::spawn_blocking(move || resolve_blocking(&app))
        .await
        .map_err(|e| format!("extension dir task join: {e}"))?
        .map(|path| path.to_string_lossy().into_owned())
}

/// 在系统文件管理器中打开插件目录。
#[tauri::command]
pub async fn open_extension_dir(app: AppHandle) -> Result<(), String> {
    tokio::task::spawn_blocking(move || open_dir_blocking(&app))
        .await
        .map_err(|e| format!("extension dir task join: {e}"))?
}

pub(crate) fn resolve_blocking<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let bundled = bundled_dir(app)
        .ok_or_else(|| "安装包内未找到浏览器插件目录，请重新安装墨坊".to_string())?;
    if std::env::var_os("APPIMAGE").is_some() {
        let target = crate::infra::app_dirs::data_dir(app)?.join(APPIMAGE_DIR);
        sync_dir(&bundled, &target)?;
        return Ok(target);
    }
    Ok(bundled)
}

/// 随包目录优先；开发构建（落位目录只有占位文件时）回退仓库内 tsc 直出
/// 的 extension/dist。
fn bundled_dir<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let packaged = app.path().resource_dir().ok().map(|dir| dir.join("extension"));
    pick_extension_dir(packaged.into_iter().chain(dev_dir()))
}

fn pick_extension_dir(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|dir| is_extension_dir(dir))
}

fn is_extension_dir(dir: &Path) -> bool {
    dir.join(MANIFEST).is_file()
}

/// 仓库内 tsc 直出的开发产物：仅调试构建编入——发布二进制不携带构建机
/// 路径，用户机器上该路径也不存在。
#[cfg(debug_assertions)]
fn dev_dir() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("extension")
        .join("dist");
    is_extension_dir(&dir).then_some(dir)
}

#[cfg(not(debug_assertions))]
fn dev_dir() -> Option<PathBuf> {
    None
}

fn open_dir_blocking<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let dir = resolve_blocking(app)?;

    #[cfg(target_os = "windows")]
    return std::process::Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开插件目录失败：{e}"));

    #[cfg(target_os = "macos")]
    return std::process::Command::new("open")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开插件目录失败：{e}"));

    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("打开插件目录失败：{e}"));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err("当前系统不支持打开插件目录".to_string())
}

/// 把 `source` 镜像成 `target`，内容已一致则不动。先拷到同级暂存目录再换名
/// 顶替：浏览器正加载着旧目录时不会读到拷了一半的状态；整目录交换也保证
/// 上一版多出来的文件不残留。顶替失败时把旧目录原样换回，下次再试。
fn sync_dir(source: &Path, target: &Path) -> Result<(), String> {
    if trees_equal(source, target) {
        return Ok(());
    }
    let invalid = || format!("插件目录路径异常：{}", target.display());
    let parent = target.parent().ok_or_else(|| invalid())?;
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("创建插件目录失败：{e}"))?;
    let staging = parent.join(format!(".{name}.new"));
    let retired = parent.join(format!(".{name}.old"));
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::remove_dir_all(&retired);
    copy_tree(source, &staging)?;
    if target.exists() {
        std::fs::rename(target, &retired).map_err(|e| format!("更新插件目录失败：{e}"))?;
    }
    if let Err(error) = std::fs::rename(&staging, target) {
        if retired.exists() {
            let _ = std::fs::rename(&retired, target);
        }
        return Err(format!("更新插件目录失败：{error}"));
    }
    let _ = std::fs::remove_dir_all(&retired);
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("创建插件目录失败：{e}"))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("读取插件目录失败：{e}"))? {
        let entry = entry.map_err(|e| format!("读取插件目录失败：{e}"))?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        if source.is_dir() {
            copy_tree(&source, &target)?;
        } else if source.is_file() {
            std::fs::copy(&source, &target).map_err(|e| format!("复制插件目录失败：{e}"))?;
        }
    }
    Ok(())
}

/// 目录内容指纹：全部常规文件的「相对路径 + 字节」按路径排序。扩展体积
/// 只有几十 KB，整读比维护「上次同步的版本号」标记可靠——版本号漏改
/// 也不会漏同步。
type Fingerprint = Vec<(PathBuf, Vec<u8>)>;

fn fingerprint(dir: &Path) -> std::io::Result<Fingerprint> {
    let mut files = Vec::new();
    collect_files(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(files)
}

fn collect_files(root: &Path, dir: &Path, out: &mut Fingerprint) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(std::io::Error::other)?
                .to_path_buf();
            out.push((relative, std::fs::read(&path)?));
        }
    }
    Ok(())
}

/// 任一侧读不出来（目标尚不存在、权限不足）都按「不一致」处理：宁可多
/// 拷一次，不可漏同步。
fn trees_equal(left: &Path, right: &Path) -> bool {
    match (fingerprint(left), fingerprint(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_extension_dir, pick_extension_dir, sync_dir, trees_equal};
    use std::path::{Path, PathBuf};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mofang-ext-install-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// 一份迷你扩展：清单 + 嵌套目录下两个文件。
    fn sample(root: &Path, version: &str) {
        write(root, "manifest.json", format!("{{\"version\":\"{version}\"}}").as_bytes());
        write(root, "lib/api.js", b"export const api = 1;");
        write(root, "_locales/zh_CN/messages.json", b"{}");
    }

    /// 候选目录必须带 manifest.json；落位目录只有占位文件时回退到下一个
    /// 候选，全不合格则 None（前端据此提示重新安装——不提供下载入口）。
    #[test]
    fn pick_requires_manifest_and_falls_back_in_order() {
        let root = temp_dir("pick");
        let placeholder_only = root.join("placeholder-only");
        write(&placeholder_only, ".gitignore", b"*\n");
        let complete = root.join("complete");
        sample(&complete, "0.2.1");

        assert!(!is_extension_dir(&placeholder_only), "只有占位文件的目录不是可加载的扩展");
        assert!(is_extension_dir(&complete));
        assert_eq!(
            pick_extension_dir([placeholder_only.clone(), complete.clone()]),
            Some(complete.clone()),
            "落位目录是空壳时应回退到下一个候选"
        );
        assert_eq!(pick_extension_dir([root.join("missing"), placeholder_only]), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 内容比对与建目录的先后顺序无关，但对内容敏感；目标不存在按不一致。
    #[test]
    fn trees_equal_ignores_creation_order_but_not_content() {
        let root = temp_dir("equal");
        let (left, right) = (root.join("left"), root.join("right"));
        sample(&left, "0.2.1");
        // 反序写入同一批文件。
        write(&right, "_locales/zh_CN/messages.json", b"{}");
        write(&right, "lib/api.js", b"export const api = 1;");
        write(&right, "manifest.json", b"{\"version\":\"0.2.1\"}");

        assert!(trees_equal(&left, &right));
        assert!(!trees_equal(&left, &root.join("missing")));
        write(&right, "lib/api.js", b"export const api = 2;");
        assert!(!trees_equal(&left, &right));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 同步：首拷完整（含嵌套）→ 内容一致不重写 → 源变了整目录顶替、
    /// 被删的文件不残留 → 目标被外部改动也纠正回来 → 暂存目录不残留。
    #[test]
    fn sync_copies_then_rewrites_only_when_content_differs() {
        let root = temp_dir("sync");
        let (source, target) = (root.join("source"), root.join("data").join(super::APPIMAGE_DIR));
        sample(&source, "0.2.1");

        sync_dir(&source, &target).unwrap();
        assert!(trees_equal(&source, &target), "首次同步应完整拷贝含嵌套目录");

        let before = std::fs::metadata(&target).unwrap().modified().unwrap();
        sync_dir(&source, &target).unwrap();
        assert_eq!(
            std::fs::metadata(&target).unwrap().modified().unwrap(),
            before,
            "内容一致时不应重写目标"
        );

        write(&source, "manifest.json", b"{\"version\":\"0.2.2\"}");
        std::fs::remove_file(source.join("lib/api.js")).unwrap();
        sync_dir(&source, &target).unwrap();
        assert_eq!(
            std::fs::read(target.join("manifest.json")).unwrap(),
            b"{\"version\":\"0.2.2\"}",
            "源更新后目标应跟上"
        );
        assert!(!target.join("lib/api.js").exists(), "上一版多出来的文件不得残留");

        write(&target, "stale.txt", b"stale");
        sync_dir(&source, &target).unwrap();
        assert!(!target.join("stale.txt").exists(), "目标被外部改动后应纠正成与源一致");
        assert!(trees_equal(&source, &target));

        let leftovers: Vec<String> = std::fs::read_dir(target.parent().unwrap())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "换名顶替用的暂存目录不应残留：{leftovers:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
