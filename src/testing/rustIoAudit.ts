// Rust 命令面「文件 IO 线程归属」静态审计（架构守卫规则 32 的实现）。
//
// 背景：Tauri 对非 async 命令内联执行（tauri-macros 的 body_blocking），wry 在
// WebView2 的 WebResourceRequested 回调里同步调用协议处理器——同步命令的
// 函数体跑在 UI 线程上。任意大小的文件复制 / 读取 / 目录遍历落在同步命令
// 里，就会在其执行期间冻结窗口拖拽、全局快捷键与全部 IPC（前端心跳也走
// IPC，卡够久还会触发 lib.rs 的看门狗误判并强制重载页面）。
//
// 做法：从 lib.rs 的 generate_handler! 注册清单出发，沿「同线程调用边」做
// 可达性分析——调用边取函数体内「标识符(」形式的自由函数调用，被调方按
// 同名 fn 解析（同文件优先，impl / trait 内的方法不参与按名解析）；
// spawn_blocking / 线程 spawn 的括号区视为卸载区，区内的调用与 IO 不再
// 跟进。实现是正则 + 括号配平的保守扫描而非 Rust 语法分析：宏调用、函数
// 指针、方法调用解析不到（漏报可接受，规则 28 同哲学），误报经守卫的显式
// 豁免清单处理。
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

export interface IoOffense {
  /** 注册清单里的命令名（generate_handler! 条目的末段标识符） */
  command: string;
  /** 命令是否 async（false = 函数体跑在 UI 线程） */
  isAsync: boolean;
  /** 发生 IO 的文件（相对项目根，POSIX 分隔符）与行号 */
  file: string;
  line: number;
  /** 调用链：命令 fn → … → 发生 IO 的 fn */
  chain: string[];
  /** 命中的 IO 标记原文 */
  token: string;
}

const KEYWORDS = new Set([
  "if", "while", "for", "match", "return", "else", "in", "as", "fn", "unsafe",
  "const", "let", "loop", "break", "continue", "yield", "await",
]);

// 内容级文件 IO 标记：复制 / 读 / 写 / 改名 / 删除 / 目录遍历 / 垃圾桶 /
// 图像解码读盘 / 线程休眠。刻意不含 `exists` / `is_file` / `metadata` /
// `create_dir` / `canonicalize` 这类元数据操作——路径校验与「取目录即建」
// 遍布各命令，纳入会让守卫淹没在噪声里。
const IO_TOKEN_RE = new RegExp(
  [
    "\\bfs::(?:copy|read|write|rename|remove|hard_link|File)[A-Za-z0-9_]*",
    "\\bFile::(?:open|create|options)\\b",
    "\\bWalkDir::new\\b",
    // 外部 trash crate 的入口；crate 内另有 `db::trash` 模块（经 super:: 引用），
    // 不按 `trash::` 前缀整体放行。
    "\\btrash::(?:delete|os_limited::(?:list|restore_all|purge_all))\\b",
    "\\bimage::(?:open|io::Reader::open|ImageReader::open)\\b",
    "\\b(?:std::)?thread::sleep\\b",
  ].join("|"),
  "g",
);

