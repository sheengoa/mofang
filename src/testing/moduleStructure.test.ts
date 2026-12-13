// 结构守卫：管「文件放哪、谁引用谁」。行为类规则在 architectureGuard.test.ts，
// 本文件只放结构规则（编号自 34 起）；目录地图与「新代码放哪」见仓库根
// ARCHITECTURE.md。白名单与豁免显式列出——新增必须修改本文件（= 强制过评审）。
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const frontRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const toPosix = (path: string) => path.replace(/\\/g, "/");
const relOf = (absolute: string) => toPosix(relative(frontRoot, absolute));
const isDirectory = (path: string) => statSync(path).isDirectory();
const listDir = (dir: string): string[] =>
  readdirSync(dir)
    .filter((entry) => entry !== "node_modules")
    .sort();

/** 目录下全部 .ts/.tsx 源文件（不含测试）。 */
function walkSources(dir: string, out: string[] = []): string[] {
  for (const entry of listDir(dir)) {
    const full = join(dir, entry);
    if (isDirectory(full)) walkSources(full, out);
    else if (/\.tsx?$/.test(entry) && !/\.test\.tsx?$/.test(entry) && !/\.spec\.tsx?$/.test(entry)) {
      out.push(full);
    }
  }
  return out;
}

const allSources = walkSources(frontRoot);
const sourceOf = (file: string) => readFileSync(file, "utf8");

/** 相对说明符按 TypeScript 的解析顺序落到真实文件；解析不到返回 null。 */
function resolveSpecifier(fromFile: string, specifier: string): string | null {
  const base = resolve(dirname(fromFile), specifier);
  const candidates = [base, `${base}.ts`, `${base}.tsx`, join(base, "index.ts"), join(base, "index.tsx")];
  for (const candidate of candidates) {
    try {
      if (statSync(candidate).isFile()) return candidate;
    } catch {
      // 不是文件，继续试下一个候选
    }
  }
  return null;
}

