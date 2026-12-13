    use crate::db::{
        ensure_schema, list_channels_internal, migrate_legacy_ai_channels, normalize_proxy,
        restore_channel_internal, seal_plaintext_api_keys, update_channel_row,
        AI_CHANNEL_SCHEMA_SQL, AI_SCHEDULING_SETTING_SEED_SQL, ChannelUpdate, Connection,
    };
    use crate::infra::secret;

    fn conn_with_legacy(provider: &str, openai_key: &str, gemini_key: &str) -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('ai_provider', ?1)",
            [provider],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('ai_openai_key', ?1)",
            [openai_key],
        )
        .unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('ai_gemini_key', ?1)",
            [gemini_key],
        )
        .unwrap();
        conn
    }

    fn channels(conn: &Connection) -> Vec<(String, i64)> {
        let mut stmt = conn
            .prepare("SELECT protocol, sort_order FROM ai_channels ORDER BY sort_order ASC")
            .unwrap();
        stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    #[test]
    fn legacy_both_keys_migrate_with_provider_first() {
        let conn = conn_with_legacy("openai", "sk-legacy", "g-legacy");
        migrate_legacy_ai_channels(&conn);
        assert_eq!(channels(&conn), vec![("openai".into(), 0), ("gemini".into(), 1)]);
        // 旧全局模型挂到 OpenAI 渠道
        let model: String = conn
            .query_row("SELECT model FROM ai_channels WHERE protocol = 'openai'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(model, "");
    }

    #[test]
    fn legacy_gemini_provider_orders_gemini_first() {
        let conn = conn_with_legacy("gemini", "sk-legacy", "g-legacy");
        migrate_legacy_ai_channels(&conn);
        assert_eq!(channels(&conn), vec![("gemini".into(), 0), ("openai".into(), 1)]);
    }

    #[test]
    fn legacy_migration_is_idempotent_and_skips_empty_keys() {
        let conn = conn_with_legacy("openai", "sk-legacy", "");
        migrate_legacy_ai_channels(&conn);
        assert_eq!(channels(&conn).len(), 1);
        // 非空表再跑一遍不再追加
        migrate_legacy_ai_channels(&conn);
        assert_eq!(channels(&conn).len(), 1);
        // 完全没有旧配置时不建渠道
        let fresh = conn_with_legacy("openai", "", "");
        migrate_legacy_ai_channels(&fresh);
        assert_eq!(channels(&fresh).len(), 0);
    }

    #[test]
    fn ensure_schema_seeds_scheduling_settings() {
        let conn = Connection::open_in_memory().unwrap();
        // settings 表由主 schema 建（ensure_schema 先建表后执行种子 SQL），
        // 这里按同一顺序复刻两条批次。
        conn.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);")
            .unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        conn.execute_batch(AI_SCHEDULING_SETTING_SEED_SQL).unwrap();
        let strategy: String = conn
            .query_row("SELECT value FROM settings WHERE key = 'ai_strategy'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(strategy, "balance");
        let concurrency: String = conn
            .query_row("SELECT value FROM settings WHERE key = 'ai_concurrency'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(concurrency, "4");
        // 全局默认代理种子：空 = 默认直连（渠道级 proxy 优先于此）。
        let ai_proxy: String = conn
            .query_row("SELECT value FROM settings WHERE key = 'ai_proxy'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ai_proxy, "");
    }

    /// 钉住 update_channel_row 两条 SQL（不改 Key / 改 Key）的绑定正确性：
    /// 历史版本用跳号占位符导致参数错位（Key 与 updated_at 互换）。
    fn seed_channel(conn: &Connection) {
        conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, price, currency, \
             enabled, status, last_error, last_latency_ms, last_tested_at, cooldown_until_ms, sort_order, created_at, updated_at) \
             VALUES ('ch-1', '旧名', 'openai', 'https://old.example.com', 'sk-old-key', 'old-model', 0.5, '$', \
             1, 'auto_disabled', '认证失败', 1234, '2026-01-01T00:00:00Z', 999, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
    }

    fn read_channel(conn: &Connection) -> (String, String, String, String, Option<i64>, String) {
        conn.query_row(
            "SELECT name, api_key, status, last_error, last_latency_ms, model FROM ai_channels WHERE id = 'ch-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .unwrap()
    }

    #[test]
    fn update_channel_row_without_key_keeps_key_and_restores_status() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        seed_channel(&conn);
        update_channel_row(
            &conn,
            "ch-1",
            &ChannelUpdate {
                name: "新名",
                protocol: "openai",
                base_url: "https://old.example.com",
                api_key: Some(""),
                model: "new-model",
                text_model: "gpt-4o",
                price: Some(0.25),
                currency: "¥",
                proxy: "",
            },
        )
        .unwrap();
        let (name, api_key, status, last_error, latency, model) = read_channel(&conn);
        assert_eq!(name, "新名");
        // Key 留空 = 保留原值（历史 bug 会把它换成 updated_at 时间戳）
        assert_eq!(api_key, "sk-old-key");
        assert_eq!(model, "new-model");
        // 文本模型随更新落列（2026-12-04 文本 AI）
        let text_model: String = conn
            .query_row("SELECT text_model FROM ai_channels WHERE id = 'ch-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(text_model, "gpt-4o");
        // endpoint 未变更：测速记录保留
        assert_eq!(latency, Some(1234));
        // 保存即视为配置确认：故障状态恢复
        assert_eq!(status, "normal");
        assert_eq!(last_error, "");
    }

    #[test]
    fn update_channel_row_with_key_updates_key_and_endpoint_change_resets_latency() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        seed_channel(&conn);
        update_channel_row(
            &conn,
            "ch-1",
            &ChannelUpdate {
                name: "新名",
                protocol: "gemini",
                base_url: "https://new.example.com",
                api_key: Some("sk-new-key"),
                model: "new-model",
                text_model: "",
                price: None,
                currency: "$",
                proxy: "",
            },
        )
        .unwrap();
        let (name, api_key, _status, last_error, latency, _model) = read_channel(&conn);
        assert_eq!(name, "新名");
        // 落库的是封存值：列里不出现明文，解封后才是用户输入的 Key
        // （2026-12-05 起；此前端到端存的就是明文）。
        assert!(secret::is_sealed(&api_key), "列里应存封存值");
        assert!(!api_key.contains("sk-new-key"), "列里不得出现明文：{api_key}");
        assert_eq!(secret::open(&api_key).unwrap(), "sk-new-key");
        assert_eq!(last_error, "");
        // 协议/URL 变更：旧测速记录失效（置 NULL，与实现的有意语义一致）
        assert_eq!(latency, None);
        let is_null: i64 = conn
            .query_row("SELECT last_latency_ms IS NULL FROM ai_channels WHERE id = 'ch-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(is_null, 1);
    }

    #[test]
    fn update_channel_row_missing_id_errors() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        let err = update_channel_row(
            &conn,
            "no-such",
            &ChannelUpdate {
                name: "x",
                protocol: "openai",
                base_url: "https://x.example.com",
                api_key: None,
                model: "",
                text_model: "",
                price: None,
                currency: "$",
                proxy: "",
            },
        )
        .unwrap_err();
        assert!(err.contains("渠道不存在"));
    }

    /// 恢复命令核心：三清（自动停用/错误文案/限流冷却）且两不动（启用
    /// 开关/测速记录）——设置页「恢复」按钮的语义钉住。
    #[test]
    fn restore_channel_clears_fault_state_only() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        seed_channel(&conn); // auto_disabled + last_error + cooldown=999 + latency=1234
        // 手动停用：enabled=0，恢复不应替用户打开开关
        conn.execute("UPDATE ai_channels SET enabled = 0 WHERE id = 'ch-1'", []).unwrap();
        restore_channel_internal(&conn, "ch-1").unwrap();
        let (status, last_error, cooldown, enabled, latency): (String, String, i64, i64, Option<i64>) = conn
            .query_row(
                "SELECT status, last_error, cooldown_until_ms, enabled, last_latency_ms FROM ai_channels WHERE id = 'ch-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(status, "normal");
        assert_eq!(last_error, "");
        assert_eq!(cooldown, 0);
        assert_eq!(enabled, 0, "恢复不动启用开关");
        assert_eq!(latency, Some(1234), "测速记录保留，仍按历史延迟参与调度");
    }

    /// 渠道级代理：UPDATE 落库、改代理与改 Base URL 同语义重置测速记录、
    /// 不改代理保留测速记录（endpoint_changed 判定纳入 proxy 的钉子）。
    #[test]
    fn update_channel_row_writes_proxy_and_change_resets_latency() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        seed_channel(&conn); // auto_disabled + latency=1234
        let proxy_of = |conn: &Connection| -> String {
            conn.query_row("SELECT proxy FROM ai_channels WHERE id = 'ch-1'", [], |r| r.get(0))
                .unwrap()
        };
        // 写入代理：落库 + endpoint 变更重置故障与测速状态。
        update_channel_row(
            &conn,
            "ch-1",
            &ChannelUpdate {
                name: "旧名",
                protocol: "openai",
                base_url: "https://old.example.com",
                api_key: Some(""),
                model: "old-model",
                text_model: "",
                price: Some(0.5),
                currency: "$",
                proxy: "http://127.0.0.1:7890",
            },
        )
        .unwrap();
        assert_eq!(proxy_of(&conn), "http://127.0.0.1:7890");
        let latency: Option<i64> = conn
            .query_row("SELECT last_latency_ms FROM ai_channels WHERE id = 'ch-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(latency, None, "代理变更 = 连接方式变了，旧测速记录失效");
        // 代理不变（空串保存即清除，但本次重置后无延迟可保）：直接再造一条
        // 测速记录后按同代理保存，测速记录应保留。
        conn.execute(
            "UPDATE ai_channels SET last_latency_ms = 567 WHERE id = 'ch-1'",
            [],
        )
        .unwrap();
        update_channel_row(
            &conn,
            "ch-1",
            &ChannelUpdate {
                name: "旧名",
                protocol: "openai",
                base_url: "https://old.example.com",
                api_key: Some(""),
                model: "old-model",
                text_model: "",
                price: Some(0.5),
                currency: "$",
                proxy: "http://127.0.0.1:7890",
            },
        )
        .unwrap();
        let latency: Option<i64> = conn
            .query_row("SELECT last_latency_ms FROM ai_channels WHERE id = 'ch-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(latency, Some(567), "代理未变：测速记录保留");
        // 空串清除代理：同样视为 endpoint 变更。
        update_channel_row(
            &conn,
            "ch-1",
            &ChannelUpdate {
                name: "旧名",
                protocol: "openai",
                base_url: "https://old.example.com",
                api_key: Some(""),
                model: "old-model",
                text_model: "",
                price: Some(0.5),
                currency: "$",
                proxy: "",
            },
        )
        .unwrap();
        assert_eq!(proxy_of(&conn), "", "空串 = 清除渠道级代理");
    }

    /// 代理地址归一：白名单前缀 + reqwest 可解析双重校验，存前先拦。
    #[test]
    fn normalize_proxy_accepts_supported_schemes_and_rejects_others() {
        // 留空/纯空白 = 不走代理。
        assert_eq!(normalize_proxy("").unwrap(), "");
        assert_eq!(normalize_proxy("   ").unwrap(), "");
        // 四种合法协议（trim 归一）。
        assert_eq!(normalize_proxy(" http://127.0.0.1:7890 ").unwrap(), "http://127.0.0.1:7890");
        assert_eq!(normalize_proxy("https://proxy.example.com").unwrap(), "https://proxy.example.com");
        assert_eq!(normalize_proxy("socks5://127.0.0.1:7891").unwrap(), "socks5://127.0.0.1:7891");
        assert_eq!(normalize_proxy("socks5h://127.0.0.1:7891").unwrap(), "socks5h://127.0.0.1:7891");
        // 非法前缀 / 缺 host：报错文案可指因。
        for bad in ["ftp://127.0.0.1:21", "127.0.0.1:7890", "http://", "socks4://127.0.0.1:1080"] {
            let err = normalize_proxy(bad).unwrap_err();
            assert!(err.contains("代理地址无效"), "非法地址 {bad} 应报「代理地址无效」，实际：{err}");
        }
    }

    // ── Key 封存（2026-12-05） ──

    /// 列里某行的封存状态 + 解封结果。
    fn stored_key(conn: &Connection, id: &str) -> String {
        conn.query_row("SELECT api_key FROM ai_channels WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    }

    fn file_bytes(path: &std::path::Path) -> Vec<u8> {
        std::fs::read(path).unwrap_or_default()
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|window| window == needle)
    }

    /// 核心性质：用户输入的明文 Key 从不出现在库文件里（主库与 WAL 逐字节
    /// 搜索），落库的封存值解封后等于输入。文件型库 + WAL——与应用 init_db
    /// 同一日志模式，内存库看不到磁盘残留。
    #[test]
    fn update_channel_row_never_writes_the_plaintext_key_to_disk() {
        let dir = std::env::temp_dir().join(format!("mofang-seal-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("data.db");
        let wal_path = dir.join("data.db-wal");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;").unwrap();
        conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
        let secret_key = "sk-live-PLAINTEXT-MUST-NOT-REACH-DISK-0123456789";
        conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, enabled, status, sort_order, created_at, updated_at)
             VALUES ('ch-1', '渠道', 'openai', 'https://x.example', '', 1, 'normal', 0, '', '')",
            [],
        )
        .unwrap();
    update_channel_row(
        &conn,
        "ch-1",
        &ChannelUpdate {
            name: "渠道",
            protocol: "openai",
            base_url: "https://x.example",
            api_key: Some(secret_key),
            model: "",
            text_model: "",
            price: None,
            currency: "$",
            proxy: "",
        },
    )
    .unwrap();

    let sealed = stored_key(&conn, "ch-1");
    assert!(secret::is_sealed(&sealed), "列里应存封存值");
    assert_eq!(secret::open(&sealed).unwrap(), secret_key);
    assert!(
        !contains(&file_bytes(&db_path), secret_key.as_bytes()),
        "主库文件里出现了明文 Key"
    );
    assert!(
        !contains(&file_bytes(&wal_path), secret_key.as_bytes()),
        "WAL 文件里出现了明文 Key"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 设置页拿到的状态：解得开给掩码、不给明文；解不开（库是从别的电脑 /
/// 系统账户迁来的）标记「需要重新输入」；重新输入后换成本机封存值。
#[test]
fn channel_list_marks_locked_keys_and_resealing_unlocks() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(AI_CHANNEL_SCHEMA_SQL).unwrap();
    seed_channel(&conn); // 明文 sk-old-key（旧库形态，解得开）
    conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, enabled, status, sort_order, created_at, updated_at)
             VALUES ('ch-locked', '迁移来的', 'openai', 'https://x.example', 'sealed:v1:quantum:AAAA', 1, 'normal', 1, '', '')",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, enabled, status, sort_order, created_at, updated_at)
             VALUES ('ch-empty', '没填', 'openai', 'https://x.example', '', 1, 'normal', 2, '', '')",
            [],
        )
        .unwrap();
    let by_id = |conn: &Connection| -> std::collections::HashMap<String, serde_json::Value> {
        list_channels_internal(conn)
            .unwrap()
            .into_iter()
            .map(|channel| (channel["id"].as_str().unwrap().to_string(), channel))
            .collect()
    };
    let channels = by_id(&conn);
    let unlocked = &channels["ch-1"];
    assert_eq!(unlocked["apiKeySet"], true);
    assert_eq!(unlocked["apiKeyLocked"], false);
    // 短于 12 字符的 Key 掩码即全文（make_key_preview 的既有口径）。
    assert_eq!(unlocked["apiKeyPreview"], "sk-old-key");
    assert!(
        unlocked.get("apiKey").is_none(),
        "列表载荷不得带明文 Key 字段"
    );
    let locked = &channels["ch-locked"];
    assert_eq!(locked["apiKeySet"], true, "有值（只是解不开）");
    assert_eq!(locked["apiKeyLocked"], true, "解不开应标记为需要重新输入");
    assert_eq!(locked["apiKeyPreview"], "", "解不开不给预览");
    let empty = &channels["ch-empty"];
    assert_eq!(empty["apiKeySet"], false);
    assert_eq!(empty["apiKeyLocked"], false);

    // 重新输入：换成本机封存值，状态回到已保存。
    update_channel_row(
        &conn,
        "ch-locked",
        &ChannelUpdate {
            name: "迁移来的",
            protocol: "openai",
            base_url: "https://x.example",
            api_key: Some("sk-entered-again"),
            model: "",
            text_model: "",
            price: None,
            currency: "$",
            proxy: "",
        },
    )
    .unwrap();
    assert_eq!(
        secret::open(&stored_key(&conn, "ch-locked")).unwrap(),
        "sk-entered-again"
    );
    let channels = by_id(&conn);
    assert_eq!(channels["ch-locked"]["apiKeyLocked"], false);
    assert_eq!(channels["ch-locked"]["apiKeyPreview"], "sk-enter...gain");
}

/// 启动补封：存量明文行变成封存值（解封后与原值一致）、旧单渠道时代
/// 遗留在 settings 表里的 Key 副本被清空、明文不再残留于库文件、幂等。
#[test]
fn seal_plaintext_api_keys_seals_rows_clears_legacy_settings_and_is_idempotent() {
    let dir = std::env::temp_dir().join(format!("mofang-seal-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("data.db");
    let wal_path = dir.join("data.db-wal");
    let conn = Connection::open(&db_path).unwrap();
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
        .unwrap();
    ensure_schema(&conn).unwrap();
    // 封存功能上线前写入的旧库：渠道行明文 + 旧设置项里的 Key 副本。
    conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, enabled, status, sort_order, created_at, updated_at)
             VALUES ('legacy-1', '旧渠道', 'openai', 'https://x.example', 'sk-legacy-row-PLAINTEXT', 1, 'normal', 0, '', '')",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('ai_openai_key', 'sk-legacy-setting-PLAINTEXT')",
            [],
        )
        .unwrap();
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('ai_provider', 'openai')",
        [],
    )
    .unwrap();
    // 模拟一次检查点：让明文页像落进主库文件（不只是待在 WAL 里）。
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    assert!(
        contains(&file_bytes(&db_path), b"sk-legacy-row-PLAINTEXT"),
        "前置：明文应已在主库文件里"
    );

    seal_plaintext_api_keys(&conn);

    let sealed = stored_key(&conn, "legacy-1");
    assert!(secret::is_sealed(&sealed), "补封后列里应是封存值");
    assert_eq!(secret::open(&sealed).unwrap(), "sk-legacy-row-PLAINTEXT");
    let legacy: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'ai_openai_key'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(legacy, "", "旧 Key 设置项是多余的明文副本，应清空");
    let provider: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'ai_provider'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(provider, "openai", "非 Key 设置项不受影响");
    // 残留清理：主库与 WAL 里都搜不到旧明文（渠道行与设置项两处）。
    assert!(
        !contains(&file_bytes(&db_path), b"sk-legacy-row-PLAINTEXT"),
        "主库残留渠道行明文"
    );
    assert!(
        !contains(&file_bytes(&wal_path), b"sk-legacy-row-PLAINTEXT"),
        "WAL 残留渠道行明文"
    );
    assert!(
        !contains(&file_bytes(&db_path), b"sk-legacy-setting-PLAINTEXT"),
        "主库残留设置项明文"
    );
    assert!(
        !contains(&file_bytes(&wal_path), b"sk-legacy-setting-PLAINTEXT"),
        "WAL 残留设置项明文"
    );

    // 幂等：再跑一遍不改写任何封存值。
    seal_plaintext_api_keys(&conn);
    assert_eq!(stored_key(&conn, "legacy-1"), sealed);
    std::fs::remove_dir_all(&dir).ok();
}

/// 旧单渠道配置迁入渠道表时即封存（明文不经过渠道表）。
#[test]
fn migrate_legacy_ai_channels_seals_keys_on_the_way_in() {
    let conn = conn_with_legacy("openai", "sk-legacy", "g-legacy");
    migrate_legacy_ai_channels(&conn);
    for (protocol, expected) in [("openai", "sk-legacy"), ("gemini", "g-legacy")] {
        let stored: String = conn
            .query_row(
                "SELECT api_key FROM ai_channels WHERE protocol = ?1",
                [protocol],
                |r| r.get(0),
            )
            .unwrap();
        assert!(secret::is_sealed(&stored), "{protocol} 渠道应存封存值");
        assert!(!stored.contains(expected));
        assert_eq!(secret::open(&stored).unwrap(), expected);
    }
}