const CHAR_LIT_RE = /^'(?:\\u\{[0-9a-fA-F]{1,6}\}|\\.|[^'\\])'/;
const RAW_STR_RE = /^(b?r)(#*)"/;
const isIdentChar = (ch: string | undefined) => !!ch && /[A-Za-z0-9_]/.test(ch);

/**
 * 把注释与字符串 / 字符字面量的内容替换成空格（保留换行，长度不变），
 * 让括号配平与标识符扫描不被字面量里的 `{`、`"`、`//` 干扰。
 */
export function maskRust(source: string): string {
  const out = source.split("");
  const n = source.length;
  const blank = (from: number, to: number) => {
    for (let k = from; k < to; k++) if (out[k] !== "\n") out[k] = " ";
  };
  let i = 0;
  while (i < n) {
    const c = source[i];
    if (c === "/" && source[i + 1] === "/") {
      let j = i;
      while (j < n && source[j] !== "\n") j++;
      blank(i, j);
      i = j;
      continue;
    }
    if (c === "/" && source[i + 1] === "*") {
      // Rust 块注释可嵌套。
      let depth = 0;
      let j = i;
      while (j < n) {
        if (source[j] === "/" && source[j + 1] === "*") {
          depth++;
          j += 2;
          continue;
        }
        if (source[j] === "*" && source[j + 1] === "/") {
          depth--;
          j += 2;
          if (depth === 0) break;
          continue;
        }
        j++;
      }
      blank(i, j);
      i = j;
      continue;
    }
    const rawStart = (c === "r" || (c === "b" && source[i + 1] === "r")) && !isIdentChar(source[i - 1]);
    if (rawStart) {
      const raw = RAW_STR_RE.exec(source.slice(i, i + 16));
      if (raw) {
        const close = `"${raw[2]}`;
        const end = source.indexOf(close, i + raw[0].length);
        blank(i + raw[0].length, end === -1 ? n : end);
        i = end === -1 ? n : end + close.length;
        continue;
      }
    }
    if (c === '"' || (c === "b" && source[i + 1] === '"' && !isIdentChar(source[i - 1]))) {
      const start = c === "b" ? i + 2 : i + 1;
      let j = start;
      while (j < n) {
        if (source[j] === "\\") {
          j += 2;
          continue;
        }
        if (source[j] === '"') break;
        j++;
      }
      blank(start, Math.min(j, n));
      i = j + 1;
      continue;
    }
    if (c === "'") {
      const literal = CHAR_LIT_RE.exec(source.slice(i, i + 12));
      // 不匹配字符字面量的撇号是生命周期 / 标签，原样保留。
      if (literal) {
        blank(i + 1, i + literal[0].length - 1);
        i += literal[0].length;
        continue;
      }
    }
    i++;
  }
  return out.join("");
}

/** 从 open（必须是 openCh）起做括号配平，返回闭合位置；不配平返回 -1。 */
function matchDelim(masked: string, open: number, openCh: string, closeCh: string): number {
  let depth = 0;
  for (let i = open; i < masked.length; i++) {
    const ch = masked[i];
    if (ch === openCh) depth++;
    else if (ch === closeCh) {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

interface RustFn {
  name: string;
  file: string;
  bodyStart: number;
  bodyEnd: number;
  isAsync: boolean;
  isCommand: boolean;
  /** 自由函数（不在 impl / trait 块内）——只有这类才按名解析调用边 */
  isFree: boolean;
}

interface RustFile {
  path: string;
  masked: string;
  fns: RustFn[];
  lineStarts: number[];
  /** 本文件声明的子模块名（`mod x;`） */
  modules: Set<string>;
}

const FN_HEAD_RE = /\bfn\s+([A-Za-z_][A-Za-z0-9_]*)/g;
const TEST_MOD_RE = /#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z_][A-Za-z0-9_]*\s*\{/g;
const IMPL_HEADER_RE = /^(?:\s|#[^\]]*\])*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(impl|trait)\b/;
const LOCAL_MOD_RE = /^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;/gm;

function lineOf(file: RustFile, offset: number): number {
  let lo = 0;
  let hi = file.lineStarts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (file.lineStarts[mid] <= offset) lo = mid;
    else hi = mid - 1;
  }
  return lo + 1;
}

/**
 * 每个位置所处最内层未闭合 `{` 块的「块头起点」（上一个 `}` / `;` / `{`
 * 之后）；顶层为 -1。用于判断 fn 是否定义在 impl / trait 块内。
 */
function enclosingBlockHeaders(masked: string): Int32Array {
  const enclosing = new Int32Array(masked.length).fill(-1);
  const stack: number[] = [];
  let lastBoundary = 0;
  for (let i = 0; i < masked.length; i++) {
    const ch = masked[i];
    if (ch === "{") {
      stack.push(lastBoundary);
      lastBoundary = i + 1;
    } else if (ch === "}") {
      stack.pop();
      lastBoundary = i + 1;
    } else if (ch === ";") {
      lastBoundary = i + 1;
    }
    enclosing[i] = stack.length > 0 ? stack[stack.length - 1]! : -1;
  }
  return enclosing;
}

function scanRustFile(path: string, raw: string): RustFile {
  const masked = maskRust(raw);
  const lineStarts: number[] = [0];
  for (let i = 0; i < masked.length; i++) if (masked[i] === "\n") lineStarts.push(i + 1);
  const enclosing = enclosingBlockHeaders(masked);

  // #[cfg(test)] mod … {…} 的正文区间：其中的同名 fn 不参与命令图解析。
  const testRanges: Array<[number, number]> = [];
  for (const match of masked.matchAll(TEST_MOD_RE)) {
    const bodyStart = match.index + match[0].length - 1;
    const bodyEnd = matchDelim(masked, bodyStart, "{", "}");
    if (bodyEnd !== -1) testRanges.push([bodyStart, bodyEnd]);
  }
  const inTestModule = (offset: number) =>
    testRanges.some(([from, to]) => offset >= from && offset <= to);

  const fns: RustFn[] = [];
  for (const match of masked.matchAll(FN_HEAD_RE)) {
    const fnKeyword = match.index;
    if (inTestModule(fnKeyword)) continue;
    const paramsOpen = masked.indexOf("(", fnKeyword + match[0].length);
    if (paramsOpen === -1) continue;
    const paramsClose = matchDelim(masked, paramsOpen, "(", ")");
    if (paramsClose === -1) continue;
    // 参数表之后的首个 `{` 即函数体；先遇到 `;` 是 trait / extern 声明，无体。
    let bodyStart = -1;
    let depth = 0;
    for (let i = paramsClose + 1; i < masked.length; i++) {
      const ch = masked[i];
      if (ch === "(" || ch === "[") depth++;
      else if (ch === ")" || ch === "]") depth--;
      else if (depth === 0 && ch === ";") break;
      else if (depth === 0 && ch === "{") {
        bodyStart = i;
        break;
      }
    }
    if (bodyStart === -1) continue;
    const bodyEnd = matchDelim(masked, bodyStart, "{", "}");
    if (bodyEnd === -1) continue;
    // 属性区：上一个 `}` / `;` / `{` 到 fn 关键字之间（文档注释已被抹成
    // 空格，属性本身保留）。
    let regionStart = 0;
    for (let i = fnKeyword - 1; i >= 0; i--) {
      const ch = masked[i];
      if (ch === "}" || ch === ";" || ch === "{") {
        regionStart = i + 1;
        break;
      }
    }
    const attrs = masked.slice(regionStart, fnKeyword);
    if (/#\[\s*test\s*\]/.test(attrs)) continue;
    const blockHeaderStart = enclosing[fnKeyword]!;
    fns.push({
      name: match[1],
      file: path,
      bodyStart,
      bodyEnd,
      isAsync:
        /\basync\s*$/.test(attrs) ||
        /#\[\s*(?:tauri::)?command\s*\(\s*async\s*\)\]/.test(attrs),
      isCommand: /#\[\s*(?:tauri::)?command\b/.test(attrs),
      isFree: blockHeaderStart === -1 || !IMPL_HEADER_RE.test(masked.slice(blockHeaderStart, fnKeyword)),
    });
  }
  const modules = new Set(Array.from(masked.matchAll(LOCAL_MOD_RE), (match) => match[1]));
  return { path, masked, fns, lineStarts, modules };
}

function collectRustSources(root: string, out: string[] = []): string[] {
  for (const entry of readdirSync(root)) {
    const full = join(root, entry);
    if (statSync(full).isDirectory()) {
      // bin/ 是独立二进制的根，不被应用库引用；tests/ 与 *_tests.rs 是测试。
      if (entry === "bin" || entry === "tests") continue;
      collectRustSources(full, out);
    } else if (entry.endsWith(".rs") && !entry.endsWith("_tests.rs")) {
      out.push(full);
    }
  }
  return out;
}

/** 调用点：标识符紧邻 `(`（允许夹 turbofish）。 */
const CALL_RE = /([A-Za-z_][A-Za-z0-9_]*)\s*(?:::\s*<[^(){}]*>)?\s*\(/g;
/** 调用名之前的路径前缀（`crate::db::` / `std::fs::` / 空）。 */
const PATH_BEFORE_RE = /((?:[A-Za-z_][A-Za-z0-9_]*::)*)$/;
/** 线程 / 异步任务 spawn 的调用形态（crate 内同名 fn 如 `ocr::spawn` 不算）。 */
const THREAD_SPAWN_BEFORE_RE = /(?:(?:std::)?thread::|\)\s*\.|async_runtime::|runtime::|tokio::)$/;

/**
 * 以函数值传入的 crate 内自由函数：`.map(helper)` / `.and_then(helper)` 这类
 * 适配器实参没有 `(`，CALL_RE 扫不到，但被调函数同样在同一线程上执行。
 * 真实漏报：资源搜索 `.and_then(resource_search_text_lower)` 让同步的列表
 * 命令逐个读文件正文，审计一直没报。只认「适配器方法( + 可选路径 + 标识符
 * + , 或 )」这一种形态：闭包以 `|` 开头不命中（闭包体内的调用仍由 CALL_RE
 * 扫到）；外部路径（`Path::new` / `str::to_lowercase`）同 CALL_RE 的路径规则
 * 不产生调用边。
 */
const FN_VALUE_ARG_RE = new RegExp(
  "\\.(?:map|and_then|filter_map|find_map|flat_map|for_each|then|or_else|ok_or_else|unwrap_or_else|get_or_insert_with)" +
    "\\(\\s*((?:[A-Za-z_][A-Za-z0-9_]*::)*)?([A-Za-z_][A-Za-z0-9_]*)\\s*[,)]",
  "g",
);

/**
 * 卸载区：blocking_io(…) / spawn_blocking(…) 与线程 / 异步任务 spawn(…) 的括号区。
 * blocking_io 是本项目对 spawn_blocking 的统一封装（src-tauri/src/infra/offload.rs）。
 * 同步上下文里两者只能经 block_on 兑现，仍卡在当前线程，不算卸载。
 */
function offloadRanges(masked: string, from: number, to: number, asyncCtx: boolean) {
  const ranges: Array<[number, number]> = [];
  for (const match of masked.slice(from, to).matchAll(CALL_RE)) {
    const name = match[1];
    if (name !== "spawn" && name !== "spawn_blocking" && name !== "blocking_io") continue;
    if (name !== "spawn" && !asyncCtx) continue;
    if (name === "spawn") {
      const identStart = from + match.index;
      const before = masked.slice(Math.max(0, identStart - 80), identStart);
      if (!THREAD_SPAWN_BEFORE_RE.test(before)) continue;
    }
    const open = from + match.index + match[0].length - 1;
    const close = matchDelim(masked, open, "(", ")");
    if (close !== -1) ranges.push([open, close]);
  }
  return ranges;
}

const inRanges = (ranges: Array<[number, number]>, offset: number) =>
  ranges.some(([from, to]) => offset >= from && offset <= to);

/**
 * 审计注册命令可达的文件 IO。
 * @param projectRoot 项目根（含 src-tauri/）
 * @param asyncToo   是否把 async 命令也算违规（IO 落在 tokio worker 而非阻塞池）
 */
export function auditCommandIo(projectRoot: string, asyncToo = false): IoOffense[] {
  const rustRoot = join(projectRoot, "src-tauri", "src");
  const files = new Map<string, RustFile>();
  for (const path of collectRustSources(rustRoot)) {
    const rel = relative(projectRoot, path).replace(/\\/g, "/");
    files.set(rel, scanRustFile(rel, readFileSync(path, "utf8")));
  }
  const libRs = files.get("src-tauri/src/lib.rs");
  if (!libRs) return [];
  // crate 内全部模块名（各文件 `mod x;` 的并集）：`x::foo(` 的首段命中才
  // 可能是 crate 内调用——db 子模块之间经 `use super::*` 互相以 `trash_backend::`
  // 这类兄弟模块名限定调用，只认 lib.rs 顶层模块会漏掉这些调用边。
  const crateModules = new Set<string>();
  for (const file of files.values()) for (const name of file.modules) crateModules.add(name);

  const byName = new Map<string, RustFn[]>();
  const commandsByName = new Map<string, RustFn[]>();
  for (const file of files.values()) {
    for (const fn of file.fns) {
      if (fn.isCommand) commandsByName.set(fn.name, [...(commandsByName.get(fn.name) ?? []), fn]);
      // impl / trait 内的方法只经 `Type::method(` 或 `.method(` 调用，按名
      // 解析会与同名自由函数串线（`Vec::new` → crate 内某个 `fn new`）。
      if (!fn.isFree) continue;
      byName.set(fn.name, [...(byName.get(fn.name) ?? []), fn]);
    }
  }

  const handlerStart = libRs.masked.indexOf("generate_handler!");
  const handlerOpen = libRs.masked.indexOf("(", handlerStart);
  const handlerClose = matchDelim(libRs.masked, handlerOpen, "(", ")");
  if (handlerStart === -1 || handlerClose === -1) return [];
  const registered = Array.from(
    libRs.masked.slice(handlerStart, handlerClose).matchAll(/((?:[a-z_]+::)*)([a-z_][a-z0-9_]*)\s*,/g),
    (match) => ({ prefix: match[1], name: match[2] }),
  );

  const offenses: IoOffense[] = [];
  const seen = new Set<string>();
  for (const { prefix, name } of registered) {
    const commandDefs = commandsByName.get(name) ?? [];
    // 注册路径 `db::foo` / `ai::foo`：首段是模块目录，定义经 pub use 重导出。
    const module = prefix ? prefix.split("::")[0] : null;
    const scoped = commandDefs.filter((fn) =>
      module
        ? fn.file === `src-tauri/src/${module}.rs` || fn.file.startsWith(`src-tauri/src/${module}/`)
        : fn.file === "src-tauri/src/lib.rs",
    );
    for (const root of scoped.length > 0 ? scoped : commandDefs) {
      if (root.isAsync && !asyncToo) continue;
      // 深度优先走同线程调用边；visited 键含上下文（同一 fn 在 UI 与 worker
      // 两种上下文下各判一次）。
      const stack: Array<{ fn: RustFn; asyncCtx: boolean; chain: string[] }> = [
        { fn: root, asyncCtx: root.isAsync, chain: [root.name] },
      ];
      const visited = new Set<string>();
      while (stack.length > 0) {
        const { fn, asyncCtx, chain } = stack.pop()!;
        const key = `${fn.file}:${fn.bodyStart}:${asyncCtx ? "a" : "s"}`;
        if (visited.has(key) || chain.length > 16) continue;
        visited.add(key);
        const file = files.get(fn.file)!;
        const ranges = offloadRanges(file.masked, fn.bodyStart, fn.bodyEnd, asyncCtx);
        const body = file.masked.slice(fn.bodyStart, fn.bodyEnd);
        for (const match of body.matchAll(IO_TOKEN_RE)) {
          const offset = fn.bodyStart + match.index;
          if (inRanges(ranges, offset)) continue;
          const dedupe = `${name}|${fn.file}:${lineOf(file, offset)}|${match[0]}`;
          if (seen.has(dedupe)) continue;
          seen.add(dedupe);
          offenses.push({
            command: name,
            isAsync: root.isAsync,
            file: fn.file,
            line: lineOf(file, offset),
            chain,
            token: match[0],
          });
        }
        for (const match of body.matchAll(CALL_RE)) {
          const offset = fn.bodyStart + match.index;
          if (inRanges(ranges, offset)) continue;
          const identStart = offset;
          const beforeChar = file.masked[identStart - 1];
          // `.foo(` 是方法调用，按名解析不到自由函数。
          if (beforeChar === ".") continue;
          if (KEYWORDS.has(match[1])) continue;
          // 路径限定调用只认 crate 内路径：`crate::` / `self::` / `super::`
          // 或首段是 crate / 本文件的模块名；`Vec::new` / `std::fs::read`
          // 这类外部路径不产生调用边。
          const pathPrefix = PATH_BEFORE_RE.exec(file.masked.slice(Math.max(0, identStart - 120), identStart))![1];
          if (pathPrefix) {
            const head = pathPrefix.split("::")[0];
            if (head !== "crate" && head !== "self" && head !== "super" && !crateModules.has(head)) {
              continue;
            }
          }
          for (const callee of byName.get(match[1]) ?? []) {
            stack.push({ fn: callee, asyncCtx: asyncCtx || callee.isAsync, chain: [...chain, callee.name] });
          }
        }
        // 函数值实参（FN_VALUE_ARG_RE）：没有 `(` 的调用边，路径规则同上。
        for (const match of body.matchAll(FN_VALUE_ARG_RE)) {
          const offset = fn.bodyStart + match.index;
          if (inRanges(ranges, offset)) continue;
          const pathPrefix = match[1] || "";
          if (pathPrefix) {
            const head = pathPrefix.split("::")[0];
            if (head !== "crate" && head !== "self" && head !== "super" && !crateModules.has(head)) {
              continue;
            }
          }
          for (const callee of byName.get(match[2]) ?? []) {
            stack.push({ fn: callee, asyncCtx: asyncCtx || callee.isAsync, chain: [...chain, callee.name] });
          }
        }
      }
    }
  }
  return offenses;
}
