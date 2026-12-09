// rustIoAudit 的行为单测：maskRust 的字面量 / 注释抹除，以及守卫规则 32 在
// 受控样例工程上的判定（直调 / 传递 / 卸载 / 误报陷阱）。
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { auditCommandIo, maskRust } from "./rustIoAudit";

const created: string[] = [];
afterEach(() => {
  for (const dir of created.splice(0)) rmSync(dir, { recursive: true, force: true });
});

/** 最小样例工程：lib.rs 注册清单 + db / media 模块。 */
function fixture(files: Record<string, string>): string {
  const root = mkdtempSync(join(tmpdir(), "mofang-rust-io-audit-"));
  created.push(root);
  for (const [relative, content] of Object.entries(files)) {
    const target = join(root, relative);
    mkdirSync(join(target, ".."), { recursive: true });
    writeFileSync(target, content, "utf8");
  }
  return root;
}

const summarize = (root: string, asyncToo = false) =>
  auditCommandIo(root, asyncToo).map((offense) => ({
    command: offense.command,
    isAsync: offense.isAsync,
    chain: offense.chain.join(" → "),
    token: offense.token,
    where: `${offense.file}:${offense.line}`,
  }));

const LIB_RS = `
mod db;
mod media;
mod offload;

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            db::sync_copy,
            db::sync_via_helper,
            db::async_offloaded,
            db::async_direct,
            db::sync_thread,
            db::sync_assoc_call,
            db::sync_method_call,
            db::sync_meta_only,
            db::sync_literals,
            db::sync_sibling,
            db::sync_sibling_short,
            media::sync_read,
        ])
        .run(|_, _| {});
}
`;

const DB_MOD = `
pub(crate) mod files;
pub(crate) mod trash_backend;
pub(crate) use files::*;
`;

const DB_FILES = `
use crate::offload::blocking_io;

#[tauri::command]
pub fn sync_copy(app: AppHandle, src: String) -> Result<(), String> {
    std::fs::copy(&src, "dst")?;
    Ok(())
}

fn copy_helper(path: &str) -> std::io::Result<()> {
    let bytes = std::fs::read(path)?;
    std::fs::write("out", bytes)
}

#[tauri::command]
pub fn sync_via_helper(app: AppHandle, src: String) -> Result<(), String> {
    copy_helper(&src).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn async_offloaded(app: AppHandle, src: String) -> Result<(), String> {
    blocking_io(move || copy_helper(&src).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn async_direct(src: String) -> Result<(), String> {
    std::fs::remove_file(&src).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn sync_thread(src: String) -> Result<(), String> {
    std::thread::spawn(move || {
        let _ = std::fs::write("out", src);
    });
    Ok(())
}

// 与关联函数同名的自由函数：Vec::new() / Store::new() 不得被串到它。
fn new() {
    let _ = std::fs::remove_dir_all("x");
}

struct Store;

impl Store {
    fn new() {}
    fn save(&self) {
        let _ = std::fs::rename("a", "b");
    }
}

#[tauri::command]
pub fn sync_assoc_call() -> Vec<String> {
    let v = Vec::new();
    let p = std::path::Path::new("a");
    let _ = p;
    v
}

#[tauri::command]
pub fn sync_method_call() {
    Store::new().save();
}

#[tauri::command]
pub fn sync_meta_only(path: String) -> bool {
    let _ = std::fs::create_dir_all(&path);
    let _ = std::fs::metadata(&path);
    let _ = std::fs::canonicalize(&path);
    path.is_file()
}

#[tauri::command]
pub fn sync_literals() -> String {
    // std::fs::copy(a, b) 注释里的标记不算
    let s = "std::fs::write(x, y)";
    let r = r#"std::fs::remove_file(z) } {"#;
    let c = '{';
    let lifetime: &'static str = "std::fs::read(q)";
    /* 嵌套 /* 注释 */ std::fs::rename(a, b) */
    format!("{s} {r} {c} {lifetime}")
}

#[tauri::command]
pub fn sync_sibling(path: String) -> Result<(), String> {
    crate::db::trash_backend::send_to_trash(&path)
}

#[tauri::command]
pub fn sync_sibling_short(path: String) -> Result<(), String> {
    trash_backend::send_to_trash(&path)
}

#[tauri::command]
pub fn unregistered_io() {
    let _ = std::fs::write("out", b"x");
}

#[cfg(test)]
mod tests {
    #[test]
    pub fn sync_copy() {
        let _ = std::fs::remove_file("test-body-must-not-count");
    }
}
`;

const DB_TRASH_BACKEND = `
/// 外部 trash crate 的入口算 IO；crate 内同名模块的函数不算。
pub(crate) fn send_to_trash(path: &str) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

pub(crate) fn revive() {
    trash::revive_record();
}
`;

const MEDIA = `
#[tauri::command]
pub fn sync_read(path: String) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}
`;

const sample = () =>
  fixture({
    "src-tauri/src/lib.rs": LIB_RS,
    "src-tauri/src/db/mod.rs": DB_MOD,
    "src-tauri/src/db/files.rs": DB_FILES,
    "src-tauri/src/db/trash_backend.rs": DB_TRASH_BACKEND,
    "src-tauri/src/media.rs": MEDIA,
  });

