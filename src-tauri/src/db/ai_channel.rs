// 画布 AI 渠道域：生图服务渠道（多组 Base URL + Key）的存储与 CRUD。
// 一个渠道条目 = 名称 + 协议（openai 兼容 | gemini）+ Base URL + Key +
// 可选模型 + 每张价格；测速结果与故障状态（延迟 / 自动停用 / 限流冷却）
// 也挂在条目上，供画布设置页展示与生成时调度（ai.rs）。Key 落库即封存
// （2026-12-05，crate::secret：Windows DPAPI / Linux 本机密钥文件），列里
// 存的是带方案前缀的密文；前端只拿掩码与「是否已设 / 是否需要重新输入」，
// 编辑留空表示不修改。解封只在 Rust 侧发请求之前做。
use super::*;
use rusqlite::params;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

// ── schema（ensure_schema 调用，幂等） ──

pub(crate) const AI_CHANNEL_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS ai_channels (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    protocol TEXT NOT NULL,
    base_url TEXT NOT NULL,
    api_key TEXT NOT NULL,
    model TEXT DEFAULT '',
    text_model TEXT DEFAULT '',
    price REAL,
    currency TEXT DEFAULT '$',
    enabled INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'normal',
    last_error TEXT DEFAULT '',
    last_latency_ms INTEGER,
    last_tested_at TEXT DEFAULT '',
    cooldown_until_ms INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0,
    proxy TEXT DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
";

/// 调度与故障处理的 settings 种子（通用键值，前端经 set_settings_batch
/// 直写，Rust 生成时按同键读取）。
pub(crate) const AI_SCHEDULING_SETTING_SEED_SQL: &str = "
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_strategy', 'balance');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_balance_price_weight', '40');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_failover', '0');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_auto_disable_auth', '1');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_rate_limit_cooldown', '300');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_concurrency', '4');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_manual_channel_id', '');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_proxy', '');
INSERT OR IGNORE INTO settings (key, value) VALUES ('ai_text_model', '');
";

/// 旧单渠道配置迁移（幂等：ai_channels 非空即跳过）：把 ai_openai_* /
/// ai_gemini_* 的 Base URL + Key 各转成一条渠道，原 provider 对应的渠道
/// 排前；旧全局模型 ai_model 挂到 OpenAI 渠道（Gemini 模型命名体系不同，
/// 留空走全局默认）。
pub(crate) fn migrate_legacy_ai_channels(conn: &Connection) {
    let count: i64 = match conn.query_row("SELECT COUNT(*) FROM ai_channels", [], |row| row.get(0)) {
        Ok(v) => v,
        Err(error) => {
            log::error!("读取渠道条数失败，跳过旧配置迁移: {error}");
            return;
        }
    };
    if count > 0 {
        return;
    }
    let read = |key: &str| -> String {
        conn.query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .unwrap_or_default()
    };
    let provider = read("ai_provider");
    // (协议, 默认名, 官方默认 Base URL, Key 设置键, Base URL 设置键)
    let legacy: [(&str, &str, &str, &str, &str); 2] = [
        ("openai", "OpenAI 兼容", "https://api.openai.com", "ai_openai_key", "ai_openai_base"),
        ("gemini", "Gemini", "https://generativelanguage.googleapis.com", "ai_gemini_key", "ai_gemini_base"),
    ];
    let ordered: Vec<(&(&str, &str, &str, &str, &str), i64)> = if provider == "gemini" {
        vec![(&legacy[1], 0), (&legacy[0], 1)]
    } else {
        vec![(&legacy[0], 0), (&legacy[1], 1)]
    };
    let now = now_rfc3339();
    let mut migrated = 0usize;
    for ((protocol, name, default_base, key_setting, base_setting), order) in ordered {
        let key = read(key_setting);
        if key.trim().is_empty() {
            continue;
        }
        let base = {
            let b = read(base_setting);
            if b.trim().is_empty() { default_base.to_string() } else { b }
        };
        let model = if *protocol == "openai" { read("ai_model") } else { String::new() };
        // 封存不可用时跳过这条（旧设置项原样留着，下次启动再迁）——绝不把
        // 明文 Key 写进渠道表。
        let sealed = match crate::infra::secret::seal(&key) {
            Ok(sealed) => sealed,
            Err(error) => {
                log::error!("封存旧 {protocol} 渠道 Key 失败，暂不迁移：{error}");
                continue;
            }
        };
        if let Err(error) = conn.execute(
            "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, price, currency, enabled, status, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, '$', 1, 'normal', ?7, ?8, ?8)",
            params![uuid::Uuid::new_v4().to_string(), name, protocol, base, sealed, model, order, now],
        ) {
            log::error!("迁移旧 {protocol} 渠道配置失败: {error}");
            continue;
        }
        migrated += 1;
    }
    if migrated > 0 {
        log::info!("已把旧 AI 生图配置迁移为 {migrated} 条渠道");
    }
}

