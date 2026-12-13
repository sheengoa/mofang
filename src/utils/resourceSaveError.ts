// 资源保存类后端错误的结构解析：后端命令以中文字符串返回错误原因，其中
// 一部分是用户可行动的（换一个名称、重新选分组），界面不得把它们吞成
// 「保存失败，请重试」——重试对重名这类失败永远无效。本模块是错误文案
// 结构知识的唯一位置（守卫：architectureGuard 规则 20）。
//
// 2026-12-05 起后端给可行动错误加稳定码前缀（src-tauri/src/infra/error_code.rs，
// `[code:<名>[:<参数>] ]<人类文案>`），本解析器优先按码分发——文案改动不再
// 破坏结构识别；旧子串匹配保留为兼容回退（对拍旧文案的 Rust 测试仍在）。

export type ResourceSaveError =
  | { kind: "nameExists"; fileName: string } // 目标分组已存在同名文件
  | { kind: "groupMissing" } // 目标分组不存在（可能已被删除）
  | { kind: "nameInvalid"; message: string }; // 名称校验失败（非法字符/保留名等）

const NAME_EXISTS_PREFIX = "已存在同名文件：";
const GROUP_MISSING_MESSAGE = "资源分组不存在";

/** 与 src-tauri/src/infra/error_code.rs 的 codes 模块对拍（rust 测试锁线上格式）。 */
const NAME_EXISTS_CODE = "resource_name_exists";
const GROUP_MISSING_CODE = "resource_group_missing";
const NAME_INVALID_CODE = "resource_name_invalid";

const messageOf = (error: unknown): string =>
  typeof error === "string"
    ? error
    : error instanceof Error
      ? error.message
      : "";

/**
 * 切分码前缀：`[code:名] 文案` 或 `[code:名:参数] 文案`。参数与文案都可能
 * 含 `] `，所以从左到右枚举 `] ` 切点：已知码要求切后的文案以它的人类前缀
 * 开头（切早了文案对不上，自动跳过）；未知码取第一个切点只剥前缀。
 */
function splitCodedPrefix(raw: string): { code: string; param: string | null; message: string } | null {
  if (!raw.startsWith("[code:")) return null;
  const body = raw.slice("[code:".length);
  const expected: Record<string, string> = {
    [NAME_EXISTS_CODE]: NAME_EXISTS_PREFIX,
    [GROUP_MISSING_CODE]: GROUP_MISSING_MESSAGE,
  };
  for (let end = body.indexOf("] "); end >= 0; end = body.indexOf("] ", end + 1)) {
    const header = body.slice(0, end);
    const rest = body.slice(end + 2);
    const colon = header.indexOf(":");
    const code = colon < 0 ? header : header.slice(0, colon);
    if (!/^[a-z0-9_]+$/.test(code)) continue; // 还在参数里，往右找真正的头部
    const prefix = expected[code];
    if (prefix === undefined || rest.startsWith(prefix)) {
      return { code, param: colon < 0 ? null : header.slice(colon + 1), message: rest };
    }
  }
  return null;
}

export function parseResourceSaveError(error: unknown): ResourceSaveError | null {
  const raw = messageOf(error);
  const coded = splitCodedPrefix(raw);
  if (coded) {
    if (coded.code === NAME_EXISTS_CODE) {
      const fileName = (coded.param ?? "").trim();
      return fileName ? { kind: "nameExists", fileName } : null;
    }
    if (coded.code === GROUP_MISSING_CODE) return { kind: "groupMissing" };
    if (coded.code === NAME_INVALID_CODE) return { kind: "nameInvalid", message: coded.message };
    return null; // 未知码：调用方回退泛化文案（码前缀不外泄）
  }
  // 兼容回退：旧版后端 / 未迁入的错误仍是纯文案。
  if (raw.startsWith(NAME_EXISTS_PREFIX)) {
    const fileName = raw.slice(NAME_EXISTS_PREFIX.length).trim();
    return fileName ? { kind: "nameExists", fileName } : null;
  }
  if (raw === GROUP_MISSING_MESSAGE) return { kind: "groupMissing" };
  // 命名校验失败的消息族（文件名不能为空/超长/以点号开头/包含非法字符/
  // 系统保留名称），与详情页重命名共用 validate_resource_rename_stem 文案。
  if (raw.includes("文件名")) return { kind: "nameInvalid", message: raw };
  return null;
}

/**
 * 展示用：结构化错误给干净的人类文案（码前缀已剥），其余原样。供原样
 * 展示后端错误的界面（移动对话框、重命名行内错误等）统一去码。
 */
export function describeResourceSaveError(error: unknown): string {
  const raw = messageOf(error);
  const parsed = parseResourceSaveError(error);
  if (!parsed) {
    // 未知码（解析器尚未认识的新码）：至少把码前缀剥掉，不透给用户。
    const stripped = raw.replace(/^[code:[a-z0-9_]+(?::[^]]*)?] /, "");
    return stripped === raw ? raw : stripped;
  }
  if (parsed.kind === "nameExists") return `${NAME_EXISTS_PREFIX}${parsed.fileName}`;
  if (parsed.kind === "groupMissing") return GROUP_MISSING_MESSAGE;
  return parsed.message;
}
