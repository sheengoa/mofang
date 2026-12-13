// 进行中生成的取消开关：request_id → Notify（自 ai.rs 零改动拆分，2026-11-03 阶段 9a）。
use super::*;
use futures_util::StreamExt;
use std::future::Future;

/// 进行中生成的取消注册表。条目生命周期与节点 generating 状态对齐：状态
/// 落库之后才登记（写库失败不留无主条目），可失败阶段的统一出口摘除；
/// 取消命令「先摘除再唤醒」——已注册的等待者被唤醒，尚未注册的（还没被
/// 首次调度的排队槽位、下一次协议尝试）以「查无此请求」判定已取消。
pub(super) fn cancel_registry() -> &'static Mutex<HashMap<String, Arc<tokio::sync::Notify>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Notify>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) struct ImageTaskResult {
    pub(super) slot: usize,
    pub(super) data_url: Option<String>,
    pub(super) error: Option<String>,
    // 实际使用的渠道名不再单独携带：失败路径已把它并进 error 前缀，
    // 此前这个字段只写不读（死字段，2026-12 清理）。
}

// ── 等待点助手：一份取消等待跨多个等待点复用 ─────────────────
//
// 调用方先把 Notified 钉在具名局部上（tokio::pin! 借用外层具名局部——
// std::pin::pin! 的返回值带宏内部块的临时借用，跨语句传参 outlive 不了，
// 同 protocol_text 流式读取的说明）：
//     let cancel_fut = notify.notified();
//     tokio::pin!(cancel_fut);
// 之后逐个等待点传 `&mut cancel_fut`。Notified 首次 poll 后持续注册在
// Notify 的等待队列，直到被唤醒或丢弃——其间任何时刻的 notify_waiters
// 都不会丢。各助手一律 biased + 取消分支在前：取消与结果同时就绪时取消
// 优先，不放行任何已被取消的请求。

/// 槽位准入：取消优先于并发许可。排队槽位必须先挂上取消等待再去等信号
/// 量——卡在 acquire 上期间还没进入协议请求，notify_waiters 唤不到它；不
/// 先挂的话用户取消后排队槽位仍会依次拿到许可、发出真实计费请求。
pub(super) async fn acquire_slot_or_cancel<'a>(
    semaphore: &'a tokio::sync::Semaphore,
    cancel: &mut (impl Future<Output = ()> + Unpin),
) -> Result<tokio::sync::SemaphorePermit<'a>, ()> {
    tokio::select! {
        biased;
        _ = &mut *cancel => Err(()),
        permit = semaphore.acquire() => permit.map_err(|_| ()),
    }
}

/// 发出请求：取消优先于响应到达。
pub(super) async fn send_or_cancel(
    request: reqwest::RequestBuilder,
    cancel: &mut (impl Future<Output = ()> + Unpin),
) -> Result<reqwest::Response, String> {
    tokio::select! {
        biased;
        _ = &mut *cancel => Err("__cancelled__".to_string()),
        result = request.send() => result.map_err(|e| format!("请求失败：{}", reqwest_cause(&e))),
    }
}

/// 读响应体并解析 JSON，传输期间可被取消——响应体（数 MB base64）才是
/// 生图耗时的大头，只盯到 headers 的话取消按钮在传输期间失效。
pub(super) async fn read_json_or_cancel(
    response: reqwest::Response,
    cancel: &mut (impl Future<Output = ()> + Unpin),
) -> Result<Value, String> {
    tokio::select! {
        biased;
        _ = &mut *cancel => Err("__cancelled__".to_string()),
        result = response.json::<Value>() => result.map_err(|e| format!("响应解析失败：{e}")),
    }
}

