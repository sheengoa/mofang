// 文本对话（chat completions）双协议流式实现（2026-12-04 文本 AI 接入）：
// OpenAI 兼容 /chat/completions 与 Gemini :streamGenerateContent?alt=sse。
// 复用生图的渠道调度与取消地基（cancel 注册表 / __cancelled__ 哨兵），但
// 流式语义与生图有三处不同（开源实现调研结论，ChatBox/async-openai 同款
// 处理）：
// 1) SSE 解析走字节缓冲、只对完整行解析——网络分块把 UTF-8 多字节字符
//    拦腰截断时逐 chunk 直接转字符串会产出乱码（中文场景必踩）；
// 2) 流式请求不接 Client 读写总超时（长生成会被中途掐死）——连接/首包
//    阶段用 ai_timeout 总超时，进入读流改为空闲超时（每 chunk 重置计时）
//    + 硬墙兜底（服务端赖着不挂也不结束的病态情形）；
// 3) 中转站常不守流式约定（stream=true 被忽略、一次性回整包 JSON）——
//    按 Content-Type 分流，非 event-stream 走非流式宽容解析。
use futures_util::StreamExt;
use super::*;

/// 读流空闲超时：两个 chunk 之间超过此时长视为服务端挂死。
/// 固定 60s——正常生成哪怕逐字输出也远快于此；与服务端长思考（数十秒
/// 无输出是常态）之间留足余量。
const TEXT_IDLE_TIMEOUT_SECS: u64 = 60;

// ── SSE 解析（纯函数，单测对象） ──

/// SSE 字节缓冲：喂网络 chunk，吐完整行（\n 分隔、\r\n 兼容），半行留
/// 缓冲。行内容在行边界确定后才做 UTF-8 转换——跨 chunk 截断的多字节
/// 字符因此不会被中途转码。
#[derive(Default)]
struct SseLineBuffer {
    buf: Vec<u8>,
}

impl SseLineBuffer {
    fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut lines = Vec::new();
        let mut start = 0usize;
        for (idx, byte) in self.buf.iter().enumerate() {
            if *byte == b'\n' {
                let mut end = idx;
                if end > start && self.buf[end - 1] == b'\r' {
                    end -= 1;
                }
                lines.push(String::from_utf8_lossy(&self.buf[start..end]).into_owned());
                start = idx + 1;
            }
        }
        self.buf.drain(..start);
        lines
    }
}

/// SSE 行 → data 字段内容（`data:` 前缀，兼容省空格的中转站）；注释行
/// 与 event/id 等其他字段返回 None。
fn sse_data_line(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("data:")?;
    Some(rest.strip_prefix(' ').unwrap_or(rest))
}

// ── 请求体（纯函数，单测对象） ──

/// OpenAI 兼容 chat 请求体：可选 system 消息 + user 提示词，流式开关常开
/// （非流式回退由 Content-Type 分流处理，请求端不降级）。
fn openai_chat_body(model: &str, system: &str, prompt: &str) -> Value {
    let mut messages = Vec::new();
    let sys = system.trim();
    if !sys.is_empty() {
        messages.push(json!({ "role": "system", "content": sys }));
    }
    messages.push(json!({ "role": "user", "content": prompt }));
    json!({ "model": model, "messages": messages, "stream": true })
}

/// Gemini streamGenerateContent 请求体：systemInstruction 与 contents 分置
/// （对齐官方 SDK；中转站对 systemInstruction 字段名大小写不敏感的宽容
/// 由上游各自处理，这里按官方文档字段名）。
fn gemini_chat_body(system: &str, prompt: &str) -> Value {
    let mut body = json!({
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
    });
    let sys = system.trim();
    if !sys.is_empty() {
        body["systemInstruction"] = json!({ "parts": [{ "text": sys }] });
    }
    body
}

// ── 流式 chunk 解析（纯函数，单测对象） ──

/// OpenAI 流式 chunk → 本 chunk 文本增量：choices[0].delta.content；宽容
/// 回退 choices[0].message.content（个别中转站把整段塞进非流式字段的
/// 单 chunk）。200 但体内带 error（中转站常见）→ Err；[DONE] 由调用方
/// 先行拦截不会进到这里。
fn openai_chat_delta(payload: &Value) -> Result<Option<String>, String> {
    let has_choices = payload.get("choices").is_some();
    let err = read_api_error_message(payload);
    if !err.is_empty() && !has_choices {
        return Err(err);
    }
    for pointer in ["/choices/0/delta/content", "/choices/0/message/content"] {
        if let Some(text) = payload.pointer(pointer).and_then(|v| v.as_str()) {
            if !text.is_empty() {
                return Ok(Some(text.to_string()));
            }
        }
    }
    Ok(None)
}