/// 把存量明文 Key 补封（幂等，每次启动执行）：覆盖旧库升级、旧备份导入、
/// 存储迁移三条路径——它们都可能带来封存功能上线前写入的明文行。
/// 封存不可用时整体放弃、不动任何行：明文保持可用（secret::open 对未封存
/// 值原样放行），下次启动再试。全部成功后顺手清掉旧单渠道时代遗留在
/// settings 表里的 Key 副本（已迁入渠道，那里是多余的明文）。
pub(crate) fn seal_plaintext_api_keys(conn: &Connection) {
    let rows: Vec<(String, String)> = {
        let Ok(mut stmt) = conn.prepare("SELECT id, api_key FROM ai_channels WHERE api_key <> ''")
        else {
            log::error!("读取渠道 Key 失败，跳过补封");
            return;
        };
        let collected = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .and_then(|rows| rows.collect::<Result<Vec<_>, _>>());
        match collected {
            Ok(rows) => rows,
            Err(error) => {
                log::error!("读取渠道 Key 失败，跳过补封：{error}");
                return;
            }
        }
    };
    let mut sealed_rows = Vec::new();
    for (id, key) in rows {
        if crate::infra::secret::is_sealed(&key) {
            continue;
        }
        match crate::infra::secret::seal(key.trim()) {
            Ok(sealed) => sealed_rows.push((id, sealed)),
            Err(error) => {
                log::error!("补封渠道 {id} 的 Key 失败，本次不动任何行：{error}");
                return;
            }
        }
    }
    let sealed_count = sealed_rows.len();
    for (id, sealed) in sealed_rows {
        if let Err(error) = conn.execute(
            "UPDATE ai_channels SET api_key = ?1 WHERE id = ?2",
            params![sealed, id],
        ) {
            log::error!("写入渠道 {id} 的封存 Key 失败：{error}");
            return;
        }
    }
    let settings_cleared = match conn.execute(
        "UPDATE settings SET value = '' WHERE value <> '' AND key IN ('ai_openai_key', 'ai_gemini_key', 'google_api_key')",
        [],
    ) {
        Ok(cleared) => cleared > 0,
        Err(error) => {
            log::error!("清理旧 Key 设置项失败：{error}");
            false
        }
    };
    // 渠道行与旧设置项都改完之后再清残留（顺序反了，设置项那页的旧页像
    // 会留在 WAL 里）。
    if sealed_count > 0 || settings_cleared {
        scrub_plaintext_remnants(conn);
    }
}

/// 补封后的尽力清理：UPDATE 只改写当前页，旧明文可能还躺在页内空闲区、
/// 空闲页或 WAL 的旧页像里，拿到库文件的人可以把它翻出来。VACUUM 把主库
/// 重建一遍（不带任何空闲页），再把 WAL 截到零长。只在确有改动时执行
/// （每个库至多一次）；失败只记日志——封存本身已经生效，这只是清除残留。
/// VACUUM 不能在事务里跑：调用方正处在事务中就跳过（已知调用路径都不会）。
fn scrub_plaintext_remnants(conn: &Connection) {
    if !conn.is_autocommit() {
        log::warn!("[secret] 正处在事务中，跳过明文残留清理");
        return;
    }
    if let Err(error) = conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);") {
        log::warn!("[secret] 清理明文残留失败：{error}");
    }
}

// ── 行读取 ──

