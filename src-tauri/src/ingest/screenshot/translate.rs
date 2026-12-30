// 截图选区翻译（2026-12-30）：OCR 行框 → 段落聚类 → 免费云端翻译 →
// 坐标随块交还前端就地盖图。引擎双通道，均无需任何 Key：
// - 主：Edge 免费端点（edge.microsoft.com/translate/translatetext）——
//   Edge 浏览器内置翻译同款，请求体即字符串数组（批量一次往返，实测
//   UI 截图十几个块 ~0.5s），响应按下标对齐；国内直连可达。
// - 备：Google gtx（translate.googleapis.com，client=gtx）——单文本逐块，
//   国内需代理（代理顺位 translate_proxy → ai_proxy → 环境变量探测）。
// 两通道皆非官方契约（Edge 的 auth 端点 2026-07 下线过一次改版），解析
// 一律宽容式：能收到多少收多少，整体形状漂移才报错。失败不自动重试
// （与生图同哲学），错误文案含两通道各自原因。
use super::*;

use std::time::Duration;

/// 聚类后的文字块：成员行框的并集矩形 + 拼接文本（发翻译的单元）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TranslateBlock {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub text: String,
}

// ── 段落聚类（纯函数）────────────────────────────────────────

/// 垂直相邻（间距 < 0.6×行高，含轻微重叠）且横向区间有重叠的行并块
/// （换行段落）；其余各行为独立块——UI 标签、按钮、表格单元格互不误并。
/// 行先按 (y, x) 排序；块矩形 = 成员行框并集。
pub(crate) fn cluster_lines(lines: &[crate::db::ocr::OcrTextBox]) -> Vec<TranslateBlock> {
    const VERTICAL_MERGE_RATIO: f64 = 0.6;
    let mut sorted: Vec<&crate::db::ocr::OcrTextBox> = lines.iter().collect();
    sorted.sort_by_key(|b| (b.y, b.x));
    let mut blocks: Vec<TranslateBlock> = Vec::new();
    for line in sorted {
        let merged = blocks.last_mut().and_then(|block| {
            let gap = f64::from(line.y - (block.y + block.height));
            let min_height = f64::from(block.height.min(line.height));
            let overlap = (block.x + block.width).min(line.x + line.width)
                - block.x.max(line.x);
            let adjacent = gap < VERTICAL_MERGE_RATIO * min_height;
            (adjacent && overlap > 0).then(|| {
                let new_right = (block.x + block.width).max(line.x + line.width);
                let new_bottom = (block.y + block.height).max(line.y + line.height);
                block.x = block.x.min(line.x);
                block.y = block.y.min(line.y);
                block.width = new_right - block.x;
                block.height = new_bottom - block.y;
                // 拼接分词：CJK 邻接（任一侧是 CJK 字符）不加空格——中文
                // 换行是句中断行，空格会切断语素；西文照常空格。
                let seam_cjk = crate::db::ocr::is_cjk_like(
                    block.text.chars().last().unwrap_or(' '),
                ) || line.text.chars().next().is_some_and(crate::db::ocr::is_cjk_like);
                if !block.text.is_empty() && !seam_cjk {
                    block.text.push(' ');
                }
                block.text.push_str(&line.text);
                block
            })
        });
        if merged.is_none() {
            blocks.push(TranslateBlock {
                x: line.x,
                y: line.y,
                width: line.width,
                height: line.height,
                text: line.text.clone(),
            });
        }
    }
    blocks
}

// ── 批量分块（纯函数）────────────────────────────────────────

/// 单请求块数与字符量上限：免费通道无公开契约，保守双保险。实测 UI
/// 截图十几个块远低于此；超长截图自动切批顺序发送。
const CHUNK_BLOCKS: usize = 40;
const CHUNK_CHARS: usize = 8000;

/// 按块数与总字符双预算切块（块内不拆，超预算即开新批）。
fn chunk_texts(texts: &[String]) -> Vec<&[String]> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut chars = 0usize;
    for (index, text) in texts.iter().enumerate() {
        let over = index - start >= CHUNK_BLOCKS || (chars > 0 && chars + text.len() > CHUNK_CHARS);
        if over {
            chunks.push(&texts[start..index]);
            start = index;
            chars = 0;
        }
        chars += text.len();
    }
    if start < texts.len() {
        chunks.push(&texts[start..]);
    }
    chunks
}

// ── 双通道客户端 ─────────────────────────────────────────────

const EDGE_ENDPOINT: &str = "https://edge.microsoft.com/translate/translatetext";
const GTX_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
/// 单请求超时：免费通道偶有抖动，10s 覆盖实测 p99（~0.5s）的数倍余量。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// 伪装 Edge 浏览器 UA：免费端点按浏览器来源放行，缺 UA 会 403。
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0.0.0";