/** 静态 import / export-from / 动态 import。import type 同拦——类型依赖也是依赖。 */
const SPECIFIER = /(?:\bfrom|\bimport|\bimport\s*\()\s*["'](\.{1,2}\/[^"'\n]*)["']/g;

interface Dependency {
  from: string;
  to: string;
}

function collectDependencies(): Dependency[] {
  const dependencies: Dependency[] = [];
  for (const file of allSources) {
    const text = sourceOf(file);
    for (const match of text.matchAll(SPECIFIER)) {
      const target = resolveSpecifier(file, match[1]);
      // 解析不到的不属于本规则（图片、样式等资源另有归属）。
      if (target) dependencies.push({ from: relOf(file), to: relOf(target) });
    }
  }
  return dependencies;
}

describe("结构守卫：文件放哪、谁引用谁", () => {
  it("规则 34：src/ 与 src-tauri/src/ 顶层只允许白名单条目——新模块必须归入既有分层目录", () => {
    // 一个目录只装一类东西：顶层是「层 / 领域」，层内再按领域分。新文件直接
    // 丢在顶层会让分层失去意义，所以顶层条目逐个登记；删掉一个层也要同步
    // 清单（条目必须存在，防清单腐化成摆设）。
    const topLevels = [
      "App.tsx",
      "components",
      "dev",
      "domain",
      "hooks",
      "i18n",
      "main.tsx",
      "pages",
      "stores",
      "styles",
      "testing",
      "types",
      "utils",
      "windows",
    ];
    const entries = listDir(frontRoot);
    expect(
      entries.filter((entry) => !topLevels.includes(entry)),
      "src/ 顶层出现未登记条目：新模块请归入既有分层目录，确需新层先改本清单",
    ).toEqual([]);
    expect(topLevels.filter((entry) => !existsSync(join(frontRoot, entry)))).toEqual([]);

    // 后端顶层 = 入口 + 领域目录（归属见各领域 mod.rs 头注释）+ bin/
    // （Cargo 约定的独立二进制）。
    const backendRoot = resolve(frontRoot, "../src-tauri/src");
    const backendTopLevels = [
      "ai",
      "bin",
      "clipboard",
      "db",
      "ingest",
      "infra",
      "lib.rs",
      "main.rs",
      "media",
      "platform",
      "windows",
    ];
    expect(
      listDir(backendRoot).filter((entry) => !backendTopLevels.includes(entry)),
      "src-tauri/src/ 顶层出现未登记条目：新模块请归入既有领域目录（见 ARCHITECTURE.md「新代码放哪：Rust」）",
    ).toEqual([]);
    expect(
      backendTopLevels.filter((entry) => !existsSync(join(backendRoot, entry))),
    ).toEqual([]);

    // 页面与窗口一层只放目录：一个目录一个页面 / 窗口，不散落共享文件
    // （共享件归 components/，页面私件归该页面目录内）。
    for (const layer of ["pages", "windows"]) {
      const loose = listDir(join(frontRoot, layer)).filter((entry) => !isDirectory(join(frontRoot, layer, entry)));
      expect(loose, `${layer}/ 下不得散落文件`).toEqual([]);
    }
  });

  it("规则 35：依赖只向下——基础层 ← 共用件 ← 页面与窗口，层间不得反向引用", () => {
    // 层级：数字大的可以引用数字小的（及资源层），反之即反向依赖。基础层
    // （domain / hooks / stores / utils）不知道界面的存在；共用件不知道
    // 页面与窗口的存在；页面与窗口互不引用、窗口之间互不引用。
    const layerOf: Record<string, number> = { domain: 0, hooks: 1, stores: 1, utils: 1, components: 2, pages: 3, windows: 3 };
    // 资源层：类型、文案、样式，任何层都可引用。
    const resources = new Set(["types", "i18n", "styles"]);

    // 页面之间的已知耦合——存量，显式豁免并写明理由；新增耦合必须先过评审。
    const pageExemptions: Array<{ from: string; to: string; reason: string }> = [
      {
        from: "pages/ClipboardPage",
        to: "pages/ResourcePage/detail",
        reason: "剪切板页复用资源页的详情页",
      },
      {
        from: "pages/PhrasePage",
        to: "pages/ResourcePage/detail",
        reason: "快捷输入页复用资源页的详情页",
      },
      {
        from: "pages/CanvasPage",
        to: "pages/ResourcePage/projectView",
        reason: "工程画布建在自由画布基座上：画布的工程节点定义引用工程画布的类型、图纸与文件选择器",
      },
      {
        from: "pages/ResourcePage/projectView/canvas",
        to: "pages/CanvasPage",
        reason: "同上：工程画布的壳与引擎建在自由画布基座（FreeCanvas、dataContext、节点基座）上",
      },
    ];
    const areaOf = (file: string) => {
      const parts = file.split("/");
      return parts.length > 2 ? `${parts[0]}/${parts[1]}` : parts[0];
    };
    const offenders: string[] = [];
    for (const { from, to } of collectDependencies()) {
      if (from === to) continue;
      const [fromArea, toArea] = [areaOf(from), areaOf(to)];
      const [fromLayer, toLayer] = [fromArea.split("/")[0], toArea.split("/")[0]];
      if (resources.has(toLayer)) continue;
      if (fromLayer === "dev") {
        // 浏览器 mock 是 dev 层：只认识 domain，不得伸手进界面层。
        if (["components", "hooks", "pages", "windows", "stores"].includes(toLayer)) {
          offenders.push(`${from} -> ${to}（dev 层不得引用界面层）`);
        }
        continue;
      }
      if (toLayer === "dev") {
        // mock 只能由入口按环境注入，不得被任何业务层直接引用。
        if (from !== "main.tsx") offenders.push(`${from} -> ${to}（dev 层只能由 main.tsx 注入）`);
        continue;
      }
      if (fromLayer === "main.tsx" || fromLayer === "App.tsx") continue;
      if (fromArea === toArea) continue; // 同一个页面 / 窗口（或同一层目录）内部
      if (fromLayer === toLayer) {
        if (fromLayer === "pages") {
          const exempt = pageExemptions.some(
            ({ from: exemptFrom, to: exemptTo }) =>
              from.startsWith(`${exemptFrom}/`) && to.startsWith(`${exemptTo}/`),
          );
          if (!exempt) offenders.push(`${from} -> ${to}（页面之间不得互相引用）`);
        } else if (fromLayer === "windows") {
          offenders.push(`${from} -> ${to}（窗口之间不得互相引用）`);
        }
        continue;
      }
      if ((fromLayer === "pages" || fromLayer === "windows") && (toLayer === "pages" || toLayer === "windows")) {
        offenders.push(`${from} -> ${to}（页面与窗口不得互相引用）`);
        continue;
      }
      const [fromRank, toRank] = [layerOf[fromLayer], layerOf[toLayer]];
      if (fromRank === undefined || toRank === undefined) continue;
      if (fromRank < toRank) offenders.push(`${from} -> ${to}（${fromLayer} 不得依赖 ${toLayer}）`);
    }
    expect(
      offenders,
      "依赖只向下：domain ← hooks/stores/utils ← components ← pages、windows；反向引用请把被依赖的东西下沉",
    ).toEqual([]);
  });

  it("规则 36：页面和窗口目录以 index.tsx 为入口", () => {
    for (const layer of ["pages", "windows"]) {
      const dirs = listDir(join(frontRoot, layer)).filter((entry) => isDirectory(join(frontRoot, layer, entry)));
      expect(
        dirs.filter((dir) => !existsSync(join(frontRoot, layer, dir, "index.tsx"))),
        `${layer}/ 下的目录必须以 index.tsx 为入口`,
      ).toEqual([]);
    }
    // 页面目录以 Page 结尾，与主窗口侧栏的五个页面一一对应。
    const pages = listDir(join(frontRoot, "pages")).filter((entry) => isDirectory(join(frontRoot, "pages", entry)));
    expect(pages.filter((dir) => !dir.endsWith("Page"))).toEqual([]);
  });

  it("规则 37：src/testing/ 只放守卫——行为测试与被测文件同目录", () => {
    // 守卫是读取源码文本做断言的测试。逐个登记：新增守卫或辅助文件必须改
    // 本清单；行为测试（渲染组件、驱动交互）一律放被测文件旁边。
    const guards = [
      "architectureGuard.test.ts",
      "integrationRegression.test.ts",
      "i18n.test.ts",
      "moduleStructure.test.ts",
      "rustIoAudit.test.ts",
      "styleIsolation.test.ts",
      "windowChrome.test.ts",
    ];
    const support = ["README.md", "rustIoAudit.ts"];
    const entries = listDir(join(frontRoot, "testing"));
    expect(
      entries.filter((entry) => !guards.includes(entry) && !support.includes(entry)),
      "src/testing/ 里出现未登记文件：行为测试请放到被测文件同目录",
    ).toEqual([]);
    expect([...guards, ...support].filter((entry) => !existsSync(join(frontRoot, "testing", entry)))).toEqual([]);
  });
});