fn row_to_channel(row: &rusqlite::Row) -> rusqlite::Result<Value> {
    let stored: String = row.get(4)?;
    let key = crate::infra::secret::key_status(&stored);
    Ok(json!({
        "id": row.get::<_, String>(0)?,
        "name": row.get::<_, String>(1)?,
        "protocol": row.get::<_, String>(2)?,
        "baseUrl": row.get::<_, String>(3)?,
        // 明文预览只在解得开时给出；已锁（库是从别的电脑 / 系统账户迁来
        // 的）时前端提示重新输入，输入新 Key 即重新封存。
        "apiKeyPreview": key.plaintext.as_deref().map(make_key_preview).unwrap_or_default(),
        "apiKeySet": key.set,
        "apiKeyLocked": key.locked,
        "model": row.get::<_, String>(5)?,
        "price": row.get::<_, Option<f64>>(6)?,
        "currency": row.get::<_, String>(7)?,
        "enabled": row.get::<_, i64>(8)? != 0,
        "status": row.get::<_, String>(9)?,
        "lastError": row.get::<_, String>(10)?,
        "lastLatencyMs": row.get::<_, Option<i64>>(11)?,
        "lastTestedAt": row.get::<_, String>(12)?,
        "cooldownUntilMs": row.get::<_, i64>(13)?,
        "sortOrder": row.get::<_, i64>(14)?,
        "proxy": row.get::<_, String>(15)?,
        "textModel": row.get::<_, String>(16)?,
    }))
}

const CHANNEL_COLS: &str =
    "id, name, protocol, base_url, api_key, model, price, currency, enabled, status, \
     last_error, last_latency_ms, last_tested_at, cooldown_until_ms, sort_order, proxy, text_model";

pub(crate) fn list_channels_internal(conn: &Connection) -> Result<Vec<Value>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {CHANNEL_COLS} FROM ai_channels ORDER BY sort_order ASC, created_at ASC"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_channel)
        .map_err(|e| e.to_string())?;
    let mut channels = Vec::new();
    for row in rows {
        channels.push(row.map_err(|e| e.to_string())?);
    }
    Ok(channels)
}

fn normalize_protocol(protocol: &str) -> Result<String, String> {
    match protocol.trim().to_lowercase().as_str() {
        "openai" => Ok("openai".to_string()),
        "gemini" => Ok("gemini".to_string()),
        _ => Err("协议类型无效，应为 openai 或 gemini".to_string()),
    }
}

fn normalize_price(price: Option<f64>) -> Result<Option<f64>, String> {
    match price {
        None => Ok(None),
        Some(v) if v.is_finite() && v >= 0.0 => Ok(Some(v)),
        Some(v) => Err(format!("价格无效：{v}")),
    }
}

/// 代理地址归一：留空 = 不走代理（回退全局默认 ai_proxy）；非空必须是
/// http(s):// 或 socks5(h):// 且能被 reqwest 解析为代理 URL——存前先拦，
/// 免得生成/测速时才报「HTTP 客户端初始化失败」这种不指因的错误。
pub(crate) fn normalize_proxy(proxy: &str) -> Result<String, String> {
    let trimmed = proxy.trim().to_string();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let ok_scheme = ["http://", "https://", "socks5://", "socks5h://"]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix));
    if !ok_scheme {
        return Err("代理地址无效：需以 http://、https:// 或 socks5:// 开头".to_string());
    }
    match reqwest::Proxy::all(&trimmed) {
        Ok(_) => Ok(trimmed),
        Err(e) => Err(format!("代理地址无效（{trimmed}）：{e}")),
    }
}

// ── CRUD 命令 ──

#[tauri::command]
pub fn list_ai_channels(app: AppHandle) -> Result<Vec<Value>, String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    list_channels_internal(&conn)
}

