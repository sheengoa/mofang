// 粘贴域 · 快捷输入占位符：{{name}} / {{name±Nunit}} 的展开（date/time/
// datetime/week/year/month/day/time_s/date_cn/clipboard，偏移矩阵，
// 未知名与非法偏移整段原样保留），paste_phrase_text 命令；测试随代码走。
// 自单文件 paste.rs 按主题拆出（2026-12-14，守卫规则 31）；实现与行为不变，
// 共享助手经 use super::* 继承 clipboard::paste 模块头。
use super::*;

// ── 快捷输入占位符 ─────────────────────────────────────────────
// 短语粘贴专属展开（clipboard 历史内容必须原样粘贴，不能共用 paste_text）。
// {{clipboard}} 需要在写剪切板之前读原值，收在 Rust 侧恰好一次完成。
//
// 占位符语法（v0.1.12 扩展）：{{name}} 或 {{name±Nunit}}，unit ∈ d/w/h/m。
// name ∈ date/time/datetime/week/year/month/day/time_s/date_cn/clipboard，
// 其中仅 clipboard 不支持偏移。语义：一律在「粘贴/触发那一刻」展开；
// 未知名、非法偏移（缺数字、缺单位、未知单位、含空白）、clipboard 带偏移
// 一律整段原样保留，不吞用户文本。week 跟随界面语言（zh → 星期四，
// 其余 → Thursday）；language 设置缺失时按中文兜底。
const PHRASE_TOKEN_NAMES: [&str; 9] = [
    "date",
    "time",
    "datetime",
    "week",
    "year",
    "month",
    "day",
    "time_s",
    "date_cn",
];

/// 解析偏移后缀（形如 "+1d" / "-7w" / "+30m"），返回带符号时长。
/// 数字 ≤6 位防溢出；缺数字、缺单位、未知单位、超长一律 None（原样保留）。
fn parse_phrase_offset(suffix: &str) -> Option<chrono::Duration> {
    let sign = match suffix.as_bytes()[0] {
        b'+' => 1i64,
        b'-' => -1i64,
        _ => return None,
    };
    let rest = &suffix[1..];
    let unit = rest.chars().last()?;
    if !unit.is_ascii() {
        return None;
    }
    let digits = &rest[..rest.len() - 1];
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let magnitude: i64 = match digits.parse::<i64>() {
        Ok(v) => v,
        Err(_) => return None,
    };
    let n: i64 = magnitude * sign;
    let duration = match unit {
        'd' => chrono::Duration::try_days(n),
        'w' => chrono::Duration::try_weeks(n),
        'h' => chrono::Duration::try_hours(n),
        'm' => chrono::Duration::try_minutes(n),
        _ => return None,
    }?;
    Some(duration)
}

/// 把偏移后的时刻按占位符名格式化（名字表之外的调用方已过滤）。
fn format_phrase_moment(
    moment: chrono::DateTime<chrono::Local>,
    name: &str,
    lang: &str,
) -> String {
    match name {
        "date" => moment.format("%Y-%m-%d").to_string(),
        "time" => moment.format("%H:%M").to_string(),
        "datetime" => moment.format("%Y-%m-%d %H:%M").to_string(),
        "week" => {
            // 界面语言判定：zh* 走中文星期，其余（含缺失）走英文。
            use chrono::Datelike;
            let zh = lang.is_empty() || lang.to_ascii_lowercase().starts_with("zh");
            let names = if zh {
                ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"]
            } else {
                ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]
            };
            names[moment.weekday().num_days_from_monday() as usize].to_string()
        }
        "year" => moment.format("%Y").to_string(),
        "month" => moment.format("%m").to_string(),
        "day" => moment.format("%d").to_string(),
        "time_s" => moment.format("%H:%M:%S").to_string(),
        "date_cn" => moment.format("%Y年%m月%d日").to_string(),
        _ => String::new(),
    }
}

/// 解析单个 {{…}} 内段（不含花括号）。返回 None = 未知，调用方整段原样保留。
fn resolve_phrase_token(
    inner: &str,
    now: chrono::DateTime<chrono::Local>,
    clipboard_text: Option<&str>,
    lang: &str,
) -> Option<String> {
    // 含空白即未知（历史口径：{{  date  }} 原样保留）。
    if inner.is_empty() || inner.chars().any(char::is_whitespace) {
        return None;
    }
    // 拆偏移后缀：名字段不含 + / -（time_s 的下划线无碍），首个 + / - 即偏移起点。
    let (name, offset) = match inner.find(['+', '-']) {
        Some(i) => (&inner[..i], Some(&inner[i..])),
        None => (inner, None),
    };
    if name == "clipboard" {
        // 剪贴板不支持偏移：裸名展开为触发时刻剪贴板文本（读取失败按空串），
        // 带偏移按未知整段保留。
        return if offset.is_none() {
            Some(clipboard_text.unwrap_or("").to_string())
        } else {
            None
        };
    }
    if !PHRASE_TOKEN_NAMES.contains(&name) {
        return None;
    }
    let moment = match offset {
        None => now,
        Some(suffix) => {
            let duration = parse_phrase_offset(suffix)?;
            now.checked_add_signed(duration)?
        }
    };
    Some(format_phrase_moment(moment, name, lang))
}