/// 限量读响应体（原始字节）：超过 max_bytes 即报错——异常上游不得把任意
/// 大的响应灌进内存（分块传输没有长度头，预检拦不住，以实读字节数为准）。
pub(super) async fn read_bytes_limited_or_cancel(
    response: reqwest::Response,
    max_bytes: u64,
    cancel: &mut (impl Future<Output = ()> + Unpin),
) -> Result<Vec<u8>, String> {
    let bytes_stream = response.bytes_stream();
    tokio::pin!(bytes_stream);
    let mut out: Vec<u8> = Vec::new();
    loop {
        // next future 先落名再进 select（同 protocol_text：宏展开的分支臂会
        // 立刻丢弃内联临时值）。
        let next_fut = bytes_stream.next();
        let chunk = tokio::select! {
            biased;
            _ = &mut *cancel => return Err("__cancelled__".to_string()),
            result = next_fut => match result {
                Some(Ok(chunk)) => chunk,
                Some(Err(e)) => return Err(format!("响应读取失败：{}", reqwest_cause(&e))),
                None => break,
            },
        };
        if out.len() as u64 + chunk.len() as u64 > max_bytes {
            return Err(format!("响应体超过 {} MB 上限", max_bytes / 1024 / 1024));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// 生成异常退出后的终态回写：节点不得停留在 generating——双保险会拒绝其
/// 后的一切生成，界面上又没有取消按钮可救。只解卡：节点若已有终态（阶段
/// 在终态回写之后才失败，如画布时间戳更新失败）就不覆盖已落库的结果。
/// 失败只记日志（库锁不可用等场景本身已是故障态，不覆盖原始错误）。
pub(super) fn mark_generation_interrupted<R: tauri::Runtime>(
    app: &AppHandle<R>,
    node_id: &str,
    node_type: &str,
    node_params: &crate::db::ImageGenParams,
    error: &str,
) {
    let state = app.state::<DbState>();
    let Ok(conn) = state.conn.lock() else {
        log::warn!("[ai] 生成中断后回写终态失败：数据库锁不可用（node={node_id}）");
        return;
    };
    let current = conn.query_row("SELECT metadata FROM canvas_nodes WHERE id = ?1", params![node_id], |row| {
        row.get::<_, String>(0)
    });
    let Ok(current) = current else {
        log::warn!("[ai] 生成中断后回写终态失败：读不到节点（node={node_id}）");
        return;
    };
    if !matches!(
        parse_node_meta_lenient(node_type, &current),
        NodeMeta::Image { status: ImageNodeStatus::Generating, .. }
            | NodeMeta::GenImage { status: ImageNodeStatus::Generating, .. }
    ) {
        return;
    }
    let meta = json!({
        "kind": node_type,
        "params": node_params,
        "status": "error",
        "error": error,
        "images": [],
    });
    let Ok(meta) = serde_json::to_string(&meta) else {
        return;
    };
    let updated = conn.execute(
        "UPDATE canvas_nodes SET metadata = ?1, updated_at = ?2 WHERE id = ?3",
        params![meta, crate::infra::clock::now_rfc3339(), node_id],
    );
    match updated {
        Ok(_) => {
            let _ = app.emit("canvas-changed", ());
        }
        Err(e) => log::warn!("[ai] 生成中断后回写终态失败（node={node_id}）: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 排队中的槽位（许可被占、尚未进入协议请求）被取消：准入立即以取消
    /// 返回，而不是等前序槽位释放许可后才发出请求。
    #[tokio::test]
    async fn queued_slot_returns_cancelled_before_permit() {
        let semaphore = Arc::new(tokio::sync::Semaphore::new(1));
        let held = semaphore.acquire().await.unwrap();
        let notify = Arc::new(tokio::sync::Notify::new());
        let waiter = {
            let semaphore = semaphore.clone();
            let notify = notify.clone();
            tokio::spawn(async move {
                let cancel_fut = notify.notified();
                tokio::pin!(cancel_fut);
                acquire_slot_or_cancel(&semaphore, &mut cancel_fut).await.is_ok()
            })
        };
        // 让排队任务先跑进等许可（取消等待随之注册）。
        tokio::task::yield_now().await;
        notify.notify_waiters();
        assert!(!waiter.await.unwrap(), "已取消的排队槽位不得拿到许可");
        drop(held);
    }

    /// 对照：未被取消的排队槽位，前序槽位释放许可后照常准入。
    #[tokio::test]
    async fn queued_slot_proceeds_when_not_cancelled() {
        let semaphore = Arc::new(tokio::sync::Semaphore::new(1));
        let held = semaphore.acquire().await.unwrap();
        let notify = Arc::new(tokio::sync::Notify::new());
        let waiter = {
            let semaphore = semaphore.clone();
            let notify = notify.clone();
            tokio::spawn(async move {
                let cancel_fut = notify.notified();
                tokio::pin!(cancel_fut);
                acquire_slot_or_cancel(&semaphore, &mut cancel_fut).await.is_ok()
            })
        };
        tokio::task::yield_now().await;
        drop(held);
        assert!(waiter.await.unwrap());
    }
}
