//! 重复图片检测（2026-12-04）：资源域图片逐张建感知哈希（pHash 家族，
//! 选 Gradient/dHash——Czkawka 同款 `image_hasher` crate，纯 Rust 无系统
//! 依赖），8x8 = 64-bit，两两 hamming 距离聚类出「重复/相似」组；审查
//! 对话框按组删除多余（入回收站可还原）。定位与 OCR 同款：纯本地零上传、
//! 后台增量回填不挂事件钩子。
//!
//! 回填与 ocr.rs 同一生命周期骨架（状态机 0/1/2、启动延迟 10s、批间休眠
//! 兼作新增图片拾取、60s 新文件窗口防「写一半误判永久失败」、20MB 上限）。
//! V1 边界：独立图片文件参与（同 OCR 的 type 口径）；EXIF 旋转不处理
//! （同一文件系的完全相同副本不受影响，旋转副本会漏报——注释留档）；
//! 视频不参与（海报帧相似度另行迭代）。
//!
//! 分组算法：万级图库两两比对 = 50M 次 xor+popcount（64-bit），release
//! Rust 毫秒级——不需要 BK-tree（Czkawka 的 10 万+ 场景才需要）；重叠
//! 组用并查集合并（同 Czkawka）。无效哈希过滤（全 0/全 255 = 纯色图，
//! 对任何阈值都假阳性成灾，Czkawka 同款防线）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use tauri::{AppHandle, Manager, Runtime};

use crate::db::{get_setting_sync, DbState};
use crate::infra::offload::blocking_io;

/// 单文件大小上限（与 OCR 同值）：超大图解码慢且收益低，归失败终态。
const PHASH_FILE_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 批大小与轮询间隔（与 OCR 同节奏）。
const PHASH_BATCH_LIMIT: usize = 50;
const PHASH_BATCH_IDLE: Duration = Duration::from_secs(30);
const PHASH_LOOP_IDLE: Duration = Duration::from_secs(60);
/// 启动延迟：与 OCR / 错误上报同一惯例（让开启动 IO 高峰）。
const PHASH_STARTUP_DELAY: Duration = Duration::from_secs(10);

/// phash_state 取值（与 ocr_state 同语义）。
const PHASH_STATE_PENDING: i64 = 0;
const PHASH_STATE_DONE: i64 = 1;
const PHASH_STATE_FAILED: i64 = 2;

// ── 哈希（纯函数，单测对象） ────────────────────────────────

/// 图片文件 → base64 感知哈希。Gradient(dHash) 梯度哈希 8x8：对缩放/
/// 重压缩/轻度编辑的鲁棒性与速度平衡最好（Czkawka 默认同族）；Triangle
/// 缩放滤波与缩略图同源。解码失败返回 Err（调用方归失败终态）。
fn hash_image_file(path: &Path) -> Result<String, String> {
    let image = image::open(path).map_err(|e| format!("图像解码失败: {e}"))?;
    if image.width() == 0 || image.height() == 0 {
        return Err("空图像".to_string());
    }
    let config = image_hasher::HasherConfig::new()
        .hash_alg(image_hasher::HashAlg::Gradient)
        .hash_size(8, 8)
        .resize_filter(image_hasher::FilterType::Triangle);
    let hash = config.to_hasher().hash_image(&image);
    Ok(hash.to_base64())
}

/// 无效哈希判定：全 0 或全 255 字节 = 纯色图（含透明图解码出的全黑），
/// 对任何阈值都互相「完全相同」成灾——直接跳过不计入比对池（Czkawka
/// is_hash_valid 同款防线）。base64 解码失败同样视为无效。
fn valid_hash_bytes(b64: &str) -> Option<Vec<u8>> {
    let bytes = BASE64_STANDARD.decode(b64).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let all_zero = bytes.iter().all(|&b| b == 0);
    let all_max = bytes.iter().all(|&b| b == 255);
    if all_zero || all_max {
        return None;
    }
    Some(bytes)
}

/// 两哈希的 hamming 距离（位差数）。长度不等（跨版本参数变化）按最大
/// 距离处理——不参与互比，等待重扫统一。
fn hamming_distance(a: &[u8], b: &[u8]) -> u32 {
    if a.len() != b.len() {
        return u32::MAX;
    }
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x ^ y).count_ones())
        .sum()
}

// ── 分组（纯函数，单测对象） ────────────────────────────────