#[tauri::command]
pub fn create_ai_channel(
    app: AppHandle,
    name: String,
    protocol: String,
    base_url: String,
    api_key: String,
    model: String,
    text_model: String,
    price: Option<f64>,
    currency: String,
    proxy: String,
) -> Result<Vec<Value>, String> {
    let protocol = normalize_protocol(&protocol)?;
    let name = name.trim().to_string();
    let name = if name.is_empty() {
        if protocol == "gemini" { "Gemini".to_string() } else { "OpenAI 兼容".to_string() }
    } else {
        name
    };
    let base_url = base_url.trim().to_string();
    if base_url.is_empty() {
        return Err("Base URL 不能为空".to_string());
    }
    let api_key = api_key.trim().to_string();
    if api_key.is_empty() {
        return Err("API Key 不能为空".to_string());
    }
    let api_key =
        crate::infra::secret::seal(&api_key).map_err(|error| format!("API Key 封存失败：{error}"))?;
    let price = normalize_price(price)?;
    let currency = currency.trim().to_string();
    let currency = if currency.is_empty() {
        "$".to_string()
    } else {
        currency
    };
    let proxy = normalize_proxy(&proxy)?;
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_rfc3339();
    conn.execute(
        "INSERT INTO ai_channels (id, name, protocol, base_url, api_key, model, text_model, price, currency, enabled, status, sort_order, proxy, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1,
                 COALESCE((SELECT MAX(sort_order) FROM ai_channels), -1) + 1, ?10, ?11, ?11)",
        params![id, name, protocol, base_url, api_key, model.trim(), text_model.trim(), price, currency, proxy, now],
    )
    .map_err(|e| e.to_string())?;
    // 契约：成功后返回全量列表（前端 store 以返回值整体替换 aiChannels，
    // dev mock 同语义——曾误返单行对象，前端当数组 .filter 当场渲染崩溃，
    // 设置页必现「界面出现异常」，2026-11-18 实证）。
    list_channels_internal(&conn)
}

#[tauri::command]
pub fn update_ai_channel(
    app: AppHandle,
    id: String,
    name: String,
    protocol: String,
    base_url: String,
    api_key: Option<String>,
    model: String,
    text_model: String,
    price: Option<f64>,
    currency: String,
    proxy: String,
) -> Result<Vec<Value>, String> {
    let protocol = normalize_protocol(&protocol)?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("渠道名称不能为空".to_string());
    }
    let base_url = base_url.trim().to_string();
    if base_url.is_empty() {
        return Err("Base URL 不能为空".to_string());
    }
    let price = normalize_price(price)?;
    let currency = currency.trim().to_string();
    let currency = if currency.is_empty() { "$".to_string() } else { currency };
    let proxy = normalize_proxy(&proxy)?;
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    update_channel_row(
        &conn,
        &id,
        &ChannelUpdate {
            name: &name,
            protocol: &protocol,
            base_url: &base_url,
            api_key: api_key.as_deref(),
            model: &model,
            text_model: &text_model,
            price,
            currency: &currency,
            proxy: &proxy,
        },
    )?;
    // 契约同 create_ai_channel：返回全量列表（见其注释的事故记录）。
    list_channels_internal(&conn)
}

/// 渠道更新入参（校验后的干净值；api_key = None 或空白表示不修改）。
pub(crate) struct ChannelUpdate<'a> {
    pub name: &'a str,
    pub protocol: &'a str,
    pub base_url: &'a str,
    pub api_key: Option<&'a str>,
    pub model: &'a str,
    /// 文本模型（2026-12-04 文本 AI）：与生图 model 并列，变更不重置
    /// 测速/故障状态（不影响连接方式）。
    pub text_model: &'a str,
    pub price: Option<f64>,
    pub currency: &'a str,
    pub proxy: &'a str,
}