pub(crate) fn expand_phrase_placeholders_with(
    now: chrono::DateTime<chrono::Local>,
    clipboard_text: Option<&str>,
    text: &str,
    lang: &str,
) -> String {
    if !text.contains("{{") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find("{{") {
        let open = cursor + rel;
        out.push_str(&text[cursor..open]);
        let after_open = open + 2;
        match text[after_open..].find("}}") {
            Some(rel_close) => {
                let close = after_open + rel_close;
                let inner = &text[after_open..close];
                match resolve_phrase_token(inner, now, clipboard_text, lang) {
                    Some(value) => out.push_str(&value),
                    // 未知整段原样保留（不重扫内部，防嵌套回环）。
                    None => out.push_str(&text[open..close + 2]),
                }
                cursor = close + 2;
            }
            None => {
                // 无闭合：余下全部原样。
                out.push_str(&text[open..]);
                cursor = text.len();
            }
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// 短语粘贴命令：先展开占位符再走普通/终端粘贴。
#[tauri::command]
pub fn paste_phrase_text(app: AppHandle, text: String, terminal: Option<bool>) -> Result<(), String> {
    let terminal = terminal.unwrap_or(false);
    let clipboard_text = if text.contains("{{clipboard}}") {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .ok()
    } else {
        None
    };
    // {{week}} 等语言相关占位符跟随界面语言（db settings 的 language 键，
    // 缺失按中文兜底，与展开函数内的判定一致）。
    let lang = crate::db::get_setting_sync(&app, "language").unwrap_or_default();
    let expanded = expand_phrase_placeholders_with(
        chrono::Local::now(),
        clipboard_text.as_deref(),
        &text,
        &lang,
    );
    log::info!(
        "[paste] paste_phrase_text called (terminal={terminal}, expanded {} chars)",
        expanded.chars().count()
    );
    if terminal {
        paste_text_terminal(app, expanded)
    } else {
        paste_text(app, expanded)
    }
}

#[cfg(test)]
mod tests {
    use super::expand_phrase_placeholders_with;
    use chrono::TimeZone;

    fn fixed_now() -> chrono::DateTime<chrono::Local> {
        chrono::Local
            .with_ymd_and_hms(2026, 9, 28, 14, 5, 9)
            .single()
            .unwrap()
    }

    #[test]
    fn phrase_placeholders_expand_datetime_and_clipboard() {
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            Some("当前剪贴板内容"),
            "今日 {{date}} {{time}} / {{datetime}}：{{clipboard}}",
            "zh-CN",
        );
        assert_eq!(
            out,
            "今日 2026-09-28 14:05 / 2026-09-28 14:05：当前剪贴板内容"
        );
    }

    #[test]
    fn phrase_placeholders_empty_clipboard_and_unknown_tokens() {
        // 剪贴板读取失败按空串展开；未知占位符原样保留不吞文本。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{clipboard}}与{{model}}保持{{  date  }}",
            "zh-CN",
        );
        assert_eq!(out, "与{{model}}保持{{  date  }}");
    }

    #[test]
    fn phrase_placeholders_without_tokens_is_verbatim() {
        assert_eq!(
            expand_phrase_placeholders_with(fixed_now(), Some("x"), "纯文本内容", "zh-CN"),
            "纯文本内容"
        );
    }

    #[test]
    fn phrase_placeholders_expanded_fields_and_locales() {
        // 拆字段/带秒/中文日期/星期：2026-09-28 为星期一。
        let zh = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{year}}|{{month}}|{{day}}|{{time_s}}|{{date_cn}}|{{week}}",
            "zh-CN",
        );
        assert_eq!(zh, "2026|09|28|14:05:09|2026年09月28日|星期一");
        // 英文界面语言下星期输出英文；缺失语言设置按中文兜底。
        let en = expand_phrase_placeholders_with(fixed_now(), None, "{{week}}", "en-US");
        assert_eq!(en, "Monday");
        let unset = expand_phrase_placeholders_with(fixed_now(), None, "{{week}}", "");
        assert_eq!(unset, "星期一");
    }

    #[test]
    fn phrase_placeholders_offsets_all_units() {
        // 偏移矩阵：天/周/时/分、正负、零偏移、跨午夜（+12h 过零点归次日）、
        // 组合中文名。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{date+1d}} {{date-7d}} {{time+30m}} {{datetime+2h}} {{week+1d}} {{date_cn+3d}} {{date+12h}} {{date+0d}} {{time-0m}}",
            "zh-CN",
        );
        assert_eq!(
            out,
            "2026-09-29 2026-09-21 14:35 2026-09-28 16:05 星期二 2026年10月01日 2026-09-29 2026-09-28 14:05"
        );
    }

    #[test]
    fn phrase_placeholders_invalid_offsets_verbatim() {
        // 非法偏移（未知单位/缺数字/缺单位/含空白）与剪贴板带偏移一律整段
        // 原样保留；未闭合 "{{" 亦原样。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            Some("剪"),
            "{{date+3x}} {{date+3}} {{date+d}} {{date +1d}} {{clipboard+1d}} {{+1d}} {{}} {{date",
            "zh-CN",
        );
        assert_eq!(
            out,
            "{{date+3x}} {{date+3}} {{date+d}} {{date +1d}} {{clipboard+1d}} {{+1d}} {{}} {{date"
        );
    }

    #[test]
    fn phrase_placeholders_offset_overflow_is_verbatim() {
        // 超长数字（>6 位）按未知保留，不因时长溢出 panic。
        let out = expand_phrase_placeholders_with(
            fixed_now(),
            None,
            "{{date+99999999d}}",
            "zh-CN",
        );
        assert_eq!(out, "{{date+99999999d}}");
    }
}
