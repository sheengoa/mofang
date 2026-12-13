use super::*;
#[test]
fn error_message_rules() {
    let v: Value = serde_json::from_str(r#"{"error": {"message": "kquota"}}"#).unwrap();
    assert_eq!(read_api_error_message(&v), "kquota");
    let nested: Value = serde_json::from_str(r#"{"msg": "{\"error\":{\"message\":\"inner\"}}"}"#).unwrap();
    assert_eq!(read_api_error_message(&nested), "inner");
    assert_eq!(status_error(401).unwrap().contains("认证"), true);
    assert_eq!(status_error(429).unwrap().contains("限流"), true);
}

/// 全部渠道被挡住时调度报错文案的细分：冷却中如实告知自动恢复时长
/// 与手动恢复入口，停用告知检查 Key 或恢复——不再一律说「请添加或
/// 启用渠道」（渠道明明都启用了，2026-11-06 用户反馈的误导文案）。
#[test]
fn scheduling_blocked_channel_messages() {
    use crate::db::AI_CHANNEL_SCHEMA_SQL;
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
    let seed = |id: &str, status: &str, cooldown: i64| {
        conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, enabled, status, cooldown_until_ms, sort_order, created_at, updated_at) \
             VALUES (?1, ?1, 'openai', 'https://x.example', 'k', 'm', 1, ?2, ?3, 0, '', '')",
            rusqlite::params![id, status, cooldown],
        )
        .unwrap();
    };
    let sched = scheduling::Scheduling {
        strategy: "balance".to_string(),
        price_weight: 40,
        failover: false,
        auto_disable_auth: true,
        cooldown_ms: 300_000,
        manual_channel_id: String::new(),
        concurrency: 4,
    };
    // 冷却场景：两条启用渠道全部冷却中 → Err 文案含「冷却」与「恢复」，
    // 不含误导的「添加或启用」（渠道明明都启用了）
    seed("c1", "normal", 4_102_444_800_000); // 2100-01-01
    seed("c2", "normal", 4_102_444_800_000);
    let err = scheduling::ordered_channel_targets(&conn, &sched).unwrap_err();
    assert!(err.contains("冷却"), "{err}");
    assert!(err.contains("恢复"), "{err}");
    assert!(!err.contains("添加或启用"), "{err}");
    // 恢复（清冷却）一条后重新可调度
    conn.execute(
        "UPDATE ai_channels SET cooldown_until_ms = ?1 WHERE id = 'c2'",
        rusqlite::params![0i64],
    )
    .unwrap();
    assert!(scheduling::ordered_channel_targets(&conn, &sched).is_ok());
    // 全部自动停用：文案含「停用」
    conn.execute("UPDATE ai_channels SET status = 'auto_disabled'", []).unwrap();
    let err = scheduling::ordered_channel_targets(&conn, &sched).unwrap_err();
    assert!(err.contains("停用"), "{err}");
    // 混合（c1 冷却 + c2 停用）：合并计数文案
    conn.execute(
        "UPDATE ai_channels SET status = 'normal', cooldown_until_ms = ?1 WHERE id = 'c1'",
        rusqlite::params![4_102_444_800_000i64],
    )
    .unwrap();
    let err = scheduling::ordered_channel_targets(&conn, &sched).unwrap_err();
    assert!(err.contains("1 条限流冷却中") && err.contains("1 条已自动停用"), "{err}");
}