/// 并查集（路径压缩）：重叠相似对合并成传递闭包组——A≈B、B≈C 但 A≈bɔC
/// 时三张同组（用户视角：要删也是一组里删到剩一张）。
struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(n: usize) -> Self {
        Self { parent: (0..n).collect() }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

/// 聚类：哈希集合（无效项已在上游过滤）+ 阈值 → 组索引列表（每组 ≥2，
/// 组内按传入顺序）。阈值 0 = 只认完全相同；返回组内两两最大距离供前端
/// 标「完全相同/相似」。
fn cluster_hashes(hashes: &[Vec<u8>], threshold: u32) -> Vec<(Vec<usize>, u32)> {
    let n = hashes.len();
    let mut dsu = DisjointSet::new(n);
    let mut min_pair_distance: Vec<u32> = vec![u32::MAX; n];
    for i in 0..n {
        for j in (i + 1)..n {
            let d = hamming_distance(&hashes[i], &hashes[j]);
            if d <= threshold {
                dsu.union(i, j);
                min_pair_distance[i] = min_pair_distance[i].min(d);
                min_pair_distance[j] = min_pair_distance[j].min(d);
            }
        }
    }
    let mut groups: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for idx in 0..n {
        groups.entry(dsu.find(idx)).or_default().push(idx);
    }
    let mut out: Vec<(Vec<usize>, u32)> = groups
        .into_values()
        .filter(|members| members.len() >= 2)
        .map(|members| {
            let min_d = members.iter().map(|&i| min_pair_distance[i]).min().unwrap_or(u32::MAX);
            (members, min_d)
        })
        .collect();
    // 组序稳定：按组内最小成员序排（前端展示顺序不随 HashMap 抖动）。
    out.sort_by_key(|(members, _)| members.iter().min().copied().unwrap_or(usize::MAX));
    out
}

// ── 回填扫描（ocr.rs 同骨架） ───────────────────────────────

fn is_image_path(path: &str) -> bool {
    crate::media::media_kind::media_kind_for_path(Path::new(path)) == crate::media::media_kind::MediaKind::Image
}

/// 拉取一批待哈希行并在库内就地分诊（判别口径与 ocr::scan_batch 一致）：
/// 非图片 → 1；缺文件/超限 → 2；刚落盘（<60s）→ 本轮跳过保持 0。
fn scan_batch<R: Runtime>(app: &AppHandle<R>, limit: usize) -> Vec<(String, PathBuf)> {
    const FRESH_FILE_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, COALESCE(type, 'file'), COALESCE(resource_path, ''), COALESCE(content, '')
         FROM clipboard_records
         WHERE storage_mode = 'resource' AND COALESCE(phash_state, 0) = 0
         LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([limit as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    }) else {
        return Vec::new();
    };
    // 先物化再写库：SELECT 游标未走完就 UPDATE 同连接在 SQLite 里语义
    // 暧昧（与 ocr.rs 同注释），物化后游标已关，写就是纯写。
    let scanned: Vec<(String, String, String, String)> = rows.collect::<Result<Vec<_>, _>>().unwrap_or_default();
    let mut pending = Vec::new();
    for (id, record_type, resource_path, content) in scanned {
        let path_text = if resource_path.is_empty() { content } else { resource_path };
        let image = record_type == "image" || (record_type == "file" && is_image_path(&path_text));
        let path = PathBuf::from(&path_text);
        let verdict = if !image {
            Some(PHASH_STATE_DONE)
        } else if !path.is_file() {
            Some(PHASH_STATE_FAILED)
        } else {
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > PHASH_FILE_MAX_BYTES => Some(PHASH_STATE_FAILED),
                Ok(meta) => {
                    let fresh = meta
                        .modified()
                        .ok()
                        .and_then(|m| m.elapsed().ok())
                        .is_some_and(|age| age < FRESH_FILE_WINDOW);
                    if fresh {
                        continue;
                    }
                    None
                }
                Err(_) => Some(PHASH_STATE_FAILED),
            }
        };
        match verdict {
            Some(state_value) => {
                let _ = conn.execute(
                    "UPDATE clipboard_records SET phash_state = ?1 WHERE id = ?2",
                    rusqlite::params![state_value, id],
                );
            }
            None => pending.push((id, path)),
        }
    }
    pending
}