describe("maskRust", () => {
  it("抹掉注释与字符串 / 原始字符串 / 字符字面量的内容，保留长度与换行", () => {
    const source = [
      'fn a() { // 注释 "引号" { 不配平',
      '    let s = "字串 \\" 里 { 有 } 括号";',
      '    let r = r#"原始 "字串" } { "#;',
      "    let c = '{';",
      "    let lt: &'a str = s; // 生命周期不是字符字面量",
      "    /* 嵌套 /* 注释 */ 仍注释 */ let x = 1;",
      "}",
    ].join("\n");
    const masked = maskRust(source);
    expect(masked).toHaveLength(source.length);
    expect(masked.split("\n")).toHaveLength(source.split("\n").length);
    expect(masked).toContain("fn a() {");
    expect(masked).toContain("&'a str = s;");
    expect(masked).toContain("let c = ' ';");
    expect(masked).toContain("let x = 1;");
    for (const literal of ["字串", "原始", "注释", "引号", "不配平", "生命周期"]) {
      expect(masked).not.toContain(literal);
    }
    // 抹除后花括号必须配平——函数体边界扫描依赖这一点（样例真实只有
    // 函数体的一对花括号，其余都在注释 / 字面量里）。
    const opens = masked.split("{").length - 1;
    const closes = masked.split("}").length - 1;
    expect(opens).toBe(1);
    expect(closes).toBe(1);
  });
});

describe("auditCommandIo", () => {
  it("同步命令直达与经助手传递的文件 IO 都判违规，并给出调用链与位置", () => {
    const offenses = summarize(sample());
    expect(offenses).toEqual([
      {
        command: "sync_copy",
        isAsync: false,
        chain: "sync_copy",
        token: "fs::copy",
        where: "src-tauri/src/db/files.rs:6",
      },
      {
        command: "sync_via_helper",
        isAsync: false,
        chain: "sync_via_helper → copy_helper",
        token: "fs::read",
        where: "src-tauri/src/db/files.rs:11",
      },
      {
        command: "sync_via_helper",
        isAsync: false,
        chain: "sync_via_helper → copy_helper",
        token: "fs::write",
        where: "src-tauri/src/db/files.rs:12",
      },
      {
        command: "sync_sibling",
        isAsync: false,
        chain: "sync_sibling → send_to_trash",
        token: "trash::delete",
        where: "src-tauri/src/db/trash_backend.rs:4",
      },
      {
        command: "sync_sibling_short",
        isAsync: false,
        chain: "sync_sibling_short → send_to_trash",
        token: "trash::delete",
        where: "src-tauri/src/db/trash_backend.rs:4",
      },
      {
        command: "sync_read",
        isAsync: false,
        chain: "sync_read",
        token: "fs::read_to_string",
        where: "src-tauri/src/media.rs:4",
      },
    ]);
  });

  it("卸载区（blocking_io / 线程 spawn）、元数据操作、字面量与注释不判违规", () => {
    const commands = summarize(sample()).map((offense) => offense.command);
    for (const clean of [
      "async_offloaded",
      "sync_thread",
      "sync_assoc_call",
      "sync_method_call",
      "sync_meta_only",
      "sync_literals",
    ]) {
      expect(commands, clean).not.toContain(clean);
    }
  });

  it("未注册的命令不参与审计；同名测试函数不污染调用图", () => {
    const tokens = summarize(sample()).map((offense) => offense.token);
    expect(tokens).not.toContain("test-body-must-not-count");
    const commands = summarize(sample()).map((offense) => offense.command);
    expect(commands).not.toContain("unregistered_io");
  });

  it("async 命令直接做 IO 默认不报（不卡 UI 线程），开启 asyncToo 后以 worker 标记报出", () => {
    expect(summarize(sample()).map((offense) => offense.command)).not.toContain("async_direct");
    const asyncOffense = summarize(sample(), true).find((offense) => offense.command === "async_direct");
    expect(asyncOffense).toMatchObject({ isAsync: true, chain: "async_direct", token: "fs::remove_file" });
    // 卸载区在 async 口径下同样成立。
    expect(summarize(sample(), true).map((offense) => offense.command)).not.toContain("async_offloaded");
  });

  it("以函数值传入的 crate 内函数也是调用边（.and_then(helper) 没有括号，此前扫不到）", () => {
    const root = fixture({
      "src-tauri/src/lib.rs": `
mod db;

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            db::sync_via_fn_value,
            db::async_via_fn_value,
        ])
        .run(|_, _| {});
}
`,
      "src-tauri/src/db/mod.rs": `
use crate::offload::blocking_io;

fn read_helper(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn matches_via_value(path: &std::path::Path) -> bool {
    path.and_then(read_helper).is_some()
}

#[tauri::command]
pub fn sync_via_fn_value(path: String) -> bool {
    matches_via_value(std::path::Path::new(&path))
}

#[tauri::command]
pub async fn async_via_fn_value(path: String) -> bool {
    blocking_io(move || matches_via_value(std::path::Path::new(&path))).await
}
`,
    });
    // 同步命令经函数值实参到达读盘助手 → 违规；卸载区内的同一调用边不跟。
    expect(summarize(root)).toEqual([
      {
        command: "sync_via_fn_value",
        isAsync: false,
        chain: "sync_via_fn_value → matches_via_value → read_helper",
        token: "fs::read_to_string",
        where: "src-tauri/src/db/mod.rs:5",
      },
    ]);
  });
});
