// 文本 AI 命令编排（2026-12-04）：无状态一次性生成——不绑 canvas 节点、
// 零 DB 写入（生图路径的节点状态机在此不适用，文本即用即走，终态直接
// 随命令返回值交还发起面板）。复用生图的取消注册表（前端取消命令仍是
// ai_cancel_generation）与故障分类/标记；调度顺序独立计算：图像调度器
// 按「渠道图模型 → 全局 ai_model」解析并剔除无图模型的渠道，只配文本
// 模型的渠道会被误剔，故文本走「渠道 text_model → 全局 ai_text_model」
// 的同构链路。增量经 ai-text-chunk 事件逐块回传（requestId 由前端传入
// 作关联键，省掉 started 事件回填——发起方在 invoke 前就持有 id）。
use super::*;
use scheduling::Scheduling;
use protocol_text::stream_chat;

/// 文本渠道目标：模型已按文本链路解析完成（显式参数在命令层统一覆盖）。
#[derive(Debug)]
struct TextChannelTarget {
    id: String,
    name: String,
    protocol: String,
    base_url: String,
    api_key: String,
    model: String,
    proxy: String,
}

/// 文本模型解析（channel_model_or_global 的文本同构）：渠道 text_model
/// 优先，空则回全局 ai_text_model；两者都空返回 None（该渠道不可用，
/// 不阻断其余渠道——与图像调度同口径）。
fn text_model_for_channel(channel_text_model: &str, global_text_model: &str) -> Option<String> {
    let t = channel_text_model.trim();
    if !t.is_empty() {
        return Some(t.to_string());
    }
    let g = global_text_model.trim();
    if !g.is_empty() {
        return Some(g.to_string());
    }
    None
}

/// 文本调度排序：可用口径与图像一致（启用 + 未自动停用 + 不在限流冷却）；
/// manual 策略只取指定渠道——但 only_channel（面板显式点名）优先于 manual：
/// 用户点名 B 渠道时不能被「手动策略钉在 A」误拦（否则显式选择恒空、报
/// 「渠道不可用」的误导文案，2026-12-04 审查修正）；其余按 sort_order
/// （渠道面板拖拽序）——价格/延迟策略是生图单张成本调优，文本单次调用
/// 低频且由面板显式选渠道为主，不引入（需要时再加）。
fn ordered_text_channel_targets(
    conn: &rusqlite::Connection,
    sched: &Scheduling,
    only_channel: Option<&str>,
) -> Result<Vec<TextChannelTarget>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, protocol, base_url, api_key, text_model, \
             cooldown_until_ms, status, proxy FROM ai_channels \
             WHERE enabled = 1 ORDER BY sort_order ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, String, String, String, String, i64, String, String)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?,
                row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let now_ms = crate::infra::clock::now_ms();
    let global_text_model = read_setting(conn, "ai_text_model");
    let mut targets = Vec::new();
    // Key 解不开的渠道（库是从别的电脑 / 系统账户迁来的）剔出调度，理由
    // 与图像调度相同（scheduling::ordered_channel_targets）；点名 / 手动
    // 策略恰好选中这类渠道时，报「重新输入」而不是含糊的「当前不可用」。
    let mut locked_ids: Vec<String> = Vec::new();
    for (id, name, protocol, base_url, api_key, text_model, cooldown_until_ms, status, proxy) in
        &rows
    {
        if status == "auto_disabled" || *cooldown_until_ms > now_ms {
            continue;
        }
        let Some(model) = text_model_for_channel(text_model, &global_text_model) else {
            continue;
        };
        let api_key = match crate::infra::secret::open(api_key) {
            Ok(key) => key,
            Err(reason) => {
                log::warn!("[ai] 渠道 {name} 的 Key 解不开，已剔出文本调度：{reason}");
                locked_ids.push(id.clone());
                continue;
            }
        };
        targets.push(TextChannelTarget {
            id: id.clone(),
            name: name.clone(),
            protocol: protocol.clone(),
            base_url: base_url.clone(),
            api_key,
            model,
            proxy: proxy.clone(),
        });
    }
    if targets.is_empty() && !locked_ids.is_empty() {
        return Err(format!("启用渠道的{}", crate::infra::secret::LOCKED_HINT));
    }
    if targets.is_empty() {
        return Err("没有可用的文本渠道：请到 设置 → 画布 为渠道填写文本模型（或设置全局默认文本模型）".to_string());
    }
    if let Some(cid) = only_channel {
        // 面板显式点名：绕过 manual 策略过滤，仅保留该渠道（可用口径
        // 照常生效——停用/冷却/无文本模型仍会被剔除并在命令层给出提示）。
        let picked: Vec<TextChannelTarget> = targets.into_iter().filter(|t| t.id == cid).collect();
        if picked.is_empty() {
            if locked_ids.iter().any(|locked| locked == cid) {
                return Err(format!("所选渠道的{}", crate::infra::secret::LOCKED_HINT));
            }
            return Err("所选渠道当前不可用（已停用、限流冷却中或未配置文本模型）".to_string());
        }
        return Ok(picked);
    }
    if sched.strategy == "manual" {
        let picked: Vec<TextChannelTarget> = targets
            .into_iter()
            .filter(|t| t.id == sched.manual_channel_id)
            .collect();
        if picked.is_empty() {
            if locked_ids
                .iter()
                .any(|locked| locked == &sched.manual_channel_id)
            {
                return Err(format!("手动指定渠道的{}", crate::infra::secret::LOCKED_HINT));
            }
            return Err(
                "手动指定的渠道当前不可用（不存在、已停用或冷却中）：请到 设置 → 画布 检查或恢复"
                    .to_string(),
            );
        }
        return Ok(picked);
    }
    Ok(targets)
}