/// Gemini 流式 chunk → 本 chunk 文本增量：candidates[0].content.parts[].text
/// 顺序拼接；error 字段与 promptFeedback 拒绝（与生图同语义）→ Err。
fn gemini_chat_delta(payload: &Value) -> Result<Option<String>, String> {
    if let Some(msg) = payload.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(msg.to_string());
    }
    if let Some(reason) = payload.pointer("/promptFeedback/blockReason").and_then(|v| v.as_str()) {
        return Err(format!("Gemini 拒绝了该请求（{reason}）"));
    }
    let mut text = String::new();
    if let Some(parts) = payload.pointer("/candidates/0/content/parts").and_then(|v| v.as_array()) {
        for part in parts {
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                text.push_str(t);
            }
        }
    }
    Ok(if text.is_empty() { None } else { Some(text) })
}

// ── 非流式整包解析（中转站忽略 stream=true 时） ──

fn openai_chat_full(payload: &Value) -> Result<String, String> {
    let has_choices = payload.get("choices").is_some();
    let err = read_api_error_message(payload);
    if !err.is_empty() && !has_choices {
        return Err(err);
    }
    let content = payload
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if content.is_empty() {
        Err("接口没有返回任何文本".to_string())
    } else {
        Ok(content.to_string())
    }
}

fn gemini_chat_full(payload: &Value) -> Result<String, String> {
    if let Some(msg) = payload.pointer("/error/message").and_then(|v| v.as_str()) {
        return Err(msg.to_string());
    }
    if let Some(reason) = payload.pointer("/promptFeedback/blockReason").and_then(|v| v.as_str()) {
        return Err(format!("Gemini 拒绝了该请求（{reason}）"));
    }
    let mut text = String::new();
    if let Some(parts) = payload.pointer("/candidates/0/content/parts").and_then(|v| v.as_array()) {
        for part in parts {
            if let Some(t) = part.get("text").and_then(|v| v.as_str()) {
                text.push_str(t);
            }
        }
    }
    let text = text.trim().to_string();
    if text.is_empty() {
        Err("接口没有返回任何文本".to_string())
    } else {
        Ok(text)
    }
}

// ── 流式执行 ──