/// 渠道更新核心（命令层与测试共用）：Key 留空 = 不修改；协议、Base URL
/// 或代理变更 = 连接方式变了，旧测速/故障状态失效重置。两条 SQL 的占位符
/// 各自连续编号（rusqlite 按序绑定，跳号占位符会参数错位/数量不符——历史 bug）。
pub(crate) fn update_channel_row(conn: &Connection, id: &str, input: &ChannelUpdate) -> Result<(), String> {
    let (old_protocol, old_base_url, old_proxy): (String, String, String) = conn
        .query_row(
            "SELECT protocol, base_url, proxy FROM ai_channels WHERE id = ?1",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| format!("渠道不存在：{id}"))?;
    let endpoint_changed =
        old_protocol != input.protocol || old_base_url != input.base_url || old_proxy != input.proxy;
    let reset_latency = if endpoint_changed { "NULL" } else { "last_latency_ms" };
    let reset_tested = if endpoint_changed { "''" } else { "last_tested_at" };
    let now = now_rfc3339();
    // Key 留空 = 不修改；非空即封存后落库（列里从不出现明文）。
    let new_key = input.api_key.unwrap_or_default().trim().to_string();
    let new_key = if new_key.is_empty() {
        None
    } else {
        Some(crate::infra::secret::seal(&new_key).map_err(|error| format!("API Key 封存失败：{error}"))?)
    };
    let affected = if let Some(sealed_key) = new_key {
        conn.execute(
            &format!(
                "UPDATE ai_channels SET name = ?1, protocol = ?2, base_url = ?3, model = ?4, text_model = ?5, price = ?6, currency = ?7, api_key = ?8, proxy = ?9,
                 last_latency_ms = {reset_latency}, last_tested_at = {reset_tested}, status = 'normal', last_error = '', cooldown_until_ms = 0,
                 updated_at = ?10 WHERE id = ?11"
            ),
            params![input.name, input.protocol, input.base_url, input.model.trim(), input.text_model.trim(), input.price, input.currency, sealed_key, input.proxy, now, id],
        )
    } else {
        conn.execute(
            &format!(
                "UPDATE ai_channels SET name = ?1, protocol = ?2, base_url = ?3, model = ?4, text_model = ?5, price = ?6, currency = ?7, proxy = ?8,
                 last_latency_ms = {reset_latency}, last_tested_at = {reset_tested}, status = 'normal', last_error = '', cooldown_until_ms = 0,
                 updated_at = ?9 WHERE id = ?10"
            ),
            params![input.name, input.protocol, input.base_url, input.model.trim(), input.text_model.trim(), input.price, input.currency, input.proxy, now, id],
        )
    };
    affected.map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_ai_channel(app: AppHandle, id: String) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM ai_channels WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 渠道排序：按前端传入的 id 顺序重写 sort_order（拖拽排序）。写序收口
/// 于 db::write_id_order（单条 CASE UPDATE 自原子，替代此前手搓事务循环；
/// INTEGER 列收整数 f64 无损）。updated_at 此前随排序触碰，但它是只写
/// 元数据且无任何读取方（CHANNEL_COLS 不含该列），收口后不再刷新。
#[tauri::command]
pub fn reorder_ai_channels(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    write_id_order(&conn, "ai_channels", &ids, |i, _| i as f64)?;
    Ok(())
}

#[tauri::command]
pub fn set_ai_channel_enabled(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    // 手动重新启用视为用户确认渠道可用：清除自动停用状态、错误文案与
    // 限流冷却（否则启用后仍被调度跳过）；测速记录保留，仍按历史延迟
    // 参与调度。
    conn.execute(
        "UPDATE ai_channels SET enabled = ?1,
         status = CASE WHEN ?1 = 1 THEN 'normal' ELSE status END,
         last_error = CASE WHEN ?1 = 1 THEN '' ELSE last_error END,
         cooldown_until_ms = CASE WHEN ?1 = 1 THEN 0 ELSE cooldown_until_ms END,
         updated_at = ?2 WHERE id = ?3",
        params![enabled as i64, now_rfc3339(), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 手动恢复渠道故障状态（设置页渠道行「恢复」按钮）：清自动停用标记、
/// 错误文案与限流冷却，不动启用开关与测速记录——语义与重新启用时的
/// 清理一致，但开关保持原样（2026-11-06：此前冷却中的渠道在设置页
/// 无状态展示也无恢复入口，用户只能靠关开开关碰运气）。
#[tauri::command]
pub fn restore_ai_channel(app: AppHandle, id: String) -> Result<(), String> {
    let state = app.state::<DbState>();
    let conn = state.conn.lock().map_err(|e| e.to_string())?;
    restore_channel_internal(&conn, &id)
}

/// 恢复核心（命令层与测试共用，同 update_channel_row 惯例）。
pub(crate) fn restore_channel_internal(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE ai_channels SET status = 'normal', last_error = '', cooldown_until_ms = 0, \
         updated_at = ?1 WHERE id = ?2",
        params![now_rfc3339(), id],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