fn build_client(proxy: Option<&str>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().timeout(REQUEST_TIMEOUT);
    if let Some(url) = proxy {
        let proxy = reqwest::Proxy::all(url).map_err(|e| format!("代理地址无效（{url}）：{e}"))?;
        builder = builder.proxy(proxy);
    }
    builder.build().map_err(|e| format!("HTTP 客户端初始化失败：{e}"))
}

/// 目标语言归一到 Edge 代码体系：zh 族一律 zh-Hans（截图翻译语义是
/// 「看懂」，繁体源文目标简体是主流诉求；zh-Hant 单独目标暂不设）。
fn edge_lang(to: &str) -> String {
    let lowered = to.trim().to_ascii_lowercase();
    if lowered.starts_with("zh") { "zh-Hans".into() } else { lowered }
}

/// gtx 代码体系：zh → zh-CN，其余透传。
fn gtx_lang(to: &str) -> String {
    let lowered = to.trim().to_ascii_lowercase();
    if lowered.starts_with("zh") { "zh-CN".into() } else { lowered }
}

/// 检测语言是否即目标语言（en-US ≈ en 视为同语言；zh-Hans ≠ zh-Hant——
/// 繁转简是有效翻译）。
fn detected_is_target(detected: &str, to: &str) -> bool {
    let detected = detected.trim().to_ascii_lowercase();
    let target = to.trim().to_ascii_lowercase();
    if detected.is_empty() || target.is_empty() {
        return false;
    }
    if detected.starts_with("zh") {
        let target_zh_hant = target.contains("hant") || target == "zh-tw" || target == "zh-hk";
        let detected_zh_hant = detected.contains("hant") || detected == "zh-tw" || detected == "zh-hk";
        return detected_zh_hant == target_zh_hant;
    }
    let strip_region = |code: &str| code.split(['-', '_']).next().unwrap_or(code).to_string();
    strip_region(&detected) == strip_region(&target)
}

/// 翻译入口：聚类 → 逐批 Edge（失败整批回退 gtx）→ 逐块挑译文。
/// 检测语言即目标的块保留原文（混排页面的中文块不该被「翻译」搬运；
/// Edge 对同语言输入本就原样返回，语义上双保险）；全部块都是同语言时
/// 置 sameLang，前端提示不盖图。gtx 回退无检测语言，一律照翻。
pub(crate) async fn translate_blocks(
    lines: Vec<crate::db::ocr::OcrTextBox>,
    crop_width: i32,
    crop_height: i32,
    to: &str,
    proxy: Option<String>,
) -> Result<serde_json::Value, String> {
    let blocks = cluster_lines(&lines);
    if blocks.is_empty() {
        return Ok(json!({
            "width": crop_width, "height": crop_height,
            "lang": "", "sameLang": false, "blocks": [],
        }));
    }
    let client = build_client(proxy.as_deref())?;
    let texts: Vec<String> = blocks.iter().map(|b| b.text.clone()).collect();
    let pairs = match translate_via_edge(&client, &texts, to).await {
        Ok(pairs) => pairs,
        Err(edge_error) => {
            log::warn!("[screenshot-translate] Edge 通道失败，回退 Google gtx：{edge_error}");
            let translated = translate_via_gtx(&client, &texts, to)
                .await
                .map_err(|gtx_error| format!("翻译服务不可用（Edge：{edge_error}；Google：{gtx_error}）"))?;
            translated.into_iter().map(|text| (String::new(), text)).collect()
        }
    };
    let mut same_lang = true;
    let mut lang = String::new();
    let mut payload_blocks = Vec::with_capacity(blocks.len());
    for (block, (detected, translated)) in blocks.iter().zip(&pairs) {
        if lang.is_empty() {
            lang = detected.clone();
        }
        let same = !detected.is_empty() && detected_is_target(detected, to);
        if !same {
            same_lang = false;
        }
        payload_blocks.push(json!({
            "x": block.x, "y": block.y,
            "width": block.width, "height": block.height,
            "source": block.text, "translated": translated,
        }));
    }
    Ok(json!({
        "width": crop_width, "height": crop_height,
        "lang": lang, "sameLang": same_lang && !payload_blocks.is_empty(),
        "blocks": payload_blocks,
    }))
}