fn store_result<R: Runtime>(app: &AppHandle<R>, id: &str, hash: Option<String>) {
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        return;
    };
    let (phash_b64, phash_state) = match hash {
        Some(b64) => (b64, PHASH_STATE_DONE),
        None => (String::new(), PHASH_STATE_FAILED),
    };
    let _ = conn.execute(
        "UPDATE clipboard_records SET phash_b64 = ?1, phash_state = ?2 WHERE id = ?3",
        rusqlite::params![phash_b64, phash_state, id],
    );
}

/// 回填线程主循环（无开关设置——建哈希是纯本地一次性成本，量级与缩略
/// 图相当，不设开关保持行为简单；有需要时再加设置键）。
pub fn spawn(app: &AppHandle) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("phash-backfill".into())
        .spawn(move || {
            std::thread::sleep(PHASH_STARTUP_DELAY);
            loop {
                let batch = scan_batch(&handle, PHASH_BATCH_LIMIT);
                if batch.is_empty() {
                    std::thread::sleep(PHASH_LOOP_IDLE);
                    continue;
                }
                for (id, path) in batch {
                    let hash = hash_image_file(&path).ok();
                    store_result(&handle, &id, hash);
                }
                std::thread::sleep(PHASH_BATCH_IDLE);
            }
        });
    if let Err(error) = spawned {
        log::warn!("[phash] 回填线程启动失败: {error}");
    }
}

// ── 分组命令 ────────────────────────────────────────────────

/// 重复图分组（审查对话框「先扫后确认」）：载全部已建哈希行（无效哈希
/// 过滤）→ 阈值聚类 → 组列表。条目载荷带 id/标题/路径/时间——前端按 id
/// 对接资源 store 补缩略图；组内 minDistance=0 标「完全相同」。
/// threshold 由前端映射档位（严格 2 / 标准 5 / 宽松 8），0 = 只认完全相同。
/// 命令壳 async + 卸载：聚类是两两比较（O(n²)），同步版本跑在 UI 线程上，
/// 万级库要卡住窗口一两秒。
#[tauri::command]
pub async fn find_duplicate_image_groups(
    app: AppHandle,
    threshold: u32,
) -> Result<serde_json::Value, String> {
    blocking_io(move || find_duplicate_image_groups_blocking(&app, threshold)).await
}

