// 模型清单拉取（设置页渠道行「获取模型列表」辅助，2026-11-18）：OpenAI
// 兼容 GET {base}/models、Gemini GET {base}/v1beta/models。与生成/测速
// 同一安全边界——Key 只在 Rust 侧读取拼头，绝不回传前端；与测速同构的
// 短锁读配置 + 网络阶段不持锁 + 渠道级 > 全局的两级代理回退。清单仅作
// 填模型字段的展示辅助，失败如实报错不落库。
use super::*;

/// OpenAI 兼容 /models 响应解析：data[].id，排序去重。非标准信封的
/// 中转站若把清单放在 models[]（条目取 id 或 name 字段），作宽容回退。
fn parse_openai_models(payload: &Value) -> Vec<String> {
    let mut models: Vec<String> = payload
        .get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(|v| v.as_str()))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if models.is_empty() {
        if let Some(arr) = payload.get("models").and_then(|d| d.as_array()) {
            for m in arr {
                for field in ["id", "name"] {
                    if let Some(s) = m.get(field).and_then(|v| v.as_str()) {
                        let s = s.trim();
                        if !s.is_empty() {
                            models.push(s.to_string());
                            break;
                        }
                    }
                }
            }
        }
    }
    models.sort();
    models.dedup();
    models
}

/// Gemini /models 响应解析：models[].name 去 "models/" 前缀，只保留
/// 支持 generateContent 的条目（生图走的是这个端点）；字段缺省视为
/// 支持（部分中转站不回该字段，一刀切过滤会清空清单）。
fn parse_gemini_models(payload: &Value) -> Vec<String> {
    let mut models: Vec<String> = payload
        .get("models")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|m| {
                    let methods = m.get("supportedGenerationMethods").and_then(|v| v.as_array());
                    match methods {
                        None => true,
                        Some(list) => list.iter().any(|v| v.as_str() == Some("generateContent")),
                    }
                })
                .filter_map(|m| m.get("name").and_then(|v| v.as_str()))
                .map(|s| s.trim().trim_start_matches("models/").to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    models.sort();
    models.dedup();
    models
}

/// 非成功响应统一转用户可见文案（与测速同语义）。
fn status_or_message(status: u16, payload: &Value) -> String {
    let msg = read_api_error_message(payload);
    if msg.is_empty() {
        status_error(status).unwrap_or_else(|| format!("请求失败（HTTP {status}）"))
    } else {
        msg
    }
}

/// 拉取渠道可用模型清单。清单是轻元数据请求，超时钳到 60s 上限——
/// 沿用生成超时下限，但不允许慢代理把按钮拖到生成量级的 300s。
#[tauri::command]
pub async fn ai_list_models(app: AppHandle, channel_id: String) -> Result<Vec<String>, String> {
    let (channel, timeout_secs, global_proxy) = {
        let state = app.state::<DbState>();
        let conn = state.conn.lock().map_err(|e| e.to_string())?;
        let channel = load_channel(&conn, &channel_id)?;
        let timeout = read_setting(&conn, "ai_timeout")
            .parse::<u64>()
            .unwrap_or(300)
            .clamp(5, 60);
        let global_proxy = read_setting(&conn, "ai_proxy");
        (channel, timeout, global_proxy)
    };
    if channel.api_key.trim().is_empty() {
        return Err("渠道未配置 API Key，无法获取模型列表".to_string());
    }
    let client =
        build_ai_client(timeout_secs, resolve_channel_proxy(&channel.proxy, &global_proxy).as_deref())?;

    let payload: Value = if channel.protocol == "gemini" {
        let url = format!("{}/models", gemini_base_url(&channel.base_url));
        let resp = client
            .get(&url)
            .header("x-goog-api-key", &channel.api_key)
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", reqwest_cause(&e)))?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| format!("响应读取失败：{e}"))?;
        let parsed: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("响应解析失败：{e}"))?;
        if !(200..300).contains(&status) {
            return Err(status_or_message(status, &parsed));
        }
        parsed
    } else {
        let url = openai_api_url(&channel.base_url, "/models");
        let resp = client
            .get(&url)
            .bearer_auth(&channel.api_key)
            .send()
            .await
            .map_err(|e| format!("请求失败：{}", reqwest_cause(&e)))?;
        let status = resp.status().as_u16();
        let bytes = resp.bytes().await.map_err(|e| format!("响应读取失败：{e}"))?;
        let parsed: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("响应解析失败：{e}"))?;
        if !(200..300).contains(&status) {
            return Err(status_or_message(status, &parsed));
        }
        parsed
    };

    let models = if channel.protocol == "gemini" {
        parse_gemini_models(&payload)
    } else {
        parse_openai_models(&payload)
    };
    if models.is_empty() {
        return Err("服务未返回任何模型".to_string());
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_models_parses_data_ids_sorted_deduped() {
        let payload = json!({
            "data": [
                { "id": "gpt-image-2", "object": "model" },
                { "id": "gpt-image-1" },
                { "id": "gpt-image-2" },
                { "id": "" }
            ]
        });
        assert_eq!(parse_openai_models(&payload), vec!["gpt-image-1", "gpt-image-2"]);
    }

    #[test]
    fn openai_models_falls_back_to_models_envelope() {
        let payload = json!({
            "models": [ { "name": "flux-pro" }, { "id": "sdxl" }, { "name": "" } ]
        });
        assert_eq!(parse_openai_models(&payload), vec!["flux-pro", "sdxl"]);
    }

    #[test]
    fn openai_models_empty_object_yields_empty() {
        assert!(parse_openai_models(&json!({})).is_empty());
        assert!(parse_openai_models(&json!({ "data": [] })).is_empty());
    }

    #[test]
    fn gemini_models_strips_prefix_and_filters_methods() {
        let payload = json!({
            "models": [
                { "name": "models/gemini-2.5-flash-image", "supportedGenerationMethods": ["generateContent"] },
                { "name": "models/gemini-2.5-flash", "supportedGenerationMethods": ["generateContent", "countTokens"] },
                { "name": "models/gemini-1.0-pro", "supportedGenerationMethods": ["embedContent"] },
                { "name": "models/legacy-no-methods-field" }
            ]
        });
        assert_eq!(
            parse_gemini_models(&payload),
            vec!["gemini-2.5-flash", "gemini-2.5-flash-image", "legacy-no-methods-field"]
        );
    }

    #[test]
    fn gemini_models_missing_models_array_yields_empty() {
        assert!(parse_gemini_models(&json!({})).is_empty());
    }
}