/// Edge 批量通道：分块顺序 POST（典型一次请求），返回与输入下标对齐的
/// （检测语言, 译文）数组。
async fn translate_via_edge(
    client: &reqwest::Client,
    texts: &[String],
    to: &str,
) -> Result<Vec<(String, String)>, String> {
    let url = format!("{EDGE_ENDPOINT}?to={}&isEnterpriseClient=false", edge_lang(to));
    let mut pairs: Vec<(String, String)> = Vec::with_capacity(texts.len());
    for chunk in chunk_texts(texts) {
        let response = client
            .post(&url)
            .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
            .json(&chunk)
            .send()
            .await
            .map_err(|e| format!("请求失败: {e}"))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        let value: serde_json::Value = response.json().await.map_err(|e| format!("响应非 JSON: {e}"))?;
        let chunk_pairs = parse_edge_response(&value)?;
        if chunk_pairs.len() != chunk.len() {
            return Err(format!("响应块数不齐（{} 发 {} 收）", chunk.len(), chunk_pairs.len()));
        }
        pairs.extend(chunk_pairs);
    }
    Ok(pairs)
}

/// 宽容解析 Edge 响应：`[{ detectedLanguage: {language}, translations: [{text}] }]`，
/// 返回（检测语言, 译文）下标对齐请求；元素缺字段按空收，整体非数组才报错。
fn parse_edge_response(value: &serde_json::Value) -> Result<Vec<(String, String)>, String> {
    let Some(items) = value.as_array() else {
        return Err("响应形状漂移（非数组）".to_string());
    };
    Ok(items
        .iter()
        .map(|item| {
            let detected = item
                .get("detectedLanguage")
                .and_then(|d| d.get("language"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let text = item
                .get("translations")
                .and_then(|t| t.get(0))
                .and_then(|t| t.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            (detected, text)
        })
        .collect())
}

/// Google gtx 备通道：单文本逐块顺序请求（回退罕见路径，不求并发）。
async fn translate_via_gtx(
    client: &reqwest::Client,
    texts: &[String],
    to: &str,
) -> Result<Vec<String>, String> {
    let mut translated = Vec::with_capacity(texts.len());
    for text in texts {
        translated.push(gtx_one(client, text, to).await?);
    }
    Ok(translated)
}

async fn gtx_one(client: &reqwest::Client, text: &str, to: &str) -> Result<String, String> {
    let response = client
        .get(GTX_ENDPOINT)
        .header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT)
        .query(&[
            ("client", "gtx"),
            ("sl", "auto"),
            ("tl", &gtx_lang(to)),
            ("dt", "t"),
            ("q", text),
        ])
        .send()
        .await
        .map_err(|e| format!("请求失败: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let value: serde_json::Value = response.json().await.map_err(|e| format!("响应非 JSON: {e}"))?;
    parse_gtx_response(&value)
}

/// 宽容解析 gtx 响应：`[[[trans, orig, null, null, …], …], null, "en", …]`，
/// 拼接第一维各段的译文——段通常是五元数组取 [0]，偶见纯字符串元素
/// 一并收（实测响应里两种形状都出现过）。
fn parse_gtx_response(value: &serde_json::Value) -> Result<String, String> {
    let Some(segments) = value.get(0).and_then(|v| v.as_array()) else {
        return Err("响应形状漂移（缺段落数组）".to_string());
    };
    let mut out = String::new();
    for segment in segments {
        if let Some(text) = segment.as_str() {
            out.push_str(text);
        } else if let Some(text) = segment.get(0).and_then(|v| v.as_str()) {
            out.push_str(text);
        }
    }
    if out.is_empty() {
        return Err("响应无译文".to_string());
    }
    Ok(out)
}

// ── 代理顺位 ─────────────────────────────────────────────────

/// 翻译代理设置读取：translate_proxy（schema 遗留键，fork 时代预留的
/// 语义恰好对位）→ ai_proxy（AI 全局默认代理）→ None（reqwest 保留
/// 环境变量探测兜底，与生图无代理渠道同口径）。
pub(crate) fn resolve_translate_proxy<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Option<String> {
    let from_key = |key: &str| {
        crate::db::get_setting_sync(app, key).filter(|value| !value.trim().is_empty())
    };
    from_key("translate_proxy").or_else(|| from_key("ai_proxy"))
}

// ── 单测（纯函数与解析；网络通道不在单测面）──────────────────

#[cfg(test)]
mod translate_tests {
    use super::*;

    fn line(x: i32, y: i32, width: i32, height: i32, text: &str) -> crate::db::ocr::OcrTextBox {
        crate::db::ocr::OcrTextBox { x, y, width, height, text: text.into() }
    }

    #[test]
    fn cluster_merges_wrapped_paragraph_not_spaced_labels() {
        // 三行换行段落（左对齐、行距紧凑）并成一块；下方远离的独立
        // 标签不被误并；块矩形 = 并集。
        let lines = vec![
            line(100, 20, 300, 20, "The quick brown fox"),
            line(100, 42, 280, 20, "jumps over the lazy"),
            line(100, 64, 120, 20, "dog."),
            line(100, 200, 150, 24, "OK Button"),
        ];
        let blocks = cluster_lines(&lines);
        assert_eq!(
            blocks,
            vec![
                TranslateBlock { x: 100, y: 20, width: 300, height: 64, text: "The quick brown fox jumps over the lazy dog.".into() },
                TranslateBlock { x: 100, y: 200, width: 150, height: 24, text: "OK Button".into() },
            ]
        );
    }

    #[test]
    fn cluster_keeps_side_by_side_labels_apart() {
        // 同一行的两个控件标签：横向不重叠，不并块。
        let lines = vec![
            line(20, 10, 80, 24, "File"),
            line(120, 10, 90, 24, "Edit"),
        ];
        let blocks = cluster_lines(&lines);
        assert_eq!(blocks.len(), 2);
    }

    #[test]
    fn cluster_joins_cjk_without_space() {
        // 中文换行句中断行：拼接不加空格（空格会切断语素）。
        let lines = vec![
            line(50, 10, 200, 20, "剪切板历史自动"),
            line(50, 32, 180, 20, "记录复制内容"),
        ];
        let blocks = cluster_lines(&lines);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "剪切板历史自动记录复制内容");
    }

    #[test]
    fn chunk_texts_respects_block_and_char_budgets() {
        let texts: Vec<String> = (0..95).map(|i| format!("{i:0>10}")).collect(); // 95 块 × 11 字符
        let chunks = chunk_texts(&texts);
        assert_eq!(chunks.iter().map(|c| c.len()).sum::<usize>(), 95);
        // 块数预算 40 生效：无一批超 40。
        assert!(chunks.iter().all(|c| c.len() <= CHUNK_BLOCKS));
        // 字符预算生效：构造一条超长文本独占一批。
        let long = vec!["x".repeat(CHUNK_CHARS - 1), "y".repeat(CHUNK_CHARS - 1)];
        let long_ref: Vec<String> = long;
        let chunks = chunk_texts(&long_ref);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 1);
        assert_eq!(chunks[1].len(), 1);
        // 空输入不产批。
        assert!(chunk_texts(&[]).is_empty());
    }

    #[test]
    fn parse_edge_response_reads_real_shape() {
        // 实测响应形状（2026-12-30 curl 真实回包摘录）。
        let value: serde_json::Value = serde_json::from_str(
            r#"[{"detectedLanguage":{"language":"en","score":0.9},"translations":[{"text":"你好，世界","to":"zh-Hans","sentLen":{"srcSentLen":[11],"transSentLen":[5]}}]}]"#,
        )
        .unwrap();
        let pairs = parse_edge_response(&value).unwrap();
        assert_eq!(pairs, vec![("en".into(), "你好，世界".into())]);
        // 缺字段宽容收空；整体非数组报错。
        let sparse: serde_json::Value = serde_json::from_str(r#"[{}, {"translations":[{"text":"x"}]}]"#).unwrap();
        let pairs = parse_edge_response(&sparse).unwrap();
        assert_eq!(pairs, vec![("".into(), "".into()), ("".into(), "x".into())]);
        assert!(parse_edge_response(&serde_json::json!({"error": 1})).is_err());
    }

    #[test]
    fn parse_gtx_response_joins_segments() {
        let value: serde_json::Value = serde_json::from_str(
            r#"[[["按 Ctrl+C 复制","Press Ctrl+C to copy",null,null,10],"，","未找到文件"],null,"en",[],[[["en"]],30]]"#,
        )
        .unwrap();
        assert_eq!(parse_gtx_response(&value).unwrap(), "按 Ctrl+C 复制，未找到文件");
        assert!(parse_gtx_response(&serde_json::json!([null])).is_err());
    }

    #[test]
    fn detected_is_target_region_insensitive_but_hant_distinct() {
        assert!(detected_is_target("en", "en"));
        assert!(detected_is_target("en-US", "en"));
        assert!(detected_is_target("EN", "en"));
        assert!(detected_is_target("zh-Hans", "zh-CN"));
        assert!(detected_is_target("zh-CN", "zh-Hans"));
        // 繁体源文目标简体是有效翻译，不算同语言。
        assert!(!detected_is_target("zh-Hant", "zh-Hans"));
        assert!(!detected_is_target("zh-TW", "zh-Hans"));
        assert!(!detected_is_target("ja", "zh-Hans"));
        assert!(!detected_is_target("", "en"));
    }

    #[test]
    fn lang_normalization_maps_zh_family() {
        assert_eq!(edge_lang("zh-CN"), "zh-Hans");
        assert_eq!(edge_lang("zh"), "zh-Hans");
        assert_eq!(edge_lang("en"), "en");
        assert_eq!(gtx_lang("zh-Hant"), "zh-CN");
        assert_eq!(gtx_lang("en"), "en");
    }
}
