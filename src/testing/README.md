# testing/ 跨栈契约测试

集中放置**读取源码文本做断言**的守卫测试。约定：

- 行为测试（渲染组件、驱动交互）与被测文件同目录，不放这里（守卫规则 37）；
- 任何需要跨 TS / CSS / Rust 源码断言的新守卫一律放本目录，并把文件名登记进
  规则 37 的清单（清单外的测试文件会让守卫变红）；
- 本目录测试用 `import.meta.url` 相对定位源码，移动文件时必须同步
  修正各 readSource / readStyle 的相对前缀。

| 文件 | 管什么 |
|:--|:--|
| `architectureGuard.test.ts` | 行为类规则 1–33：扩展名唯一源、领域层依赖方向、行数上限、命令面三方对齐等 |
| `moduleStructure.test.ts` | 结构规则 34–37：`src/` 顶层白名单、依赖只向下、页面与窗口目录的入口、本目录只放守卫 |
| `integrationRegression.test.ts`、`windowChrome.test.ts` | 回归锁：把关键实现细节钉在指定文件上 |
| `i18n.test.ts`、`styleIsolation.test.ts` | 文案双语齐全、样式隔离 |
| `rustIoAudit.ts`、`rustIoAudit.test.ts` | 规则 32 的审计实现（Rust 命令面文件 IO 线程归属）与它的自测 |
