//! 用户可行动错误的机器码（2026-12-05）：后端命令以中文字符串返回错误原因，
//! 其中一部分需要前端结构化处理（换名重试、提示重新选择分组），而不是吞成
//! 「请重试」。机制：错误串开头加稳定的 `[code:名字][:参数] ` 前缀，人类可读
//! 文案原样跟在后面——不认识前缀的展示面最多多显示一小段，认识的前端解析器
//! （src/utils/resourceSaveError.ts）按码分发并把前缀从展示文案里剥掉。
//!
//! 为什么不用 JSON 结构化错误：invoke 拒绝值改形状会波及全部 40+ 命令的前端
//! catch（String(err) 变 [object Object]）；为什么不用事件旁路：错误必须与
//! invoke 调用一一对应。前缀方案向后兼容、逐命令迁入。
//!
//! 契约三方锁定：
//! - 发码端：本模块的 user_error* 是唯一出口，文案与码经 src-tauri 测试锁定；
//! - 解析端：resourceSaveError.ts 优先按码分发（旧子串匹配仅作兼容回退），
//!   守卫规则 20 保证文案匹配不散落；
//! - 展示面：展示此类错误的界面统一走解析器 / describeResourceSaveError 去码。

/// 用户可行动错误的统一出口：码 + 人类可读文案。码为小写 snake_case；
/// 文案本身由 src-tauri 测试锁定（与前端解析器的兼容回退一致）。
pub(crate) fn user_error(code: &str, message: &str) -> String {
    format!("[code:{code}] {message}")
}

/// 带结构化参数的版本（参数从文案里拆出来供前端直接使用，如冲突文件名）。
/// 参数可含任意字符（含 `]`），解析端从右往左找 `] ` 分隔并对人类文案前缀
/// 校验，不会因参数内容截断。
pub(crate) fn user_error_with(code: &str, param: &str, message: &str) -> String {
    format!("[code:{code}:{param}] {message}")
}

/// 首批码表（文案即前端兼容回退的契约串，改码必须同步 resourceSaveError.ts）：
/// - resource_name_exists <冲突文件名>：目标分组已存在同名文件（换名重试）；
/// - resource_group_missing：目标分组不存在（可能已被删除，重新选择）；
/// - resource_name_invalid：名称校验失败（非法字符 / 保留名 / 超长）；
/// - collect_url_unsupported：采集地址不受支持（blob:/非 http(s)；扩展侧
///   应先经 webRequest 嗅探出真实直链/清单地址再提交）。
pub(crate) mod codes {
    pub(crate) const RESOURCE_NAME_EXISTS: &str = "resource_name_exists";
    pub(crate) const RESOURCE_GROUP_MISSING: &str = "resource_group_missing";
    pub(crate) const RESOURCE_NAME_INVALID: &str = "resource_name_invalid";
    pub(crate) const COLLECT_URL_UNSUPPORTED: &str = "collect_url_unsupported";
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 线上格式钉住：前端解析器按这个形状切分（resourceSaveError.test.ts
    /// 用同一字面量对拍）。改动即双侧破坏，必须同提交迁移。
    #[test]
    fn wire_format_is_stable() {
        assert_eq!(
            user_error(codes::RESOURCE_GROUP_MISSING, "资源分组不存在"),
            "[code:resource_group_missing] 资源分组不存在"
        );
        assert_eq!(
            user_error_with(
                codes::RESOURCE_NAME_EXISTS,
                "clash.txt",
                "已存在同名文件：clash.txt"
            ),
            "[code:resource_name_exists:clash.txt] 已存在同名文件：clash.txt"
        );
        // 参数含分隔符字符也不含糊：文案跟着参数走，解析端按最后一个 `] ` 切。
        let coded = user_error_with(
            codes::RESOURCE_NAME_EXISTS,
            "a] b].txt",
            "已存在同名文件：a] b].txt",
        );
        assert!(coded.starts_with("[code:resource_name_exists:a] b].txt] 已存在同名文件："));
    }
}