/// Key 解不开的渠道（库是从别的电脑 / 系统账户迁来的）必须被剔出调度，
/// 且不改写渠道状态（解不开是本机密钥材料的问题，不是渠道故障——
/// 带着密文去请求会被 401 误判成「鉴权失败」自动停用）；手动策略钉在
/// 它上面、或只剩这类渠道时，报「重新输入」而不是「添加或启用渠道」。
/// 测速 / 拉模型清单走 load_channel，同样直接报。
#[test]
fn locked_channel_keys_are_skipped_and_reported() {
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
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, enabled, status, cooldown_until_ms, sort_order, created_at, updated_at) \
             VALUES (?1, ?1, 'openai', 'https://x.example', ?2, 'm', 1, 'normal', 0, 0, '', '')",
            rusqlite::params![id, key],
        )
        .unwrap();
    };
    let sched = |strategy: &str, manual: &str| scheduling::Scheduling {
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

    let targets = scheduling::ordered_channel_targets(&conn, &sched("balance", "")).unwrap();
    assert_eq!(
        targets.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        vec!["fine"]
    );
    assert_eq!(
        targets[0].api_key, "sk-plain",
        "解得开的 Key 以明文进入请求"
    );
    let status: String = conn
        .query_row(
            "SELECT status FROM ai_channels WHERE id = 'moved'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "normal", "剔出调度不得改写渠道状态");
    let err =
        scheduling::ordered_channel_targets(&conn, &sched("manual", "moved")).unwrap_err();
    assert!(err.contains(LOCKED_HINT), "手动策略钉在解不开的渠道：{err}");

    // 测速 / 拉模型清单读单条渠道：解不开直接报，不带着密文去请求。
    // （AiChannelRow 刻意不派生 Debug：明文 Key 不该有被 {:?} 打进日志的路径。）
    let load_err = |id: &str| match load_channel(&conn, id) {
        Err(error) => error,
        Ok(_) => panic!("渠道 {id} 应读取失败"),
    };
    let err = load_err("moved");
    assert!(
        err.contains("moved") && err.contains(LOCKED_HINT),
        "单条读取应点名渠道并说明原因：{err}"
    );
    assert_eq!(load_channel(&conn, "fine").unwrap().api_key, "sk-plain");
    assert!(load_err("nope").contains("渠道不存在"));

    conn.execute("DELETE FROM ai_channels WHERE id = 'fine'", [])
        .unwrap();
    let err = scheduling::ordered_channel_targets(&conn, &sched("balance", "")).unwrap_err();
    assert!(err.contains(LOCKED_HINT), "只剩解不开的渠道：{err}");
    assert!(!err.contains("添加或启用"), "{err}");
}

#[test]
fn payload_parsing_rules() {
    let ok: Value = serde_json::from_str(r#"{"data":[{"b64_json":"QUJD"}]}"#).unwrap();
    assert_eq!(parse_openai_payload(&ok).unwrap(), vec!["data:image/png;base64,QUJD"]);
    let code_err: Value = serde_json::from_str(r#"{"code": 1001, "msg": "bad key"}"#).unwrap();
    assert_eq!(parse_openai_payload(&code_err).unwrap_err(), "bad key");
    let empty: Value = serde_json::from_str(r#"{"data": []}"#).unwrap();
    // 空数组在 JS 里为真值 → data 被选中 → 走「未知格式」分支（sheengo 同行为）
    assert!(parse_openai_payload(&empty).unwrap_err().contains("无法识别"));
    let no_keys: Value = serde_json::from_str(r#"{"foo": 1}"#).unwrap();
    assert!(parse_openai_payload(&no_keys).unwrap_err().contains("无法识别"));
    let bare: Value = serde_json::from_str(r#"{}"#).unwrap();
    assert!(parse_openai_payload(&bare).unwrap_err().contains("没有返回任何图片"));
    let gem: Value = serde_json::from_str(
        r#"{"candidates":[{"content":{"parts":[{"inlineData":{"mimeType":"image/png","data":"QUJD"}}]}}]}"#,
    )
    .unwrap();
    assert_eq!(parse_gemini_payload(&gem).unwrap(), vec!["data:image/png;base64,QUJD"]);
    let blocked: Value = serde_json::from_str(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#).unwrap();
    assert!(parse_gemini_payload(&blocked).unwrap_err().contains("SAFETY"));
}

#[test]
fn base_url_rules() {
    assert_eq!(openai_api_url("https://api.openai.com", "/images/generations"), "https://api.openai.com/v1/images/generations");
    assert_eq!(openai_api_url("https://relay.example.com/v1/", "/images/edits"), "https://relay.example.com/v1/images/edits");
    assert_eq!(gemini_base_url("https://generativelanguage.googleapis.com"), "https://generativelanguage.googleapis.com/v1beta");
    assert_eq!(gemini_base_url("https://proxy.example.com/v1beta"), "https://proxy.example.com/v1beta");
    assert_eq!(gemini_model_name("models/gemini-2.5-flash"), "gemini-2.5-flash");
}

#[test]
fn channel_proxy_resolution_rules() {
    // 渠道级优先（含 trim）。
    assert_eq!(resolve_channel_proxy(" http://127.0.0.1:7890 ", "http://global:1"), Some("http://127.0.0.1:7890".to_string()));
    // 渠道留空回退全局（含 trim 与纯空白等价空）。
    assert_eq!(resolve_channel_proxy("", " http://global:1 "), Some("http://global:1".to_string()));
    assert_eq!(resolve_channel_proxy("   ", "http://global:1"), Some("http://global:1".to_string()));
    // 都空 = 直连（None，保持 reqwest 默认探测行为不变）。
    assert_eq!(resolve_channel_proxy("", ""), None);
    assert_eq!(resolve_channel_proxy("  ", "   "), None);
}

#[test]
fn ai_client_proxy_build_rules() {
    // 无代理：与旧版同构，构造成功。
    assert!(build_ai_client(300, None).is_ok());
    // 显式代理：http 与 socks5 都应可构造（socks 由 reqwest socks feature 接线）。
    assert!(build_ai_client(300, Some("http://127.0.0.1:7890")).is_ok());
    assert!(build_ai_client(300, Some("socks5://127.0.0.1:7891")).is_ok());
    // 非法地址：构造期报错且文案带原地址（normalize_proxy 已拦大多数，这里是最后防线）。
    let err = build_ai_client(300, Some("http://"));
    assert!(err.is_err());
    assert!(err.unwrap_err().contains("代理地址无效"));
}