/// find_duplicate_image_groups 的同步实现：命令壳经 blocking_io 卸载到阻塞线程池后调用（守卫规则 32）。
pub(crate) fn find_duplicate_image_groups_blocking<R: Runtime>(
    app: &AppHandle<R>,
    threshold: u32,
) -> Result<serde_json::Value, String> {
    // 库锁只覆盖查询：聚类是纯计算，不在持锁期间做（此前锁要到函数结束
    // 才放，聚类期间后台回填线程等全部拿不到库）。
    let rows: Vec<(String, String, String, String, String)> = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, COALESCE(content, ''), COALESCE(resource_path, ''),
                        COALESCE(created_at, ''), COALESCE(phash_b64, '')
                 FROM clipboard_records
                 WHERE storage_mode = 'resource' AND COALESCE(phash_state, 0) = 1",
            )
            .map_err(|e| e.to_string())?;
        // 先绑定局部再在块尾返回：查询链直接作块尾表达式时，MappedRows
        // 临时值随块尾一起析构、晚于 conn/stmt 等局部变量——E0597（CI
        // Windows cargo check 首跑实测）。
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };

    let mut hashes: Vec<Vec<u8>> = Vec::new();
    let mut items: Vec<serde_json::Value> = Vec::new();
    let mut skipped = 0usize;
    for (id, content, path, created_at, b64) in rows {
        match valid_hash_bytes(&b64) {
            Some(bytes) => {
                hashes.push(bytes);
                items.push(serde_json::json!({
                    "id": id,
                    "title": content,
                    "path": path,
                    "createdAt": created_at,
                }));
            }
            None => skipped += 1,
        }
    }
    let hashed_total = hashes.len();
    let groups = cluster_hashes(&hashes, threshold)
        .into_iter()
        .map(|(members, min_d)| {
            let group_items: Vec<serde_json::Value> =
                members.iter().map(|&i| items[i].clone()).collect();
            serde_json::json!({
                // minDistance = 0 → 组内存在逐位相同对：文案「完全相同」。
                "minDistance": min_d,
                "items": group_items,
            })
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "groups": groups,
        "hashedTotal": hashed_total,
        "skippedInvalid": skipped,
        "threshold": threshold,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gradient 哈希的相似度语义端到端：同图不同尺寸 → 近距离；不同图
    /// → 远距离。用程序生成的两幅图（纯构造，不落盘Fixture）。
    #[test]
    fn gradient_hash_similarity_semantics() {
        let config = image_hasher::HasherConfig::new()
            .hash_alg(image_hasher::HashAlg::Gradient)
            .hash_size(8, 8)
            .resize_filter(image_hasher::FilterType::Triangle);
        let hasher = config.to_hasher();
        // 图 A：左暗右亮的水平渐变；图 B：同图案缩小重采样（相似）；图 C：
        // 反向渐变（不同）。
        let gradient = |flip: bool| {
            image::DynamicImage::ImageLuma8(image::ImageBuffer::from_fn(64, 64, |x, _y| {
                let v: u32 = if flip { 255 - x * 4 } else { x * 4 };
                image::Luma([v.min(255) as u8])
            }))
        };
        let a = hasher.hash_image(&gradient(false));
        let a_resized = hasher.hash_image(&gradient(false).resize(48, 48, image::imageops::FilterType::Triangle));
        let c = hasher.hash_image(&gradient(true));
        let d_ab = a.dist(&a_resized);
        let d_ac = a.dist(&c);
        assert!(d_ab <= 2, "同图重采样应近距离，实际 {d_ab}");
        assert!(d_ac > 10, "反向渐变应远距离，实际 {d_ac}");
        // base64 往返还原同一哈希
        let round = image_hasher::ImageHash::from_base64(&a.to_base64()).unwrap();
        assert_eq!(a.dist(&round), 0);
    }

    #[test]
    fn invalid_hash_filter_rules() {
        let b64 = |bytes: &[u8]| BASE64_STANDARD.encode(bytes);
        // 全 0 / 全 255（纯色）无效
        assert!(valid_hash_bytes(&b64(&[0u8; 8])).is_none());
        assert!(valid_hash_bytes(&b64(&[255u8; 8])).is_none());
        // 正常字节有效
        assert!(valid_hash_bytes(&b64(&[1, 2, 3, 4, 5, 6, 7, 8])).is_some());
        // 空/坏 base64 无效
        assert!(valid_hash_bytes("").is_none());
        assert!(valid_hash_bytes("!!!").is_none());
    }

    #[test]
    fn hamming_distance_rules() {
        assert_eq!(hamming_distance(&[0b0000_0001], &[0b0000_0011]), 1);
        assert_eq!(hamming_distance(&[0u8; 8], &[255u8; 8]), 64);
        // 长度不等 = 最大距离（跨参数版本不互比）
        assert_eq!(hamming_distance(&[1u8], &[1u8, 2]), u32::MAX);
    }

    #[test]
    fn clustering_rules() {
        let h = |bits: u8| vec![bits, 0, 0, 0, 0, 0, 0, 0];
        // 阈值 1：{0,1} 差 1 位成组；{3,4} 完全相同成组；2（0b1111）与
        // 全部距离 ≥2 独立。并查集是传递闭包——若 0 也近似 3，三张会并
        // 成一组（链式用例单测）。
        let hashes = vec![h(0b0000), h(0b0001), h(0b1111), h(0b1010), h(0b1010)];
        let groups = cluster_hashes(&hashes, 1);
        assert_eq!(groups.len(), 2);
        let members: Vec<Vec<usize>> = groups.iter().map(|(m, _)| m.clone()).collect();
        assert!(members.contains(&vec![0, 1]));
        assert!(members.contains(&vec![3, 4]));
        // 完全相同组 minDistance=0；近似组 minDistance=1
        for (m, d) in &groups {
            if m == &vec![3, 4] {
                assert_eq!(*d, 0);
            } else {
                assert_eq!(*d, 1);
            }
        }
        // 阈值 0：只认完全相同
        let strict = cluster_hashes(&hashes, 0);
        assert_eq!(strict.len(), 1);
        assert_eq!(strict[0].0, vec![3, 4]);
        // 链式传递：0b000 ≈ 0b001 ≈ 0b0011（各差 1 位）三张并成一组
        let chain = vec![h(0b000), h(0b001), h(0b0011), h(0b1111_0000)];
        let linked = cluster_hashes(&chain, 1);
        assert_eq!(linked.len(), 1);
        assert_eq!(linked[0].0, vec![0, 1, 2]);
    }
}