/// 流式请求专用 Client：不设读写总超时（会把长生成连读流一起掐死——
/// build_ai_client 的 timeout 覆盖整个请求-响应周期），只限 TCP 连接
/// 30s；空闲超时与硬墙由 stream_chat 逐读处理。代理语义与生图一致。
fn build_stream_client(proxy: Option<&str>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().connect_timeout(Duration::from_secs(30));
    if let Some(url) = proxy {
        let proxy = reqwest::Proxy::all(url).map_err(|e| format!("代理地址无效（{url}）：{e}"))?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| format!("HTTP 客户端初始化失败：{e}"))
}

/// 文本生成（画布 AI 的文本侧入口，2026-12-04）：提示词节点扩写、剧本
/// 纸片润色/续写共用。prompt 必填；system 可选（面板预设的身份指令）；
/// channel_id/model 可选（面板显式选择，覆盖调度与渠道配置）。增量经
/// `ai-text-chunk` {requestId, delta} 事件回传；命令阻塞返回终态
/// {requestId, text, error, cancelled, channel}——已出字后的失败保留半文
/// 如实报错（failover 只允许在首个增量落地前换渠道，避免重复计费与
/// 文风跳变）。
#[tauri::command]
pub async fn ai_text_generate(
    app: AppHandle,
    request_id: String,
    prompt: String,
    system: Option<String>,
    channel_id: Option<String>,
    model: Option<String>,
) -> Result<Value, String> {
    if prompt.trim().is_empty() {
        return Err("提示词为空：没有可发送的内容".to_string());
    }
    if request_id.trim().is_empty() {
        return Err("requestId 为空：无法关联取消与进度事件".to_string());
    }

    // 配置读取（短锁），网络阶段不持锁。
    let (settings, sched, targets) = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let settings = load_ai_settings(&conn);
        let sched = load_scheduling(&conn);
        // 面板显式选渠道：直传调度器（绕过 manual 策略过滤——用户点名
        // 的渠道优先于策略钉定，停用/冷却/无文本模型仍被可用口径剔除）。
        let only_channel = channel_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let mut targets = ordered_text_channel_targets(&conn, &sched, only_channel)?;
        // 面板显式选模型：覆盖所有目标（与生图节点参数模型同语义）。
        if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            for target in &mut targets {
                target.model = m.to_string();
            }
        }
        (settings, sched, targets)
    };

    // 取消注册：与生图共用一张注册表与同一个取消命令（ai_cancel_generation）。
    let notify = Arc::new(tokio::sync::Notify::new());
    cancel_registry().lock().unwrap().insert(request_id.clone(), notify.clone());
    // 同一份取消等待贯穿全部渠道尝试（同生图槽位）：注册先于每次尝试前的
    // 注册表核对，不存在「核对通过之后、新等待注册之前」被取消却唤不到的
    // 窗口。
    let cancel_fut = notify.notified();
    tokio::pin!(cancel_fut);

    // 代理是 Client 级配置：按渠道最终代理各建一份流式 Client。
    let mut result_text = String::new();
    let mut last_error = String::new();
    let mut used_channel: Option<String> = None;
    for target in &targets {
        // 每次尝试前核对取消注册表（同生图槽位）：本命令首次执行到这里的
        // 等待尚未注册时发生的取消唤不到它（notify_waiters 不存许可），注册
        // 表里查无此请求即为已取消；其后的取消由上面贯穿的等待直接生效。
        if cancel_registry().lock().unwrap().get(&request_id).is_none() {
            last_error = "__cancelled__".to_string();
            break;
        }
        let proxy = resolve_channel_proxy(&target.proxy, &settings.proxy);
        let client = match build_stream_client(proxy.as_deref()) {
            Ok(c) => c,
            Err(e) => {
                last_error = format!("渠道「{}」{e}", target.name);
                continue;
            }
        };
        let started = std::time::Instant::now();
        let mut emitted = false;
        let app2 = app.clone();
        let request_id2 = request_id.clone();
        // 增量累积与事件回传同点完成：累积供「已出字后失败保留半文」，
        // emitted 供 failover 决策（首增量落地前才允许换渠道）。
        let stream_result = {
            let acc = &mut result_text;
            let emitted_flag = &mut emitted;
            stream_chat(
                &client,
                &target.protocol,
                &target.base_url,
                &target.api_key,
                &target.model,
                system.as_deref().unwrap_or(""),
                prompt.trim(),
                    |delta| {
                        acc.push_str(delta);
                        *emitted_flag = true;
                        let _ = app2.emit(
                            "ai-text-chunk",
                            json!({ "requestId": request_id2, "delta": delta }),
                        );
                    },
                    &mut cancel_fut,
                    settings.timeout_secs,
                )
                .await
        };
        match stream_result {
            Ok(_) => {
                used_channel = Some(target.name.clone());
                {
                    let state = app.state::<DbState>();
                    let lock = state.conn.lock();
                    if let Ok(conn) = lock.as_ref() {
                        record_channel_latency(conn, &target.id, started.elapsed().as_millis() as u64);
                    }
                }
                break;
            }
            Err(e) if e == "__cancelled__" => {
                last_error = e;
                break;
            }
            Err(e) => {
                {
                    let state = app.state::<DbState>();
                    let lock = state.conn.lock();
                    if let Ok(conn) = lock.as_ref() {
                        let kind = classify_failure(&e);
                        mark_channel_failure(conn, &target.id, kind, &sched, &e);
                    }
                }
                last_error = format!("渠道「{}」：{}", target.name, e);
                // 已出字：保留半文不再换渠道（换渠道重打会重复计费且文风跳变）。
                if emitted || !sched.failover {
                    break;
                }
                result_text.clear();
            }
        }
    }
    cancel_registry().lock().unwrap().remove(&request_id);

    let cancelled = last_error == "__cancelled__";
    let error = if cancelled {
        "已取消".to_string()
    } else if last_error.is_empty() {
        String::new()
    } else if result_text.is_empty() {
        last_error
    } else {
        // 半文保留：错误后缀说明截断事实，用户可自行取舍或重生成。
        format!("{last_error}（已生成部分文本，因出错中止）")
    };
    Ok(json!({
        "requestId": request_id,
        "text": result_text,
        "error": error,
        "cancelled": cancelled,
        "channel": used_channel.unwrap_or_default(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_model_resolution_rules() {
        // 渠道文本模型优先（含 trim）
        assert_eq!(text_model_for_channel(" gpt-4o ", "global"), Some("gpt-4o".to_string()));
        // 渠道留空回全局；全局也空 = None
        assert_eq!(text_model_for_channel("", " g-min "), Some("g-min".to_string()));
        assert_eq!(text_model_for_channel("  ", "  "), None);
    }

    /// 文本调度：只配 text_model 的渠道可用；图模型为空不再剔除；冷却/
    /// 停用剔除；manual 策略收敛到指定渠道。
    #[test]
    fn text_channel_targets_rules() {
        use crate::db::AI_CHANNEL_SCHEMA_SQL;
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        let seed = |id: &str, text_model: &str, status: &str, cooldown: i64, order: i64| {
            conn.execute(
                "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, text_model, enabled, status, cooldown_until_ms, sort_order, created_at, updated_at) \
                 VALUES (?1, ?1, 'openai', 'https://x.example', 'k', '', ?2, 1, ?3, ?4, ?5, '', '')",
                rusqlite::params![id, text_model, status, cooldown, order],
            )
            .unwrap();
        };
        let sched = Scheduling {
            strategy: String::new(),
            price_weight: 40,
            failover: false,
            auto_disable_auth: true,
            cooldown_ms: 300_000,
            manual_channel_id: String::new(),
            concurrency: 4,
        };
        seed("t1", "gpt-4o", "normal", 0, 1);
        seed("t2", "", "normal", 4_102_444_800_000, 2); // 冷却中
        seed("t3", "deepseek", "auto_disabled", 0, 3); // 停用
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('ai_text_model', 'g-emergency')",
            [],
        )
        .unwrap();
        let targets = ordered_text_channel_targets(&conn, &sched, None).unwrap();
        // t1 用渠道模型；t2 冷却、t3 停用剔除——只剩 t1
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].id, "t1");
        assert_eq!(targets[0].model, "gpt-4o");
        // t1 也无文本模型时：全局兜底仍可用
        conn.execute("UPDATE ai_channels SET text_model = '' WHERE id = 't1'", []).unwrap();
        let targets = ordered_text_channel_targets(&conn, &sched, None).unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].model, "g-emergency");
        // 全空：可执行报错
        conn.execute("UPDATE settings SET value = '' WHERE key = 'ai_text_model'", []).unwrap();
        let err = ordered_text_channel_targets(&conn, &sched, None).unwrap_err();
        assert!(err.contains("文本模型"), "{err}");
        // manual 策略：收敛到指定渠道
        conn.execute("UPDATE ai_channels SET text_model = 'm' WHERE id = 't1'", []).unwrap();
        conn.execute("INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, text_model, enabled, status, cooldown_until_ms, sort_order, created_at, updated_at) VALUES ('t4', 't4', 'openai', 'https://x.example', 'k', '', 'm4', 1, 'normal', 0, 4, '', '')", []).unwrap();
        let sched_manual = Scheduling {
            strategy: "manual".to_string(),
            manual_channel_id: "t4".to_string(),
            price_weight: sched.price_weight,
            failover: sched.failover,
            auto_disable_auth: sched.auto_disable_auth,
            cooldown_ms: sched.cooldown_ms,
            concurrency: sched.concurrency,
        };
        let targets = ordered_text_channel_targets(&conn, &sched_manual, None).unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].id, "t4");
        assert_eq!(targets[0].model, "m4");
        // 面板显式点名优先于 manual 策略：策略钉定 t4 时点名 t1，必须
        // 返回 t1 而不是误报「渠道不可用」（2026-12-04 审查修正）。
        let picked = ordered_text_channel_targets(&conn, &sched_manual, Some("t1")).unwrap();
        assert_eq!(picked.len(), 1);
        assert_eq!(picked[0].id, "t1");
        // 点名不存在的渠道：可执行报错
        let err = ordered_text_channel_targets(&conn, &sched_manual, Some("ghost")).unwrap_err();
        assert!(err.contains("所选渠道"), "{err}");
    }

    /// 文本调度同口径：Key 解不开的渠道（库是从别的电脑 / 系统账户迁来的）
    /// 被剔除；点名 / 手动策略恰好选中它、或只剩这类渠道时报「重新输入」，
    /// 不是含糊的「当前不可用」。
    #[test]
    fn text_channel_targets_skip_locked_keys() {
        use crate::db::AI_CHANNEL_SCHEMA_SQL;
        use crate::infra::secret::LOCKED_HINT;
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        let seed = |id: &str, key: &str| {
            conn.execute(
                "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, text_model, enabled, status, cooldown_until_ms, sort_order, created_at, updated_at) \
                 VALUES (?1, ?1, 'openai', 'https://x.example', ?2, '', 'gpt-4o', 1, 'normal', 0, 0, '', '')",
                rusqlite::params![id, key],
            )
            .unwrap();
        };
        let sched = |strategy: &str, manual: &str| Scheduling {
            strategy: strategy.to_string(),
            price_weight: 40,
            failover: false,
            auto_disable_auth: true,
            cooldown_ms: 300_000,
            manual_channel_id: manual.to_string(),
            concurrency: 4,
        };
        seed("fine", "sk-plain");
        seed("moved", "sealed:v1:quantum:AAAA");

        let targets = ordered_text_channel_targets(&conn, &sched("balance", ""), None).unwrap();
        assert_eq!(
            targets.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["fine"]
        );
        assert_eq!(
            targets[0].api_key, "sk-plain",
            "解得开的 Key 以明文进入请求"
        );
        let err =
            ordered_text_channel_targets(&conn, &sched("balance", ""), Some("moved")).unwrap_err();
        assert!(err.contains(LOCKED_HINT), "点名解不开的渠道：{err}");
        let err = ordered_text_channel_targets(&conn, &sched("manual", "moved"), None).unwrap_err();
        assert!(err.contains(LOCKED_HINT), "手动策略钉在解不开的渠道：{err}");

        conn.execute("DELETE FROM ai_channels WHERE id = 'fine'", [])
            .unwrap();
        let err = ordered_text_channel_targets(&conn, &sched("balance", ""), None).unwrap_err();
        assert!(err.contains(LOCKED_HINT), "只剩解不开的渠道：{err}");
        assert!(!err.contains("文本模型"), "{err}");
    }

    #[test]
    fn stream_client_build_rules() {
        assert!(build_stream_client(None).is_ok());
        assert!(build_stream_client(Some("http://127.0.0.1:7890")).is_ok());
        assert!(build_stream_client(Some("socks5://127.0.0.1:7891")).is_ok());
        let err = build_stream_client(Some("http://"));
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("代理地址无效"));
    }
}