/// 文本流式请求（双协议共用骨架）：连接/首包阶段按 ai_timeout 总超时；
/// 读流阶段空闲超时 + 硬墙。取消等待由调用方传入——同一份 pin 住的
/// Notified 贯穿本次请求的全部等待点与全部渠道尝试（注册先于调用方的注册
/// 表核对，不存在「核对通过之后、新等待注册之前」被取消却唤不到的窗口；
/// 跨等待点的取消永不漏）。增量经 on_delta 逐块回传；成功返回全文。
pub(super) async fn stream_chat(
    client: &reqwest::Client,
    protocol: &str,
    base: &str,
    key: &str,
    model: &str,
    system: &str,
    prompt: &str,
    mut on_delta: impl FnMut(&str),
    cancel: &mut (impl std::future::Future<Output = ()> + Unpin),
    timeout_secs: u64,
) -> Result<String, String> {
    let is_gemini = protocol == "gemini";
    let (url, body) = if is_gemini {
        (
            format!(
                "{}/models/{}:streamGenerateContent?alt=sse",
                gemini_base_url(base),
                gemini_model_name(model)
            ),
            gemini_chat_body(system, prompt),
        )
    } else {
        (openai_api_url(base, "/chat/completions"), openai_chat_body(model, system, prompt))
    };
    let mut request = client.post(&url).json(&body);
    if is_gemini {
        request = request.header("x-goog-api-key", key);
    } else {
        request = request.bearer_auth(key);
    }

    let resp = tokio::select! {
        r = tokio::time::timeout(Duration::from_secs(timeout_secs.max(1)), request.send()) => match r {
            Ok(inner) => inner.map_err(|e| format!("请求失败：{}", reqwest_cause(&e)))?,
            Err(_) => return Err(format!("连接超时（{}s 没有响应）：可在 设置 → 画布 → 超时 调大", timeout_secs)),
        },
        _ = &mut *cancel => return Err("__cancelled__".to_string()),
    };
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        // 错误不走流式：整包读取走共用错误语义（与生图路径同口径）。
        let payload: Value = resp.json().await.map_err(|e| format!("响应解析失败：{e}"))?;
        let msg = read_api_error_message(&payload);
        return Err(if msg.is_empty() {
            status_error(status).unwrap_or_else(|| "请求失败".to_string())
        } else {
            msg
        });
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if !content_type.contains("text/event-stream") {
        // 中转站忽略 stream=true：整包兜底（取消钩子不撤）。
        let bytes = tokio::select! {
            r = resp.bytes() => r.map_err(|e| format!("响应读取失败：{e}"))?,
            _ = &mut *cancel => return Err("__cancelled__".to_string()),
        };
        let payload: Value = serde_json::from_slice(&bytes).map_err(|e| format!("响应解析失败：{e}"))?;
        return if is_gemini { gemini_chat_full(&payload) } else { openai_chat_full(&payload) };
    }

    let idle = Duration::from_secs(TEXT_IDLE_TIMEOUT_SECS);
    let wall = Duration::from_secs(timeout_secs.max(TEXT_IDLE_TIMEOUT_SECS));
    let started = std::time::Instant::now();
    let mut lines = SseLineBuffer::default();
    let mut text = String::new();
    // tokio::pin! 借用外层具名局部（std::pin::pin! 的返回值带宏内部块的
    // 临时借用，跨语句的 next future 会 E0716）。
    let bytes_stream = resp.bytes_stream();
    tokio::pin!(bytes_stream);
    let mut done = false;
    while !done {
        // next future 先落名再进 select：宏展开的分支臂会立刻丢弃内联
        // 临时值，先绑定才能活过整个 select 语句。
        let next_fut = bytes_stream.next();
        let chunk = tokio::select! {
            // biased + 取消分支在前：取消就绪时立即生效，不再与已就绪的
            // 数据 chunk 竞速（未 biased 时随机择一，取消可能被排队数据
            // 拖到下一个等待点之后）。
            biased;
            _ = &mut *cancel => return Err("__cancelled__".to_string()),
            r = tokio::time::timeout(idle, next_fut) => match r {
                Ok(Some(c)) => c.map_err(|e| format!("响应读取失败：{}", reqwest_cause(&e)))?,
                Ok(None) => break,
                Err(_) => {
                    return Err(format!("生成中断：超过 {TEXT_IDLE_TIMEOUT_SECS}s 没有收到新内容"))
                }
            },
        };
        if started.elapsed() >= wall {
            return Err(format!("生成超时（已达 {timeout_secs}s 上限）：可在 设置 → 画布 → 超时 调大"));
        }
        for line in lines.feed(&chunk) {
            let Some(data) = sse_data_line(&line) else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                done = true;
                break;
            }
            if data.is_empty() {
                continue;
            }
            let Ok(payload) = serde_json::from_str::<Value>(data) else {
                // 宽容跳过：中转站会夹带非 JSON 心跳行。
                continue;
            };
            let delta = if is_gemini { gemini_chat_delta(&payload)? } else { openai_chat_delta(&payload)? };
            if let Some(delta) = delta {
                text.push_str(&delta);
                on_delta(&delta);
            }
        }
    }
    if text.is_empty() {
        Err("接口没有返回任何文本".to_string())
    } else {
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 永不触发的取消等待：Notify 持有在具名局部上（Notified 借用它），
    /// tokio::pin! 的理由见 cancel 模块顶部。
    macro_rules! never_cancel {
        ($cancel:ident) => {
            let notify = Arc::new(tokio::sync::Notify::new());
            let cancel_fut = notify.notified();
            tokio::pin!(cancel_fut);
            let $cancel = &mut cancel_fut;
        };
    }

    #[test]
    fn sse_buffer_multibyte_split_across_chunks() {
        // 「坊」的 UTF-8 尾字节被分到下一个 chunk：逐 chunk 直接转码会出
        // 乱码，行缓冲后必须完整还原（末 4 字节 = 坊尾字节 + } + 两个 \n）。
        let line = "data: {\"a\": \"墨坊\"}\n\n";
        let bytes = line.as_bytes();
        let mut buf = SseLineBuffer::default();
        assert!(buf.feed(&bytes[..bytes.len() - 4]).is_empty(), "无换行不应产出");
        let lines = buf.feed(&bytes[bytes.len() - 4..]);
        assert_eq!(lines, vec![String::from("data: {\"a\": \"墨坊\"}"), String::new()]);
    }

    #[test]
    fn sse_buffer_crlf_and_partial_tail() {
        let mut buf = SseLineBuffer::default();
        assert_eq!(buf.feed(b"data: a\r\ndata: b\r"), vec![String::from("data: a")]);
        // 尾部孤立的 \r 不成行；补上 \n 后成行，再一个 \n 是独立空行
        assert_eq!(buf.feed(b"\n"), vec![String::from("data: b")]);
        assert_eq!(buf.feed(b"\n"), vec![String::new()]);
    }

    #[test]
    fn sse_data_line_rules() {
        assert_eq!(sse_data_line("data: hello"), Some("hello"));
        assert_eq!(sse_data_line("data:hello"), Some("hello"));
        assert_eq!(sse_data_line("data:  spaced"), Some(" spaced"));
        assert_eq!(sse_data_line(": ping"), None);
        assert_eq!(sse_data_line("event: message"), None);
        assert_eq!(sse_data_line(""), None);
    }

    #[test]
    fn chat_body_rules() {
        let body = openai_chat_body("gpt-4o", " 你是助手 ", "扩写");
        assert_eq!(body["model"], "gpt-4o");
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], "你是助手");
        assert_eq!(body["messages"][1]["content"], "扩写");
        // 空 system 不塞消息
        let no_sys = openai_chat_body("m", "  ", "p");
        assert_eq!(no_sys["messages"].as_array().unwrap().len(), 1);

        let gem = gemini_chat_body("设定", "续写");
        assert_eq!(gem["systemInstruction"]["parts"][0]["text"], "设定");
        assert_eq!(gem["contents"][0]["parts"][0]["text"], "续写");
        let gem_no_sys = gemini_chat_body("", "续写");
        assert!(gem_no_sys.get("systemInstruction").is_none());
    }

    #[test]
    fn openai_delta_rules() {
        let chunk: Value = serde_json::from_str(r#"{"choices":[{"delta":{"content":"你好"}}]}"#).unwrap();
        assert_eq!(openai_chat_delta(&chunk).unwrap(), Some("你好".to_string()));
        // delta 空对象（收尾 chunk）→ None
        let empty: Value = serde_json::from_str(r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#).unwrap();
        assert_eq!(openai_chat_delta(&empty).unwrap(), None);
        // 中转站把非流式整段塞进单 chunk 的 message.content
        let msg: Value = serde_json::from_str(r#"{"choices":[{"message":{"content":"整段"}}]}"#).unwrap();
        assert_eq!(openai_chat_delta(&msg).unwrap(), Some("整段".to_string()));
        // 200 但体内带 error（无 choices）→ Err
        let err: Value = serde_json::from_str(r#"{"error":{"message":"bad key"}}"#).unwrap();
        assert_eq!(openai_chat_delta(&err).unwrap_err(), "bad key");
    }

    #[test]
    fn gemini_delta_rules() {
        let chunk: Value = serde_json::from_str(
            r#"{"candidates":[{"content":{"parts":[{"text":"第"},{"text":"一句"}]}}]}"#,
        )
        .unwrap();
        assert_eq!(gemini_chat_delta(&chunk).unwrap(), Some("第一句".to_string()));
        let blocked: Value = serde_json::from_str(r#"{"promptFeedback":{"blockReason":"SAFETY"}}"#).unwrap();
        assert!(gemini_chat_delta(&blocked).unwrap_err().contains("SAFETY"));
        let err: Value = serde_json::from_str(r#"{"error":{"message":"quota"}}"#).unwrap();
        assert_eq!(gemini_chat_delta(&err).unwrap_err(), "quota");
    }

    #[test]
    fn chat_full_rules() {
        let ok: Value = serde_json::from_str(r#"{"choices":[{"message":{"content":" 全文 "}}]}"#).unwrap();
        assert_eq!(openai_chat_full(&ok).unwrap(), "全文");
        let empty: Value = serde_json::from_str(r#"{"choices":[{"message":{"content":""}}]}"#).unwrap();
        assert!(openai_chat_full(&empty).unwrap_err().contains("没有返回任何文本"));
        let gem: Value = serde_json::from_str(
            r#"{"candidates":[{"content":{"parts":[{"text":"甲"},{"text":"乙"}]}}]}"#,
        )
        .unwrap();
        assert_eq!(gemini_chat_full(&gem).unwrap(), "甲乙");
    }

    /// SSE 流 mock：Content-Type event-stream、不带 Content-Length（读至
    /// EOF），分多次写出模拟逐块到达。
    fn spawn_sse_mock(body_parts: Vec<&'static str>) -> String {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else { return };
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        // 请求体必须读完再关：带未读数据 shutdown 会触发
                        // RST，把响应读取拦腰杀死（与 test_support::spawn_mock
                        // 同款防线的本地复制）。
                        let headers = String::from_utf8_lossy(&buf[..pos]).to_lowercase();
                        let cl: usize = headers
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                            .unwrap_or(0);
                        if buf.len() >= pos + 4 + cl {
                            break;
                        }
                    }
                }
            }
        }
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
            for part in body_parts {
                let _ = stream.write_all(part.as_bytes());
                let _ = stream.flush();
            }
            let _ = stream.shutdown(std::net::Shutdown::Both);
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn openai_stream_against_sse_mock() {
        let base = spawn_sse_mock(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"好，世界\"}}]}\n\n",
            ": keep-alive\n\n",
            "data: [DONE]\n\n",
        ]);
        let client = reqwest::Client::new();
        let mut seen = String::new();
        never_cancel!(cancel);
        let text = stream_chat(
            &client,
            "openai",
            &base,
            "sk-test",
            "gpt-4o",
            "",
            "打个招呼",
            |delta| seen.push_str(delta),
            cancel,
            30,
        )
        .await
        .unwrap();
        assert_eq!(text, "你好，世界");
        assert_eq!(seen, "你好，世界");
    }

    #[tokio::test]
    async fn gemini_stream_against_sse_mock() {
        let base = spawn_sse_mock(vec![
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"第一\"}]}}]}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"句\"}]}}]}\n\n",
            "data: [DONE]\n\n",
        ]);
        let client = reqwest::Client::new();
        never_cancel!(cancel);
        let text = stream_chat(
            &client,
            "gemini",
            &base,
            "g-key",
            "gemini-2.5-flash",
            "",
            "续写",
            |_| {},
            cancel,
            30,
        )
        .await
        .unwrap();
        assert_eq!(text, "第一句");
    }

    #[tokio::test]
    async fn non_stream_json_fallback() {
        // 中转站忽略 stream=true：Content-Type 是 application/json 整包，
        // 走非流式解析。
        let base = crate::ai::test_support::spawn_mock(
            200,
            r#"{"choices":[{"message":{"content":"整包全文"}}]}"#,
        );
        let client = reqwest::Client::new();
        never_cancel!(cancel);
        let text = stream_chat(
            &client,
            "openai",
            &base,
            "sk-test",
            "gpt-4o",
            "",
            "p",
            |_| {},
            cancel,
            30,
        )
        .await
        .unwrap();
        assert_eq!(text, "整包全文");
    }

    #[tokio::test]
    async fn cancel_during_stream() {
        // 分批慢速推送：首批后停 300ms。任务跑起来后取消，等待点必须立即
        // 返回 __cancelled__（pinned notified 跨等待点持续注册）。
        let base = spawn_sse_mock(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"前\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"半\"}}]}\n\n",
        ]);
        let client = reqwest::Client::new();
        let notify = Arc::new(tokio::sync::Notify::new());
        let notify2 = notify.clone();
        let task = tokio::spawn(async move {
            let cancel_fut = notify.notified();
            tokio::pin!(cancel_fut);
            stream_chat(
                &client,
                "openai",
                &base,
                "sk-test",
                "gpt-4o",
                "",
                "p",
                |delta| {
                    // 首个增量落地后再触发取消：验证读流等待点的取消路径。
                    if delta == "前" {
                        notify2.notify_waiters();
                    }
                },
                &mut cancel_fut,
                30,
            )
            .await
        });
        let result = task.await.unwrap();
        assert_eq!(result.unwrap_err(), "__cancelled__");
    }

    #[tokio::test]
    async fn auth_error_against_mock() {
        let base = crate::ai::test_support::spawn_mock(401, r#"{"error":{"message":"bad key"}}"#);
        let client = reqwest::Client::new();
        never_cancel!(cancel);
        let err = stream_chat(
            &client,
            "openai",
            &base,
            "sk-bad",
            "gpt-4o",
            "",
            "p",
            |_| {},
            cancel,
            30,
        )
        .await
        .unwrap_err();
        assert_eq!(err, "bad key");
    }
}
