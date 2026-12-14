/// <reference types="node" />

import { describe, expect, it } from "vitest";
import { existsSync, readFileSync } from "node:fs";

function readSource(path: string) {
  // Windows 检出（autocrlf）下源码为 CRLF，统一归一为 LF 再断言。
  return readFileSync(new URL(path, import.meta.url), "utf8").replace(/\r\n/g, "\n");
}

// db 模块已按业务域拆分为多个文件；守卫断言统一读拼接源。
// 切片断言的起止标记位于同一域文件内，拼接序保持「共享 → 各业务域」。
const DB_SOURCE_FILES = [
  "mod.rs",
  "apikeys.rs",
  "clipboard.rs",
  "media.rs",
  "migrate.rs",
  "phrase.rs",
  // resource.rs 已按主题拆为 db/resource/ 目录模块（装配头 + 10 个主题
  // 文件）；拼接序 = 拆分后的主题序，断言内容不变。
  "resource/mod.rs",
  "resource/sync.rs",
  "resource/settle.rs",
  "resource/records.rs",
  "resource/tree.rs",
  "resource/groups.rs",
  "resource/files.rs",
  "resource/missing.rs",
  "resource/note.rs",
  "resource/library.rs",
  "resource/text.rs",
  "schema.rs",
  "settings.rs",
] as const;
const readDbSource = () =>
  DB_SOURCE_FILES.map((file) => readSource(`../../src-tauri/src/db/${file}`)).join("\n");

// clipboard.rs 已按主题拆为 clipboard/clipboard/ 目录模块（2026-12-14）；
// 拼接序 = 拆分后的主题序（装配头 → 分类 → 暂存 → 资源化写出 → 入库 →
// 判重缓存与监听 → 前台来源 → 轮询），断言内容不变。
const CLIPBOARD_SOURCE_FILES = [
  "mod.rs",
  "classify.rs",
  "stash.rs",
  "resource_write.rs",
  "ingest.rs",
  "capture.rs",
  "foreground.rs",
  "poll.rs",
] as const;
const readClipboardSource = () =>
  CLIPBOARD_SOURCE_FILES.map((file) =>
    readSource(`../../src-tauri/src/clipboard/clipboard/${file}`),
  ).join("\n");

// shortcut 模块已按窗口域拆分并归位（platform/shortcut、windows/ 的
// radial_window 与 clipboard_create_window、platform/win_hook）；守卫断言
// 统一读拼接源。
const SHORTCUT_SOURCE_FILES = [
  "platform/shortcut.rs",
  "windows/radial_window.rs",
  "windows/clipboard_create_window.rs",
  "platform/win_hook.rs",
] as const;
const readShortcutSource = () =>
  SHORTCUT_SOURCE_FILES.map((file) => readSource(`../../src-tauri/src/${file}`)).join("\n");

describe("integration regressions", () => {
  it("does not re-show hidden windows from delayed raise paths", () => {
    const libSource = readSource("../../src-tauri/src/lib.rs");
    const delayedMainBlock = libSource.slice(
      libSource.indexOf("Duration::from_millis(250)"),
      libSource.indexOf("main window not found (delayed startup)"),
    );
    expect(delayedMainBlock).not.toContain(".show()");
    expect(delayedMainBlock).toContain("is_visible()");

    const shortcutSource = readShortcutSource();
    expect(shortcutSource).not.toContain("refresh_always_on_top_if_visible");
    expect(shortcutSource).not.toContain("Duration::from_millis(60)");
    expect(shortcutSource).toContain("raise_always_on_top(&radial);");
    // toggle 的可见性检查收口在共享助手：必须排除最小化（Win32 语义下
    // 最小化窗口仍算 visible），否则 skip_taskbar 弹窗最小化后无法再唤回。
    expect(shortcutSource).toContain("is_popup_visible_for_toggle(&window)");
    expect(shortcutSource).toContain("is_popup_visible_for_toggle(&radial)");
    expect(shortcutSource).toContain(
      "!window.is_minimized().unwrap_or(false) && window.is_visible().unwrap_or(false)",
    );
    expect(shortcutSource).toContain("window.set_always_on_top(true)");
  });

  it("does not animate the radial popup during native window mapping", () => {
    const radialStyles = readSource("../styles/radial-menu.css");

    expect(radialStyles).toContain(".radial-menu-overlay.radial-menu-hidden");
    expect(radialStyles).not.toContain("radial-menu-hidden .radial-menu-popup");
    expect(radialStyles).not.toContain("animation: radialMenuIn");
    expect(radialStyles).not.toContain("@keyframes radialMenuIn");
  });

  it("keeps a visible radial menu above the clipboard create dialog", () => {
    const shortcutSource = readShortcutSource();
    const libSource = readSource("../../src-tauri/src/lib.rs");
    const createBlock = shortcutSource.slice(
      shortcutSource.indexOf("pub fn show_clipboard_create"),
      shortcutSource.indexOf("#[tauri::command]", shortcutSource.indexOf("pub fn show_clipboard_create")),
    );

    expect(shortcutSource).toContain("pub(crate) fn has_visible_popup_window(app: &AppHandle)");
    expect(shortcutSource).toContain("pub(crate) fn raise_visible_popup_windows(app: &AppHandle)");
    // 层级约定：弹窗激活顺序必须"先编辑窗口、后径向菜单"，保证径向菜单在最上。
    const popupRaiseBlock = shortcutSource.slice(
      shortcutSource.indexOf("pub(crate) fn raise_visible_popup_windows"),
      shortcutSource.indexOf("pub fn show_radial_menu"),
    );
    expect(popupRaiseBlock.indexOf("raise_always_on_top(&create)")).toBeLessThan(
      popupRaiseBlock.indexOf("raise_always_on_top(&radial)"),
    );
    // Linux 常驻模型下径向窗口 is_visible 恒为 true，抬升前必须查显示
    // 状态标志（否则会把停泊在屏幕外的窗口抬升并抢焦点）；标志读写统一
    // 走 radial_window 的收敛入口（A3）。
    expect(shortcutSource).toContain("let radial_shown = radial_menu_shown();");
    expect(createBlock).toContain("raise_visible_popup_windows(app);");
    expect(libSource).toContain("shortcut::has_visible_popup_window(app)");
    expect(libSource).toContain("shortcut::raise_visible_popup_windows(&app_handle)");
  });

  it("uses the shared main-window show path for Linux IPC", () => {
    const ipcSource = readSource("../../src-tauri/src/platform/ipc.rs");

    expect(ipcSource).toContain('crate::show_main_window(app, "ipc", false);');
    expect(ipcSource).not.toContain("static SHOWING");
    expect(ipcSource).not.toContain("set_always_on_top(true)");
  });

  it("routes radial clipboard/resource search through the backend content match", () => {
    // 文件承载文本资源的正文只有后端能读（本地预览字段对它不可见），
    // 剪藏/资源 tab 的搜索词必须透传 list_clipboard_records 的 search
    // 参数（与主窗口资源页同链路），且本地不再二次过滤——否则退回
    // 「只搜标题/预览」并误删仅文件正文命中的条目。快捷输入短语全量
    // 在本地，保持 filterItemsByQuery 本地过滤。
    const indexSource = readSource("../windows/RadialMenu/index.tsx");
    const itemsSource = readSource("../windows/RadialMenu/radialItems.ts");
    const searchSessionSource = readSource("../windows/RadialMenu/useRadialBackendSearch.ts");

    // 防抖透传链（收口于 useRadialBackendSearch）：剪藏/资源 tab 经
    // setSearch + loadRecords 走后端。
    expect(searchSessionSource).toContain("store.setSearch(query)");
    expect(searchSessionSource).toContain('store.loadRecords(false, "resources", resourceGroupRef.current)');
    expect(searchSessionSource).toContain('store.loadRecords(false, "all")');
    expect(searchSessionSource).toContain("}, 300);");
    // Enter 粘贴首条命中必须带「结果已跟上」守卫：过滤异步化后，防抖
    // 窗口内/查询在途时 items 还是上一轮列表，直接粘贴会贴错内容。
    expect(searchSessionSource).toContain("store.search !== query || store.loading");
    // 呼出/收起清后端过滤词，下次呼出恢复全量。
    expect(indexSource).toContain('useClipboardStore.getState().setSearch("")');
    // 本地过滤范围收口：剪藏/资源归空、短语保留。
    expect(itemsSource).toContain("export function radialLocalSearchQuery");
    expect(indexSource).toContain("radialLocalSearchQuery(activeTab, searchQuery)");
  });

  it("uses the shared resource-card skeleton for clipboard, phrase and resource cards", () => {
    // 卡片化定案（2026-11-14）：剪切板/快捷输入两页对齐资源库卡片形态，
    // 三页共用同一卡片骨架类（resource-card 族沉到 components.css）与
    // 同一预览分支组件 CardVisual；旧的通知行皮肤与卡内展开体系退役。
    const clipboardSource = readSource("../pages/ClipboardPage/ClipboardCard.tsx");
    const phraseSource = readSource("../pages/PhrasePage/PhraseList.tsx");
    const resourceSource = readSource("../pages/ResourcePage/fileView/ResourceCard.tsx");
    const sharedStyles = readSource("../styles/components/cards.css");

    expect(clipboardSource).toContain("resource-card clipboard-card");
    expect(phraseSource).toContain("resource-card phrase-card");
    expect(resourceSource).toContain("resource-card");
    expect(clipboardSource).toContain("<CardVisual");
    expect(phraseSource).toContain("<CardVisual");
    expect(resourceSource).toContain("<CardVisual");
    expect(sharedStyles).toContain(".resource-card {");
    expect(sharedStyles).toContain(".resource-columns {");
    // 网格几何唯一实现：三页共用 hooks/useCardColumns + utils/cardGrid。
    for (const page of [
      "../pages/ClipboardPage/index.tsx",
      "../pages/PhrasePage/index.tsx",
      "../pages/ResourcePage/index.tsx",
    ]) {
      expect(readSource(page), `${page} 必须消费共享 useCardColumns`).toContain("useCardColumns(");
    }
    expect(readSource("../utils/cardGrid.ts")).toContain("export function computeResourceColumnCount");
    // 点击 = 查看内容（粘贴走查看弹窗操作行与 ⋯菜单），卡片根不再有
    // 展开态「收起落回粘贴」的二段语义。
    expect(clipboardSource).toContain("onOpenView(view)");
    expect(phraseSource).toContain("onOpenView(phrase)");
    expect(clipboardSource).not.toContain("handleToggleExpanded");
    expect(phraseSource).not.toContain("setTextExpanded");
  });

  it("sizes the quick input editor dialog relative to the main window", () => {
    const dialogSource = readSource("../pages/PhrasePage/PhraseDialog.tsx");
    const componentsStyles = readSource("../styles/components/dialog.css");

    expect(dialogSource).toContain('className="dialog-content large phrase-dialog-content"');
    expect(componentsStyles).toContain(".dialog-content.large.phrase-dialog-content");
    expect(componentsStyles).toContain("width: clamp(360px, 72vw, 720px);");
    expect(componentsStyles).toContain("max-width: calc(100vw - 32px);");
    expect(componentsStyles).toContain("max-height: calc(100vh - 32px);");
  });

  it("keeps migrated clipboard schema compatible with current record fields", () => {
    const dbSource = readDbSource();
    // 迁移路径必须经由 migrate_storage_data → ensure_schema：迁移库与
    // 主库共用同一 schema 源（含全部列与索引），禁止再出现各自的
    // CREATE TABLE 副本——曾经的副本缺 4 列，迁移后列表命令直接报错。
    const migrateBlock = dbSource.slice(
      dbSource.indexOf("fn migrate_storage"),
      dbSource.indexOf("fn migrate_storage_data"),
    );
    expect(migrateBlock).toContain("migrate_storage_data(");

    const ensureBlock = dbSource.slice(
      dbSource.indexOf("fn ensure_schema"),
      dbSource.indexOf("fn ensure_clipboard_fts"),
    );
    expect(ensureBlock).toContain("sort_order REAL");
    expect(ensureBlock).toContain("group_name TEXT DEFAULT ''");
    expect(ensureBlock).toContain("idx_clipboard_sort_order");
  });

  it("classifies manually saved content through the shared stash path", () => {
    const clipboardSource = readClipboardSource();
    // 切到 save_stash_record_inner（wrapper 与相邻命令属性贴着，切
    // wrapper 会被下一个 #[tauri::command] 截断取不到分流逻辑）。
    const saveStart = clipboardSource.indexOf("pub(crate) fn save_stash_record_inner");
    const saveBlock = clipboardSource.slice(
      saveStart,
      clipboardSource.indexOf("#[tauri::command]", saveStart),
    );

    expect(saveBlock).toContain("classify_text_record(&content)");
    expect(saveBlock).toContain('"type": record_type');
  });

  it("keeps standalone clipboard create language in sync", () => {
    const componentSource = readSource("../windows/ClipboardCreateDialog/index.tsx");

    expect(componentSource).toContain('get_setting", { key: "language"');
    expect(componentSource).toContain("i18n.changeLanguage");
  });

  it("preserves the create-window draft on bare wake, resets on contextual wake", () => {
    const componentSource = readSource("../windows/ClipboardCreateDialog/index.tsx");

    // clipboard-create-show 监听必须按上下文分流：裸唤起（storage_mode
    // 为空的快捷键/最小化还原）保留草稿续写，只有带上下文的唤起才清空。
    expect(componentSource).toContain("if (e.payload.storage_mode != null)");
    // 保留路径按镜像 ref 读当前保存位置刷新列表（mount 期闭包防过期）。
    expect(componentSource).toContain("storageModeRef.current");
    expect(componentSource).toContain("loadStashRecords(storageModeRef.current)");
    // 清空路径依旧重置草稿与编辑态。
    expect(componentSource).toContain("resetDraft();\n        setEditingId(null);");
  });

  it("supports resource groups through library subfolders", () => {
    const dbSource = readDbSource();
    const clipboardSource = readClipboardSource();
    const pageSource = readSource("../pages/ResourcePage/index.tsx");
    // 分组加载与库同步随收口在 useResourceGroupSync。
    const groupSyncSource = readSource("../pages/ResourcePage/fileView/useResourceGroupSync.ts");
    const groupChipsSource = readSource("../pages/ResourcePage/fileView/ResourceGroupChips.tsx");
    const componentSource = readSource("../windows/ClipboardCreateDialog/index.tsx");

    expect(dbSource).toContain("DROP TABLE IF EXISTS resource_groups");
    // 列表 / 重命名 / 删除分组都做目录 IO（遍历、改名、搬移），命令壳是
    // async + blocking_io 卸载（守卫规则 32）；新建分组只写库，仍是同步命令。
    expect(dbSource).toContain("pub async fn list_resource_groups");
    expect(dbSource).toContain("pub fn create_resource_group");
    expect(dbSource).toContain("pub async fn update_resource_group");
    expect(dbSource).toContain("pub async fn delete_resource_group");
    expect(dbSource).toContain("pub fn open_resource_group");
    expect(dbSource).toContain("resource_group_for_path");
    expect(dbSource).toContain("normalize_resource_group_name");
    expect(dbSource).toContain("WHERE group_name IN ('stash', '暂存', '默认', '临时')");
    expect(clipboardSource).toContain("target_group_name");
    expect(clipboardSource).toContain("resource_group_path");
    expect(clipboardSource).toContain("render_resource_markdown");
    expect(clipboardSource).toContain('emit("resource-groups-changed"');
    expect(dbSource).toContain('emit("resource-groups-changed"');
    expect(pageSource).not.toContain("ResourceMode");
    expect(pageSource).not.toContain("handleSwitchMode");
    expect(pageSource).not.toContain("isTempRecord");
    expect(pageSource).not.toContain("resource-mode-tab");
    expect(pageSource).toContain('storageMode: "resource"');
    expect(groupSyncSource).toContain("list_resource_groups");
    // 分组栏（含拖拽排序与子分组菜单）内聚在 ResourceGroupChips 中。
    expect(pageSource).toContain("<ResourceGroupChips");
    expect(groupChipsSource).toContain("resource-group-section");
    expect(groupChipsSource).toContain("resource-group-scroll");
    expect(groupChipsSource).toContain("horizontalListSortingStrategy");
    expect(groupSyncSource).toContain('listen("resource-groups-changed"');
    expect(pageSource).toContain("resourceGroup");
    expect(pageSource).not.toContain("useResourceGroupStore");
    expect(pageSource).not.toContain("<GroupChips");
    expect(componentSource).toContain('category: isResource ? "resources" : "all"');
    // 「已有内容」列表按保存目标分组过滤（选中分组含子级；未分组=不传
    // resourceGroup=全库——2026-11-29 用户决策反转旧的「列表恒全库」口径），
    // 搜索由后端执行；可编辑判定收口 domain（文件承载文本必须纳入）。
    expect(componentSource).toContain("search: search.trim()");
    expect(componentSource).toContain("{ resourceGroup: activeGroup } : {}");
    expect(componentSource).toContain("loadStashRecords(storageModeRef.current, false, recordSearchRef.current, path)");
    expect(componentSource).toContain("stashRecordEditable(record)");
    expect(componentSource).toContain("groupName: resourceGroupName");
    expect(componentSource).not.toContain("clipboard-create-storage-toggle");
    expect(componentSource).not.toContain("clipboard-create-resource-group-section");
    // 编辑回填的名称继承必须经 resetDraft 末参同批写入——单独
    // setResourceName 会被 resetDraft 内部清空洗掉（历史缺陷）；
    // 视频占位（第 3 参）独立于文件（第 4 参）。正文经
    // resolveStashEditSource 还源（.md 引用格式反解回 token，直接按
    // token 拆会把图片/视频附件误归文件类、保存时重复编码）。
    expect(componentSource).toContain("resolveStashEditSource(fullContent, attachmentPaths, backingPath ?? undefined)");
    expect(componentSource).toContain("resetDraft(editSource.content, imageData, videoData, fileData, inheritedName)");
    expect(componentSource).toContain("stashRecords");
  });

  it("propagates external library changes and usage updates to the frontend", () => {
    const watchSource = readSource("../../src-tauri/src/db/resource_watch.rs");
    const dbSource = readDbSource();
    const clipboardPageSource = readSource("../pages/ClipboardPage/index.tsx");
    const pageSource = readSource("../pages/ResourcePage/index.tsx");
    // 分组同步（事件监听/对账轮询/恢复显示重载）随收口在 useResourceGroupSync。
    const groupSyncSource = readSource("../pages/ResourcePage/fileView/useResourceGroupSync.ts");

    // 目录监听必须把删除/内容修改也转发进防抖汇聚（不只是新建/改名），
    // 否则文件管理器里删除内容后界面永远不会刷新（修复前的根因）。
    // 删除到回收站在 Windows/inotify 上都是 rename 移出（Modify(Name)），
    // 不能按事件类型分流方向：路径只做触碰收集，到达/消失由
    // settle_external_resource_changes 按磁盘现状 stat 裁决后统一结算
    // （重定向/清退/补建）。
    expect(watchSource).toContain("WatchSignal::Touched");
    expect(watchSource).toContain("WatchSignal::Changed");
    expect(watchSource).toContain("EventKind::Remove(_)");
    expect(watchSource).toContain("EventKind::Modify(ModifyKind::Name(_))");
    expect(watchSource).toContain("EventKind::Modify(_)");
    expect(watchSource).toContain("EventKind::Access(_)");
    expect(watchSource).toContain("db::settle_external_resource_changes");
    expect(dbSource).toContain("pub fn settle_external_resource_changes");

    // 使用（粘贴/整组粘贴/拖出）写入使用时间后必须发事件，主窗口与径向
    // 菜单才能实时刷新徽标与「最近使用」排序；无实际变更不发。
    const touchStart = dbSource.indexOf("pub(crate) fn touch_clipboard_usage_internal");
    expect(touchStart, "锚点 touch_clipboard_usage_internal 应存在").toBeGreaterThan(-1);
    const touchBlock = dbSource.slice(touchStart, dbSource.indexOf("pub(crate) fn", touchStart + 10));
    expect(touchBlock).toContain("emit_usage_updated(app,");
    const groupTouchStart = dbSource.indexOf("pub(crate) fn touch_resource_group_usage_internal");
    expect(groupTouchStart, "锚点 touch_resource_group_usage_internal 应存在").toBeGreaterThan(-1);
    // 结束锚点必须与起点同域文件（拆分前 resource.rs 里紧随的函数；现起点
    // touch_resource_group_usage_internal 是 resource/records.rs 的末项，
    // 止于拼接序里下一文件 resource/tree.rs 的头注释，切片恰好等于触达
    // 函数本体。历史教训：曾拿 clipboard.rs 的 touch_clipboard_usage 当
    // 终点，拼接序里 clipboard.rs 在前，indexOf 恒为 -1，slice(start, -1)
    // 把其后三个文件全圈了进来，断言空转——本文件顶部「起止标记位于
    // 同一域文件内」的不变式）。
    const groupTouchBlock = dbSource.slice(
      groupTouchStart,
      dbSource.indexOf("// 资源库域 · 分组树与顺序", groupTouchStart),
    );
    expect(groupTouchBlock).toContain("emit_usage_updated(app,");

    // 主窗口从隐藏恢复显示时兜底重载当前视图：WebKitGTK 上 hide/show
    // 不触发 visibilitychange（实测），重载必须挂后端 main-window-shown
    // 广播；后端在 show_main_window（全部显示路径的汇聚点）发射该事件。
    expect(clipboardPageSource).toContain("useRefreshOnShow");
    expect(groupSyncSource).toContain("useRefreshOnShow");
    const hookSource = readSource("../hooks/useRefreshOnShow.ts");
    expect(hookSource).toContain('listen("main-window-shown"');
    const libSource = readSource("../../src-tauri/src/lib.rs");
    expect(libSource).toContain('emit("main-window-shown"');

    // 兜底自愈：resource-groups-changed 是单次事件，被 WebView 丢弃时
    // 列表停留旧数据且无重试。资源页挂载期间必须定时拉取库修订号对账
    // （事件为主路径，轮询只补漏）；后端在监听冲刷与启动对账时自增。
    expect(groupSyncSource).toContain("get_resource_library_revision");
    expect(dbSource).toContain("fn get_resource_library_revision");
    expect(dbSource).toContain("bump_resource_library_revision");
    expect(watchSource).toContain("bump_resource_library_revision");

    // 两页视图状态必须按页隔离：剪切板页与资源页曾共用 clipboardStore
    // 的 records/category，而两页永久保挂载，任何一方后台发起的加载都会
    // 经「加载代数最后者赢」覆盖对方正在显示的列表（切区/恢复显示后恒
    // 空白的根因）。资源页及其详情页必须使用独立 useResourceStore，
    // 不得回退到共享的 clipboardStore。
    expect(pageSource).toContain("useResourceStore");
    expect(pageSource).not.toContain("useClipboardStore");
    const detailSource = readSource("../pages/ResourcePage/detail/ResourceDetailPage.tsx");
    expect(detailSource).toContain("useResourceStore");

    // 三个常挂页面的窗口恢复显示刷新必须齐全：短语页虽独占 phraseStore，
    // 但隐藏期间的增删改只能靠事件感知，事件丢失时同样需要兜底重载。
    const phrasePageSource = readSource("../pages/PhrasePage/index.tsx");
    expect(phrasePageSource).toContain("useRefreshOnShow");

    // 径向菜单弹出/展开/收起动效：窗口几何恒定（防 X11 闪烁）的前提
    // 下，动效全部在 web 层完成——弹出入场、预览滑入、收起滑出三段
    // 缺一不可，防止动效被静默删除后菜单变回"生硬瞬现"。
    const radialCssSource = readSource("../styles/radial-menu.css");
    expect(radialCssSource).toContain("radial-preview-in");
    expect(radialCssSource).toContain("radial-preview-out");
    expect(radialCssSource).toContain("preview-closing");
    expect(radialCssSource).toContain("radial-main-in");
    const radialMenuSource = readSource("../windows/RadialMenu/index.tsx");
    expect(radialMenuSource).toContain("previewClosing");
    expect(radialMenuSource).toContain("collapsePreview(false)");

    // 快捷键二次按键收起：X11 grab 抢焦点触发 blur 自隐藏会与后端
    // 快捷键处理竞态（自隐藏抢先 → 后端误判未显示 → 重新弹出），
    // 自隐藏必须延迟一拍并在收到后端 hide/show 事件或焦点回归时取消。
    expect(radialMenuSource).toContain("blurHideTimerRef");
    expect(radialMenuSource).toContain("cancelPendingBlurHide");

    // 弹出/回收的可见动效全部由 web 层承担：窗管对"面板+条带"大矩形
    // 的 map/unmap 动画中心落在隐形条带里（逐帧实测：可见内容朝条带
    // 方向飞入/收回），且对映射窗口的移屏外请求会钳制回工作区（实测
    // (-20000,-20000) 被落成 (0,-32)，肉眼可见"另一个菜单"闪现左上角）。
    // 因此 Linux 侧窗口常驻映射，显示/隐藏只切换 web 内容可见性 +
    // 输入区域 + 焦点归还（park），几何从不改变。焦点判定/归还有两个
    // 实测陷阱：WebKitGTK 焦点悬在 input-only 子窗口（按顶层 xid 比较
    // 永不匹配）、_NET_ACTIVE_WINDOW 对非托管子窗口静默失效（prev 必须
    // 上溯到托管顶层）。
    expect(radialCssSource).toContain("radial-menu-closing");
    expect(radialCssSource).toContain("radial-main-out");
    expect(radialCssSource).toContain(".radial-menu-hidden .radial-menu-main");
    const radialMenuGtk = readShortcutSource();
    expect(radialMenuGtk).toContain("fn park_radial_window");
    expect(radialMenuGtk).toContain("RADIAL_MENU_SHOWN");
    expect(radialMenuGtk).toContain("x11_focus_toplevel_xid");
    expect(radialMenuGtk).toContain("x11_activate_window");
    expect(radialMenuGtk).toContain("is_active()");
    // 前端不得直接 unmap 径向窗口：一律走后端 hide_radial_menu 停泊。
    expect(radialMenuSource).toContain('invoke("hide_radial_menu")');
    expect(radialMenuSource).not.toContain("getCurrentWindow().hide()");
    // 启动即映射并清空输入区域（常驻模型的前置条件）。
    const libRsSource = readSource("../../src-tauri/src/lib.rs");
    expect(libRsSource).toContain("clear_radial_input");
    expect(libRsSource).toContain("shortcut::hide_radial_menu");
  });

  it("passes clipboard search into cards for highlighting", () => {
    const pageSource = readSource("../pages/ClipboardPage/index.tsx");

    expect(pageSource).toContain("search={search}");
  });

  it("keeps clipboard deletion on the shared cleanup path", () => {
    const dbSource = readDbSource();
    const deleteBlock = dbSource.slice(
      dbSource.indexOf("fn delete_clipboard_records_internal"),
      dbSource.indexOf("pub fn list_phrase_groups"),
    );

    expect(deleteBlock).toContain("DELETE FROM api_key_labels");
    expect(deleteBlock).toContain("SELECT COUNT(*) > 0 FROM clipboard_records");
    expect(deleteBlock).toContain("remove_file");
  });

  it("uses shared batch selection controls on both list pages", () => {
    const clipboardPage = readSource("../pages/ClipboardPage/index.tsx");
    const phrasePage = readSource("../pages/PhrasePage/index.tsx");
    const batchBar = readSource("../components/BatchSelectionBar.tsx");
    const libSource = readSource("../../src-tauri/src/lib.rs");

    expect(clipboardPage).toContain("<BatchSelectionBar");
    expect(phrasePage).toContain("<BatchSelectionBar");
    expect(clipboardPage).toContain("loadAllRecords");
    expect(clipboardPage).toContain("selectIds(allVisibleRecordIds)");
    // 类别过滤收进 domain（recordMatchesCategory），内联 clipboardRecords 副本不再存在。
    expect(clipboardPage).toContain("records.filter((r) => recordMatchesCategory(r, category))");
    expect(clipboardPage).toContain(".filter((record) => !isResourceRecord(record))");
    expect(clipboardPage).not.toContain('if (category === "temp") return []');
    expect(clipboardPage).toContain('"clipboard.confirmDeleteSelected"');
    expect(clipboardPage).not.toContain("resourcesOnly");
    expect(clipboardPage).toContain("setDeletingSelected(true)");
    expect(clipboardPage).toContain("busy={selectingAll || deletingSelected}");
    expect(clipboardPage).toContain('busyLabel={deletingSelected ? t("common.deleting") : t("common.loading")}');
    expect(batchBar).toContain("batch-selection-spinner");
    expect(batchBar).toContain("disabled={selectedCount === 0 || busy}");
    expect(libSource).toContain("db::delete_clipboard_records");
    expect(libSource).toContain("db::delete_phrases");
  });

  it("keeps the resource library independent from clipboard history", () => {
    const appSource = readSource("../App.tsx");
    const clipboardPage = readSource("../pages/ClipboardPage/index.tsx");
    const radialMenu = readSource("../windows/RadialMenu/index.tsx");
    const resourcePage = readSource("../pages/ResourcePage/index.tsx");
    // 卡片网格已随列表区拆到 ResourceListView（4a）。
    const resourceListView = readSource("../pages/ResourcePage/fileView/ResourceListView.tsx");

    expect(appSource).toContain('titleKey: "tabs.resources"');
    expect(appSource).toContain('{ panelType: "resources" }');
    expect(clipboardPage).not.toContain('{ key: "stash", label: t("clipboard.stash") }');
    expect(clipboardPage).not.toContain("resourcesOnly");
    expect(clipboardPage).not.toContain("useResourceGroupStore");
    expect(resourcePage).toContain("resource-library-page");
    expect(resourcePage).not.toContain("resource-mode-tab");
    expect(resourceListView).toContain("<ResourceCard");
    expect(resourcePage).not.toContain("ResourceQuickPreview");
    expect(resourcePage).toContain("<ResourceDetailPage");
    expect(resourcePage).toContain('loadRecords(false, "resources", resourceGroup)');
    expect(resourcePage).toContain('loadRecords(false, "resources", null)');
    const confirmDialogIndex = resourcePage.lastIndexOf("{confirmDialog}");
    expect(confirmDialogIndex).toBeGreaterThan(
      resourcePage.indexOf("{resourceGroupManageOpen &&"),
    );
    expect(confirmDialogIndex).toBeGreaterThan(
      resourcePage.indexOf("{resourceGroupDialog &&"),
    );
    expect(radialMenu).toContain("RADIAL_TAB_KEYS");
    // 快捷输入为默认 tab：「最近」tab 已移除，无记忆（首次使用）时
    // 打开菜单落在快捷输入「全部」（跨分组、按最近使用排序）。
    expect(radialMenu).toContain('useState<TabKey>("phrases")');
    expect(radialMenu).toContain("useState<string | null>(ALL_PHRASES_GROUP_ID)");
    // tab 用图标表达，名称经 aria-label / title 提示。
    expect(radialMenu).toContain("NAV_TAB_ICONS[tab]");
    expect(radialMenu).toContain('aria-label={t(`tabs.${tab}`)}');
    // 「记住上次模式」：手动切换即持久化，打开菜单恢复；用户先一步
    // 手动切换时，异步返回的记忆 tab 不得覆盖用户选择。
    // 切换与记忆实现随拆分收口在 useRadialTabs。
    const radialTabs = readSource("../windows/RadialMenu/useRadialTabs.ts");
    expect(radialTabs).toContain('key: RADIAL_LAST_TAB_SETTING');
    expect(radialTabs).toContain("restoreLastTab");
    expect(radialTabs).toContain("if (tabTouchedRef.current) return;");
    // 快捷输入 tab 激活即回到「全部」并重载（聚合查询 list_all_phrases）。
    // 条目映射随拆分收口在 radialItems.ts。
    expect(readSource("../windows/RadialMenu/radialItems.ts")).toContain("buildAllPhraseItems");
    expect(radialTabs).toContain("loadPhrases(ALL_PHRASES_GROUP_ID)");
    // 资源 tab 依据记忆的分组位置加载（跨重启持久化），不再强制重置为"全部"。
    expect(radialTabs).toContain('useClipboardStore.getState().loadRecords(false, "resources", remembered)');
    expect(radialMenu).not.toContain('loadRecords(false, "resources", null)');
    expect(radialTabs).toContain('invoke("set_setting", {');
    expect(radialTabs).toContain('key: "radial_resource_group"');
    // 恢复期间用户已手动切换过分组时，记忆值不得覆盖用户选择。
    // touched 标记复位在 show 事件编排（index 大 effect）；拒绝覆盖判定在 useRadialTabs。
    expect(radialMenu).toContain("resourceGroupTouchedRef.current = false");
    expect(radialTabs).toContain("if (resourceGroupTouchedRef.current) return;");
    expect(radialTabs).toContain('useClipboardStore.getState().setCategory("resources")');
    // 类别过滤已收进 domain/records（recordMatchesCategory 含收藏语义，
    // 与主窗口共用；内联的 resources 分支不再存在——架构守卫规则 16）。
    // recordMatchesCategory 消费随映射拆分收口在 radialItems.ts（守卫规则 16）。
    expect(readSource("../windows/RadialMenu/radialItems.ts")).toContain("recordMatchesCategory(r, clipboardCategory)");
    // 类别 chips 键序映射同在 radialItems.buildCategoryOptions，index 只保留调用。
    expect(readSource("../windows/RadialMenu/radialItems.ts")).toContain("RECORD_CATEGORY_KEYS.map");
    expect(radialMenu).toContain("buildCategoryOptions(");
    // isResourceRecord 过滤与 isContentPreviewAvailable 判定随映射收口在 radialItems.ts。
    expect(readSource("../windows/RadialMenu/radialItems.ts")).toContain(".filter((r) => isResourceRecord(r))");
    expect(readSource("../windows/RadialMenu/radialItems.ts")).toContain("isContentPreviewAvailable");
    expect(radialMenu).not.toContain("previewAvailable: true");
  });

  it("keeps resource detail flow and batch selection aligned with current records", () => {
    const pageSource = readSource("../pages/ResourcePage/index.tsx");
    // 批量选择（全量加载选中的请求序号竞态防护）随收口在 useResourceBatchSelection。
    const batchSelectionSource = readSource("../pages/ResourcePage/fileView/useResourceBatchSelection.ts");
    const cardSource = readSource("../pages/ResourcePage/fileView/ResourceCard.tsx");
    const detailPageSource = readSource("../pages/ResourcePage/detail/ResourceDetailPage.tsx");
    const config = JSON.parse(readSource("../../src-tauri/tauri.conf.json")) as {
      build: { beforeBundleCommand: string };
      app: { security: { csp: string; assetProtocol: { enable: boolean } } };
      bundle: { targets: string[]; resources: Record<string, string> };
    };
    // 详情页正文取材分派随收口在 useDetailContentSource。
    const detailMediaSource = readSource("../pages/ResourcePage/detail/useDetailContentSource.ts");
    const noteRenameSource = readSource("../pages/ResourcePage/detail/useResourceDetailNoteRename.ts");
    const infoPanelSource = readSource("../pages/ResourcePage/detail/DetailInfoPanel.tsx");
    const detailLoaderBlock = detailMediaSource.slice(
      detailMediaSource.indexOf("useEffect(() =>"),
      detailMediaSource.indexOf("const fullTextContent"),
    );

    expect(batchSelectionSource).toContain("const selectAllRequestRef = useRef(0);");
    expect(batchSelectionSource).toContain("if (selectingAll) return;");
    expect(batchSelectionSource).toContain("request !== selectAllRequestRef.current");
    expect(pageSource).toContain("cancelResourceSelection();");
    expect(pageSource).toContain("busy={selectingAll || deletingSelected}");
    expect(pageSource).toContain("{confirmDialog}");
    expect(cardSource).toContain("onOpenDetail");
    expect(cardSource).not.toContain("onTogglePreview");
    expect(detailLoaderBlock).toContain('|| kind === "image"');
    // 原图预览已随正文舞台拆到 DetailStage（4c）。
    const detailStageSource = readSource("../pages/ResourcePage/detail/DetailStage.tsx");
    expect(detailStageSource).toContain("<ResourceImage");
    expect(detailPageSource).toContain("getResourcePath");
    // 播放器实现自 ResourceMedia.tsx 拆至 ResourceMediaPlayer.tsx（媒体胶囊
    // 灯箱互引断链），契约断言随迁。
    const mediaSource = readSource("../components/ResourceMediaPlayer.tsx");
    expect(mediaSource).toContain('openResourceFile(path)');
    expect(mediaSource).toContain('errorName !== "AbortError"');
    expect(mediaSource).toContain("if (failed || mediaFailed)");
    expect(mediaSource).toContain("onLoadedMetadata");
    expect(mediaSource).toContain("onCanPlay");
    expect(mediaSource).toContain("onPlay");
    expect(mediaSource).toContain("onError");
    expect(mediaSource).toContain("event.currentTarget !== mediaRef.current");
    expect(mediaSource).toContain("onMediaMetadata");
    // 原图尺寸上报（onMetadata）留在 ResourceMedia.tsx 的 ResourceImageOriginal。
    expect(readSource("../components/ResourceMedia.tsx")).toContain("onMetadata");
    // 媒体 URL 解析收口在 hooks/useResourceMediaSrc（内部经 domain/mediaUrl）。
    expect(mediaSource).toContain("useResourceMediaSrc");
    // 媒体 URL 必须携带文件版本（mediaVersion）：地址只由路径决定时，
    // 覆盖保存的文件会命中 WebView 旧缓存，预览停留在旧图。
    expect(detailMediaSource).toContain("resolveResourceMediaUrl(resourcePath, mediaVersion)");
    // 备注保存随备注子系统收口在 useResourceDetailNoteRename。
    expect(noteRenameSource).toContain("set_resource_note");
    // 备注输入框随信息侧栏收口在 DetailInfoPanel。
    expect(infoPanelSource).toContain("resource-note-input");
    expect(detailPageSource).toContain("metaResolution");
    // 列数计算收口共享 hook（三页同几何），页面不再自带 ResizeObserver 副本。
    expect(pageSource).toContain("useCardColumns(");
    expect(readSource("../hooks/useCardColumns.ts")).toContain("computeResourceColumnCount");
    // 管理分组对话框的拖拽虚影必须 portal 到 body：对话框的
    // backdrop-filter/transform 会把 fixed 虚影的包含块劫持到对话框上。
    // （虚影 JSX 随管理分组子系统收口在 ResourceGroupDialogs。）
    expect(readSource("../pages/ResourcePage/fileView/ResourceGroupDialogs.tsx")).toContain(
      "activeGroupRow && createPortal(",
    );
    // 「回到顶部」统一走共享模块（剪贴板/快捷输入/资源/径向菜单共用）。
    expect(pageSource).toContain("useBackToTop");
    expect(readSource("../hooks/useBackToTop.ts")).toContain("export function useBackToTop");
    // 分组栏滚轮横滚收敛到共享 hook（剪切板/快捷输入/资源/径向菜单共用），
    // 行为由 useHorizontalWheelScroll.test.ts 真实验证。
    const groupChipsSource = readSource("../pages/ResourcePage/fileView/ResourceGroupChips.tsx");
    expect(groupChipsSource).toContain("useHorizontalWheelScroll");
    expect(readSource("../hooks/useHorizontalWheelScroll.ts")).toContain(
      "export function useHorizontalWheelScroll",
    );
    const libSource = readSource("../../src-tauri/src/lib.rs");
    const mediaServerSource = readSource("../../src-tauri/src/media/media_server.rs");
    const dbSource = readDbSource();
    expect(libSource).toContain("media_server::spawn");
    expect(mediaServerSource).toContain("Accept-Ranges: bytes");
    expect(mediaServerSource).toContain("get_media_server_origin");
    expect(dbSource).toContain("ADD COLUMN resource_note TEXT DEFAULT ''");
    expect(dbSource).toContain("fn set_resource_note");
    // resource-media-* 预览样式已随跨窗口共享迁移到 components/：基座高度
    // 在 shared.css（跨窗口媒体预览段），详情舞台变体在 media.css（播放条段）。
    expect(readSource("../styles/components/shared.css")).toContain("height: 40px");
    expect(readSource("../styles/components/media.css")).toContain(
      ".resource-detail-stage-audio .resource-media-player",
    );
    // CSP 收紧（E7）：不再放行任意 https 外联；asset 协议已停用，
    // 媒体一律经本机 media server（127.0.0.1）或 data/blob URL 加载。
    expect(config.app.security.csp).not.toContain("https:");
    expect(config.app.security.csp).toContain("media-src 'self' data: blob: http://127.0.0.1:*");
    expect(config.app.security.assetProtocol.enable).toBe(false);
    // ctl 控制器已重写为 Rust（src-tauri/src/bin/mofang-ctl.rs），随 Linux
    // 安装包分发改走 externalBin——tauri-build 构建脚本在一切 Linux cargo
    // 命令校验路径存在（gate 经 pnpm bundle:ctl 先落占位再编译），bundler
    // 不编译 externalBin（打包前经 `pnpm bundle:ctl` 落位真实产物到
    // src-tauri/binaries/，scripts/build-mofang-ctl.mjs，不进 git）；
    // Linux 专属打包配置拆到 tauri.linux.conf.json。ffmpeg 资源目录随包
    // 分发不变（视频首帧/尾帧节点 2026-11-01，二进制本体不入库、缺失时
    // 退回 PATH）。
    //
    // 浏览器扩展目录同走随包资源（2026-12-13）：插件产物由
    // scripts/build-extension.mjs 镜像到 src-tauri/resources/extension/，
    // 设置页安装引导指向它——此前插件只以 zip 挂在 Release，装了安装包的
    // 用户在应用内找不到。三处契约一并钉住：
    // ① 资源映射在（否则材料齐全却不随包，ffmpeg 许可材料同款事故）；
    // ② 打包前必须先编译插件——extension/dist 不入库，CI 的 build job
    //    并不编译它，漏了这步安装包里就只有占位文件；
    // ③ 落位目录靠入库的占位 .gitignore 常驻——tauri-build 在一切 cargo
    //    命令下校验资源路径存在，删掉它，干净检出的 cargo check / test
    //    即失败（Windows gate 不编译插件，首当其冲）。
    expect(config.bundle.resources).toEqual({
      "resources/ffmpeg": "ffmpeg",
      "resources/extension": "extension",
    });
    expect(config.build.beforeBundleCommand).toBe("pnpm bundle:extension");
    expect(
      existsSync(new URL("../../src-tauri/resources/extension/.gitignore", import.meta.url)),
    ).toBe(true);
    const linuxConfig = JSON.parse(
      readSource("../../src-tauri/tauri.linux.conf.json"),
    ) as {
      bundle: { targets: string[]; externalBin: string[] };
    };
    expect(linuxConfig.bundle.targets).toEqual(["appimage", "deb"]);
    expect(linuxConfig.bundle.externalBin).toEqual(["binaries/mofang-ctl"]);
    // 发布产物与 GitHub Releases 四件套一致（E8）。
    expect(config.bundle.targets).toEqual(["appimage", "deb", "nsis", "msi"]);
    // asset 协议已停用（E7），img-src 只放行自身、内联数据与本机 media server。
    expect(config.app.security.csp).toContain("img-src 'self' data: blob: http://127.0.0.1:*");
    expect(config.app.security.csp).not.toContain("media-src *");
    // 消费侧必须与配置侧一致（防"停用协议但前端仍生成 asset URL"回归）：
    // 图片曾因此全窗口无法预览（0.3.2）。媒体地址一律经回环媒体服务。
    const mediaUrlSource = readSource("../domain/mediaUrl.ts");
    expect(mediaUrlSource).not.toContain("convertFileSrc");
    expect(mediaUrlSource).toContain("get_media_server_origin");
  });

  it("renders resource list card images from backend thumbnails", () => {
    const mediaSource = readSource("../components/ResourceMedia.tsx");
    const cardSource = readSource("../pages/ResourcePage/fileView/ResourceCard.tsx");
    const radialSource = readSource("../windows/RadialMenu/index.tsx")
      + readSource("../windows/RadialMenu/ResourceItemVisual.tsx")
      // 径向图片条目的横幅经共享 FileMediaVisual 渲染（内含 ResourceFileImage 缩略图管线）。
      + readSource("../components/FileMediaPreview.tsx");
    const radialStyles = readSource("../styles/radial-menu.css");
    const libSource = readSource("../../src-tauri/src/lib.rs");
    const dbSource = readDbSource();

    // 密集网格卡片必须走缩略图：原图直出会在滚动时全尺寸解码造成卡顿。
    // 全宽横幅（径向，经 FileMediaVisual）可视数量少，直接流式原图保证
    // 清晰度，不生成任何缩略图文件；详情页保持 ResourceImage 原图。
    // 卡片图片分支在共享 CardVisual（三页同源），ResourceCard 只委托。
    expect(cardSource).toContain("<CardVisual");
    expect(readSource("../components/CardVisual.tsx")).toContain("<ResourceFileImage");
    expect(radialSource).toContain("<ResourceImage");
    expect(mediaSource).toContain('getResourceFileThumbnail(path, 256)');
    expect(mediaSource).toContain('loading="lazy"');
    expect(mediaSource).toContain('decoding="async"');
    // 回退原图必须携带版本：URL 随覆盖保存变化，WebView 不再命中旧缓存。
    expect(mediaSource).toContain(
      "return <ResourceImage path={path} alt={alt} className={className} version={version} />;",
    );
    expect(libSource).toContain("db::get_resource_file_thumbnail");
    // 缩略图解码必须在线程池执行（async 命令 + spawn_blocking），
    // 同步命令在主线程解码大图会冻结 UI。
    expect(dbSource).toContain("pub async fn get_resource_file_thumbnail");
    expect(dbSource).toContain("spawn_blocking");
    expect(dbSource).toContain('join("resource-thumbs")');
    // 屏幕外卡片跳过渲染，配合图片懒加载保持长列表滚动流畅。
    expect(radialStyles).toContain("content-visibility: auto");
    // .resource-card 骨架已沉到 components.css（三页共用），content-visibility 随迁。
    expect(readSource("../styles/components/cards.css")).toContain("content-visibility: auto");
  });

  it("keeps resource-library storage separate from the app database", () => {
    const dbSource = readDbSource();
    const clipboardSource = readClipboardSource();
    const resourcePage = readSource("../pages/ResourcePage/index.tsx");
    // 库路径加载与切换随收口在 useResourceGroupSync。
    const groupSyncSource = readSource("../pages/ResourcePage/fileView/useResourceGroupSync.ts");
    const createDialog = readSource("../windows/ClipboardCreateDialog/index.tsx");
    const pruneBlock = dbSource.slice(
      dbSource.indexOf("pub fn prune_old_records"),
      // 锚点随命令壳改 async 更新（2026-12-09：列表查询卸载到阻塞线程池）。
      dbSource.indexOf("pub async fn list_clipboard_records"),
    );

    expect(dbSource).toContain("resource_library_path");
    expect(dbSource).toContain("pub fn get_resource_library_path");
    // 切库后的全量对账含整库扫描，必须 async + spawn_blocking 离开主线程。
    expect(dbSource).toContain("pub async fn set_resource_library_path");
    expect(dbSource).toContain("pub async fn select_resource_library_folder");
    expect(dbSource).toContain("paths_overlap(&path, &storage_path)");
    // 保留期清理必须排除资源记录（storage_mode 等值比较命中
    // idx_clipboard_storage_mode 索引；NULL 已由启动回填排除，勿改回
    // COALESCE 包裹——那会让索引失效）。
    expect(pruneBlock).toContain("storage_mode = 'resource'");
    expect(pruneBlock).not.toContain("TRIM(COALESCE(group_name, '')) <> ''");
    expect(pruneBlock).not.toContain("resource_files");
    expect(dbSource).toContain("WHERE NOT ({RESOURCE_RECORD_CONDITION})");
    // （曾断言按类型删除命令的 type 过滤排除资源记录——该死命令
    // delete_records_by_type 已于 2026-11-14 下线，断言随之撤销。）
    expect(dbSource).toContain("is_resource_record(&storage_mode)");
    expect(clipboardSource).toContain("let extension = if images.is_empty()");
    expect(clipboardSource).toContain('"txt"');
    expect(clipboardSource).toContain('"md"');
    expect(clipboardSource).toContain(".copy-creator/attachments/");
    expect(groupSyncSource).toContain('get_resource_library_path"');
    expect(groupSyncSource).toContain('select_resource_library_folder"');
    expect(groupSyncSource).toContain('set_resource_library_path"');
    expect(resourcePage).toContain('storageMode: "resource"');
    expect(createDialog).toContain("storageMode");
    expect(createDialog).toContain("handleDestChange");
    expect(createDialog).toContain('t("resources.storageLocation")');
    expect(createDialog).not.toContain("clipboard-create-storage-toggle");
  });

  it("keeps the resource area single-mode without a mode switch", () => {
    const pageSource = readSource("../pages/ResourcePage/index.tsx");

    expect(pageSource).not.toContain("handleSwitchMode");
    expect(pageSource).not.toContain("ResourceMode");
    expect(pageSource).not.toContain("setExpandedRecordId");
    expect(pageSource).toContain("cancelResourceSelection();");
  });

  // 径向菜单左向扩展的窗口闪烁修复。实机采集帧证据表明：X11 上对窗口
  // 做 resize/move 时，合成器必然绘出一帧"旧内容按左上锚定 + 新区域未
  // 绘制"（原子的 gdk move_resize 也无法避免），因此展开/收起必须完全
  // 不触碰窗口几何——条带在窗口打开时一次性预留，展开只挂载面板并扩放
  // 输入区域（XShape），收起反向；条带收起时点击穿透，不吞下层点击。
  it("expands the radial preview without any window geometry change", () => {
    const radialStyles = readSource("../styles/radial-menu.css");
    // 预览展开/收起流程收口在 useRadialPreview（2026-11-14 拆分）。
    const radialMenu = readSource("../windows/RadialMenu/useRadialPreview.ts");
    const shortcutSource = readShortcutSource();
    const libSource = readSource("../../src-tauri/src/lib.rs");

    // 前端展开/收起路径不得再出现任何窗口几何操作。
    const previewFlow = radialMenu.slice(
      radialMenu.indexOf("const invalidatePreviewRequest = useCallback"),
      radialMenu.indexOf("const loadPreviewSegments = useCallback"),
    );
    expect(previewFlow).not.toContain("setSize");
    expect(previewFlow).not.toContain("setPosition");
    expect(previewFlow).toContain('invoke("set_radial_hit_area", { expanded: true })');
    expect(previewFlow).toContain('invoke("set_radial_hit_area", { expanded: false })');
    expect(radialMenu).not.toContain("set_radial_window_bounds");
    // 条带方向与宽度来自后端事件，不再由前端查询显示器计算。
    expect(radialMenu).toContain("previewSideRef.current");
    expect(radialMenu).toContain("previewWidthRef.current");
    expect(radialMenu).not.toContain("currentMonitor()");

    // 可见面板的背景/阴影在 main 上；popup 自身透明承载预留条带。
    const popupBlock = radialStyles.slice(
      radialStyles.indexOf(".radial-menu-popup {"),
      radialStyles.indexOf("/* --- Nav Tabs"),
    );
    expect(popupBlock).toContain(".radial-menu-main {");
    expect(popupBlock).toContain("margin-left: auto");
    // 预览面板绝对定位且不参与 flex 排版（挂载/卸载不移动主面板）。
    const previewBlock = radialStyles.slice(
      radialStyles.indexOf(".radial-menu-preview {"),
      radialStyles.indexOf("[data-theme=\"dark\"] .content-preview-panel"),
    );
    expect(previewBlock).toContain("position: absolute");
    expect(previewBlock).not.toContain("order: -1");
    // 收起态条带无元素绘制，必须靠 overlay 的近零 alpha 填充强制清屏，
    // 否则 WebKit 缓冲区残留展开面板圆角/阴影的旧像素（残影）。
    const overlayBlock = radialStyles.slice(
      radialStyles.indexOf(".radial-menu-overlay {"),
      radialStyles.indexOf(".radial-menu-overlay.radial-menu-hidden"),
    );
    expect(overlayBlock).toContain("rgba(0, 0, 0, 0.004)");
    expect(radialStyles).toContain("background: rgba(255, 255, 255, 0.004)");

    // 收起态四角必须全圆（用户可见回归）：拼接侧直角只允许出现在
    // 展开态（preview-open），否则收起面板条带侧露出方角。
    const stripLeftMain = radialStyles.slice(
      radialStyles.indexOf(".radial-menu-popup.strip-left .radial-menu-main {"),
      radialStyles.indexOf("}", radialStyles.indexOf(".radial-menu-popup.strip-left .radial-menu-main {")),
    );
    expect(stripLeftMain).toContain("margin-left: auto");
    expect(stripLeftMain).not.toContain("border-radius: 0");
    expect(radialStyles).toContain(
      ".radial-menu-popup.preview-open.strip-left .radial-menu-main {\n  border-radius: 0 var(--window-radius) var(--window-radius) 0;\n}",
    );

    // 后端在打开窗口时一次性预留条带并重置输入区域；命令已注册。
    expect(shortcutSource).toContain("static RADIAL_STRIP");
    expect(shortcutSource).toContain("apply_radial_input_shape(&radial, false)");
    expect(shortcutSource).toContain("pub fn set_radial_hit_area");
    expect(shortcutSource).toContain("input_shape_combine_region");
    expect(shortcutSource).toContain('"previewSide": preview_side');
    expect(libSource).toContain("shortcut::set_radial_hit_area,");
  });

  it("keeps the content panel for radial menu and uses inline previews on the main page", () => {
    const pageSource = readSource("../pages/ClipboardPage/index.tsx");
    const cardSource = readSource("../pages/ClipboardPage/ClipboardCard.tsx");
    const radialMenu = readSource("../windows/RadialMenu/index.tsx");
    const previewPanel = readSource("../components/ContentPreviewPanel.tsx");
    const previewLoader = readSource("../domain/preview.ts");
    const clipboardStyles = readSource("../styles/clipboard.css");
    const persistWindowSize = readSource("../hooks/usePersistWindowSize.ts");
    const inlinePreview = readSource("../components/InlinePreview.tsx");
    const dbSource = readDbSource();
    const libSource = readSource("../../src-tauri/src/lib.rs");

    expect(radialMenu).toContain('<ContentPreviewPanel');
    expect(previewLoader).toContain("loadRecordPreviewSegments");
    expect(pageSource).not.toContain("<ContentPreviewPanel");
    expect(pageSource).not.toContain("getCurrentWindow");
    expect(pageSource).not.toContain("calculatePreviewExpansion");
    expect(previewPanel).toContain("onClose?: () => void;");
    expect(previewPanel).toContain("content-preview-close");
    expect(previewPanel).not.toContain("onDelete");
    // 主窗口纯展示预览（2026-11-14 用户定案）：卡片只留预览摘要
    // （CardVisual），全文/媒体在资源库同款详情视图（ResourceDetailPage
    // record 形态）渲染，正文经同一 segments 管线取全文。
    expect(cardSource).toContain("<CardVisual");
    expect(cardSource).not.toContain("ClipboardExpandedPreview");
    const pageFullSource = pageSource;
    expect(pageFullSource).toContain("hideResourceOps");
    expect(pageFullSource).not.toContain("pasteRecord");
    const detailSource = readSource("../pages/ResourcePage/detail/DetailStage.tsx");
    const detailMediaSource = readSource("../pages/ResourcePage/detail/useDetailContentSource.ts");
    // 取材分派（分段预览管线）随收口在 useDetailContentSource。
    expect(detailMediaSource).toContain("loadRecordPreviewSegments");
    expect(detailSource).toContain("ResourceMediaPlayer");
    expect(clipboardStyles).not.toContain(".main-window-content-preview");
    expect(persistWindowSize).not.toContain("data-main-content-preview");
    expect(readSource('../domain/mediaAssets.ts')).toContain('read_quick_input_text_preview');
    expect(inlinePreview).toContain('readClipboardTextPreviewById');
    // 媒体 URL 解析收口在 hooks/useResourceMediaSrc（内部经 domain/mediaUrl）。
    expect(inlinePreview).toContain("useResourceMediaSrc");
    expect(dbSource).toContain("read_quick_input_text_preview");
    expect(dbSource).toContain("read_clipboard_text_preview");
    // 后端文本预览与资源区共用同一份扩展名白名单（md 等常见格式均可预览）。
    // （media_kind 归位 media 域后 crate:: 带领域前缀，锁的语义不变：db 委托唯一判定源。）
    expect(dbSource).toContain("fn is_text_preview_extension(path: &Path) -> bool {\n    crate::media::media_kind::is_text_extension(path)\n}");
    expect(dbSource).not.toContain("仅支持预览 JSON、TXT 和 TOML 文件");
    expect(libSource).toContain("db::read_quick_input_text_preview");
  });

  it("starts Linux file drags from the top-level GTK window", () => {
    const dragSource = readSource("../../src-tauri/src/windows/radial_drag.rs");
    const libSource = readSource("../../src-tauri/src/lib.rs");
    const shortcutSource = readShortcutSource();
    const radialMenu = readSource("../windows/RadialMenu/index.tsx");
    const pageSource = readSource("../pages/ClipboardPage/index.tsx");
    const cardSource = readSource("../pages/ClipboardPage/ClipboardCard.tsx");
    const previewPanel = readSource("../components/ContentPreviewPanel.tsx");
    const radialStyles = readSource("../styles/radial-menu.css");
    const radialDrag = readSource("../utils/radialDrag.ts");
    // 拖拽子系统随拆分收口在 useRadialDrag（2026-11-14），index 只消费 hook 出口。
    const radialDragHook = readSource("../windows/RadialMenu/useRadialDrag.ts");
    const pointerDownBlock = radialDragHook.slice(
      radialDragHook.indexOf("const handleItemPointerDown"),
      radialDragHook.indexOf("const handleItemPointerMove"),
    );
    const pointerMoveBlock = radialDragHook.slice(
      radialDragHook.indexOf("const handleItemPointerMove"),
      radialDragHook.indexOf("const handleItemPointerUp"),
    );
    const pointerUpBlock = radialDragHook.slice(
      radialDragHook.indexOf("const handleItemPointerUp"),
      radialDragHook.indexOf("const handleRadialDragStarted"),
    );
    const listenerBlock = radialMenu.slice(
      radialMenu.indexOf("const setup = async () =>"),
      radialMenu.indexOf("// Mouse move: update hover state"),
    );
    const blurBlock = radialMenu.slice(
      radialMenu.indexOf("const handleBlur"),
      radialMenu.indexOf('document.addEventListener("mousemove"'),
    );
    expect(dragSource).toContain("install_linux_drag_source");
    expect(dragSource).toContain("gtk_window()");
    expect(dragSource).toContain("connect_drag_end");
    expect(dragSource).toContain("connect_drag_begin");
    expect(dragSource).not.toContain("drag_source_set(");
    expect(dragSource).not.toContain("connect_motion_notify_event");
    expect(dragSource).not.toContain("with_webview");
    expect(dragSource).toContain("connect_event_after");
    expect(dragSource).toContain("LINUX_POINTER_STATE");
    expect(dragSource).toContain("begin_linux_drag_session");
    expect(dragSource).toContain("seed_linux_pointer_press");
    expect(dragSource).toContain("LinuxDragToken");
    expect(dragSource).toContain("TargetList::new(&[])");
    expect(dragSource).toContain("target_list.add_uri_targets(0)");
    expect(dragSource).not.toContain("TargetEntry::new");
    expect(dragSource).not.toContain("drag_source_set_target_list");
    expect(dragSource).toContain("gio::File::for_path");
    expect(dragSource).toContain("data.set_uris");
    expect(dragSource).toContain("gdk::DragAction::COPY");
    expect(dragSource).toContain("drag_begin_with_coordinates");
    expect(dragSource).toContain("claim_linux_drag");
    expect(dragSource).toContain("pub async fn start_radial_file_drag");
    expect(dragSource).toContain("run_on_main_thread");
    expect(dragSource).toContain("tokio::sync::oneshot::channel");
    expect(dragSource).toContain("GTK main-thread drag arm returned");
    expect(dragSource).toContain(
      "drag_begin_with_coordinates(&target_list, gdk::DragAction::COPY, 1, drag_event, -1, -1)",
    );
    expect(dragSource).toContain('"radial-drag-started"');
    expect(dragSource).not.toContain("text/plain");
    expect(dragSource).toContain("screen_x: Option<f64>");
    expect(dragSource).toContain("device_pixel_ratio: Option<f64>");
    expect(dragSource).toContain("cancel_linux_drag(session_id)");
    const cancelCommandBlock = dragSource.slice(
      dragSource.indexOf("pub async fn cancel_radial_file_drag"),
      dragSource.indexOf("pub async fn start_radial_file_drag"),
    );
    expect(cancelCommandBlock).not.toContain("run_on_main_thread");
    expect(radialMenu).not.toContain("getTextDragData");
    expect(radialMenu).not.toContain("onDragStart");
    expect(radialMenu).not.toContain("onDragEnd");
    expect(radialMenu).not.toContain('draggable={item.dragKind === "text"}');
    expect(radialMenu).not.toContain("getRadialDragTarget");
    expect(radialDragHook).toContain("handleItemPointerDown");
    expect(radialDragHook).toContain("handleItemPointerMove");
    expect(radialDragHook).toContain("document.addEventListener(\"pointerdown\"");
    expect(radialDragHook).toContain("document.addEventListener(\"pointermove\"");
    expect(radialDragHook).toContain("document.addEventListener(\"pointerup\"");
    expect(radialMenu).not.toContain("const handleWheel");
    expect(radialMenu).not.toContain('document.addEventListener("wheel"');
    // 禁止劫持滚动导致闪烁：不允许直接赋值 scrollTop；读取（回顶按钮可见性）不受限
    expect(radialMenu).not.toContain(".scrollTop =");
    expect(radialMenu).toContain("e.preventDefault();");
    expect(pointerMoveBlock.indexOf("e.preventDefault();")).toBeLessThan(
      pointerMoveBlock.indexOf("if (pending.nativeStarted) return;"),
    );
    expect(radialDragHook).toContain("dismissPreviewForDrag");
    expect(radialDragHook).toContain("startRadialFileDrag");
    expect(radialDragHook).toContain("nativeStarted");
    expect(pointerMoveBlock).toContain("startRadialFileDrag(crossed)");
    expect(pointerDownBlock).not.toContain("start_radial_file_drag");
    expect(pointerDownBlock).toContain("sessionId:");
    expect(pointerDownBlock).toContain("startScreenX:");
    expect(pointerDownBlock).toContain("startScreenY:");
    expect(pointerDownBlock).toContain("devicePixelRatio:");
    expect(radialDragHook).toContain("screenX: next.startScreenX");
    expect(radialDragHook).toContain("screenY: next.startScreenY");
    expect(radialMenu).not.toContain("pendingReleaseTimerRef");
    expect(pointerUpBlock).not.toContain("setTimeout");
    expect(pointerMoveBlock).toContain("dragActiveRef.current = true");
    expect(radialDragHook).toContain("markRadialDragStarted");
    expect(radialDragHook).not.toContain("markRadialDragStarted(current)");
    expect(listenerBlock).toContain("Promise.all");
    expect(listenerBlock).toContain('"radial-drag-started"');
    expect(listenerBlock).toContain('"radial-drag-finished"');
    expect(listenerBlock).toContain("unlisteners = [unShow, unHide, unDragStarted, unDragFinished, unScaleChanged]");
    expect(listenerBlock).toContain("disposed");
    expect(listenerBlock).not.toContain("await loadPasteLeftClickSetting()");
    expect(listenerBlock).toContain("void loadPasteLeftClickSetting()");
    expect(listenerBlock.indexOf("visibleRef.current = true;")).toBeLessThan(
      listenerBlock.indexOf("void loadPasteLeftClickSetting();"),
    );
    expect(blurBlock).toContain("&& previewRef.current");
    expect(blurBlock).toContain("return;");
    expect(blurBlock).toContain("resetState();");
    expect(radialMenu).not.toContain("syncDragCandidate");
    expect(radialMenu).not.toContain("radial-menu-drag-surface");
    expect(radialMenu).not.toContain("(e.buttons & 1)");
    expect(radialMenu).not.toContain("setPointerCapture");
    expect(radialMenu).not.toContain("releasePointerCapture");
    // 拖拽让路守卫（dragActive/nativeDrag 即退）随预览拆分收口在 useRadialPreview。
    expect(readSource("../windows/RadialMenu/useRadialPreview.ts")).toContain(
      "if (dragActiveRef.current || nativeDragRef.current)",
    );
    expect(radialMenu).toContain("data-radial-drag-source={item.dragSource}");
    expect(radialMenu).toContain("data-radial-drag-path={item.dragPath}");
    expect(radialMenu).toContain('className={`radial-menu-preview${previewClosing ? " preview-closing" : ""}`}');
    expect(radialMenu).toContain("previewAvailable");
    expect(radialMenu).toContain("data-radial-preview-trigger");
    expect(radialDragHook).toContain('closest("[data-radial-preview-trigger]")');
    expect(radialMenu).toContain("{preview && (");
    // togglePreview 实现随预览拆分收口在 useRadialPreview，index 消费 hook 返回值。
    expect(readSource("../windows/RadialMenu/useRadialPreview.ts")).toContain(
      "const togglePreview = useCallback",
    );
    expect(radialMenu).toContain("aria-expanded={preview?.itemId === item.id}");
    expect(radialMenu).not.toContain("schedulePreview");
    expect(radialMenu).not.toContain("onMouseEnter={(e) =>");
    // 预览展开/收起不再触碰窗口几何（几何固定是防闪烁方案的前提）。
    expect(radialMenu).not.toContain("windowRestoreRef");
    expect(radialMenu).toContain("onMouseLeave={handlePreviewLeave}");
    const armDragCatchBlock = radialDragHook.slice(
      radialDragHook.indexOf("const armRadialFileDrag"),
      radialDragHook.indexOf("const finishPendingPointerDrag"),
    );
    expect(armDragCatchBlock).toContain("if (current.thresholdCrossed)");
    // arm 失败回滚经 dismissPreviewForDrag 收预览（= collapsePreview 的注入收口）。
    expect(armDragCatchBlock).toContain("dismissPreviewForDrag();");
    const radialItemBlock = radialMenu.slice(
      radialMenu.indexOf('data-radial-item-id={item.id}'),
      radialMenu.indexOf("onClick={(e) => {", radialMenu.indexOf('data-radial-item-id={item.id}')),
    );
    expect(radialItemBlock).not.toContain("onMouseLeave");
    expect(pageSource).not.toContain("ContentPreviewPanel");
    expect(pageSource).not.toContain("onPreviewToggle");
    expect(pageSource).not.toContain("schedulePreview");
    // 卡片化：卡片根无展开态按钮（展开体系退役），操作收敛进 ⋯菜单。
    expect(cardSource).not.toContain("aria-expanded={expanded}");
    expect(cardSource).not.toContain('className="card-toggle-text-btn"');
    // 「⋯」按钮实现收口在 CardShell（三卡共用），卡片只经 CardMoreTrigger 消费。
    expect(cardSource).toContain("<CardMoreTrigger");
    expect(readSource("../components/CardShell.tsx")).toContain("resource-card-more-button");
    // 预览面板媒体段已胶囊化（PreviewImage 内联图退役），禁拖语义随胶囊
    // 缩略位走 MediaRefCapsule。
    expect(previewPanel).toContain("<MediaRefCapsule");
    expect(readSource("../components/MediaRefCapsule.tsx")).toContain("draggable={false}");
    expect(radialStyles).toContain("cursor: default");
    expect(radialStyles).toContain("touch-action: none");
    expect(radialStyles).toContain("overscroll-behavior: contain");
    expect(radialStyles).toContain("align-self: stretch");
    expect(radialStyles).toContain("width: 100%");
    expect(radialStyles).not.toContain("cursor: grab;");
    expect(radialStyles).toContain("cursor: grabbing");
    expect(radialStyles).toContain(".radial-menu-preview-trigger");
    // 禁止预览按钮回退为绝对定位 bottom: 8px 的旧方案；锚定行首避免误伤 margin-bottom
    expect(radialStyles).not.toMatch(/^\s*bottom: 8px;/m);
    expect(radialStyles).not.toContain("padding-right: 48px");
    expect(radialStyles).toContain(".radial-menu-item-footer");
    expect(radialStyles).toContain("prefers-reduced-motion: reduce");
    expect(radialStyles).toContain(".radial-menu-popup.drag-session .content-preview-panel");
    expect(radialMenu).toContain('listen("radial-menu-hide", () => {');
    expect(shortcutSource).toContain('app.emit("radial-menu-hide", ())');
    expect(radialDrag).not.toContain('RadialDragKind = "text"');
    expect(libSource).toContain("start_radial_file_drag");
    expect(libSource).toContain("install_radial_file_drag_source");
    expect(libSource).not.toContain("prepare_radial_file_drag");
    expect(libSource).not.toContain("clear_radial_file_drag");
    expect(libSource).not.toContain("reset_radial_drag_candidate");
    expect(libSource).not.toContain("initialize_linux_drag");
    expect(libSource).toContain("cancel_radial_file_drag");
  });

  it("空列表间切换不再闪骨架屏，弹窗 toggle 排除最小化", () => {
    const phraseList = readSource("../pages/PhrasePage/PhraseList.tsx");
    const clipboardPage = readSource("../pages/ClipboardPage/index.tsx");
    const resourcePage = readSource("../pages/ResourcePage/fileView/ResourceListView.tsx");
    const radialWindow = readSource("../../src-tauri/src/windows/radial_window.rs");
    const createWindow = readSource("../../src-tauri/src/windows/clipboard_create_window.rs");

    // 骨架态只保留首屏：三个列表的骨架条件都必须带 loadedOnce 门闸。
    expect(phraseList).toContain("loading && phrases.length === 0 && !loadedOnce");
    expect(clipboardPage).toContain("loading && records.length === 0 && !loadedOnce");
    expect(resourcePage).toContain("loading && records.length === 0 && !loadedOnce");

    // skip_taskbar 弹窗的 toggle 必须用共享助手排除最小化（最小化窗口在
    // Win32 语义下仍算 visible），否则最小化后无法再唤回。
    expect(radialWindow).toContain("is_popup_visible_for_toggle(&radial)");
    expect(createWindow).toContain("is_popup_visible_for_toggle(&window)");
    // 还原统一收口在共享抬升助手里（先 unminimize 再 show），弹窗各自
    // 不再内联还原代码。
    expect(radialWindow).toContain(
      "if window.is_minimized().unwrap_or(false) {\n        let _ = window.unminimize();\n    }",
    );
    expect(createWindow).not.toContain("window.unminimize()");
  });

  it("全局搜索（Ctrl+K）走独立搜索实例与共享 Esc 交互，详情交接经 globalSearchStore", () => {
    const overlay = readSource("../components/GlobalSearch/index.tsx");
    // 禁止直连主窗口两页的 store 单例——面板 keystroke 会打乱页面可见
    // 状态（search/category 是用户正在看的过滤条件），必须自建
    // createRecordsStore 实例（工厂模式即为此设计）。
    expect(overlay).not.toContain("useClipboardStore");
    expect(overlay).not.toContain("useResourceStore");
    expect(overlay).toContain("createRecordsStore()");
    // Esc 两段式走共享交互（IME 合成守卫与冒泡拦截不可遗漏，径向侧
    // fd7bdd3 的教训）。
    expect(overlay).toContain("useEscClearSearch");
    // 结果打开 = 详情交接（规则 14 文化：面板无粘贴行为）。
    expect(overlay).not.toContain("pasteRecord");
    expect(overlay).toContain("requestOpen");
    const handoffStore = readSource("../stores/globalSearchStore.ts");
    expect(handoffStore).toContain("pendingOpen");
    // 三页各自消费本页 panel 的交接并带记录兜底直开（搜索结果不一定
    // 在当前视图里，records/phrases find miss 时用交接对象）。
    expect(readSource("../pages/ClipboardPage/index.tsx")).toContain(
      'pendingOpen.panel !== "clipboard"',
    );
    expect(readSource("../pages/PhrasePage/index.tsx")).toContain(
      'pendingOpen.panel !== "phrases"',
    );
    // 资源页的消费随详情子系统收口在 useResourceDetail（ResourcePage/index.tsx
    // 曾因此顶破规则 27 的 1000 行上限，effect 下沉）。
    expect(readSource("../pages/ResourcePage/detail/useResourceDetail.ts")).toContain(
      'pendingOpen.panel !== "resources"',
    );
    // 资源页直开走 openDetailRecord（useResourceDetail 的记录本体变体），
    // 不得绕过详情子系统的滚动锚点捕获。
    expect(readSource("../pages/ResourcePage/detail/useResourceDetail.ts")).toContain(
      "openDetailRecord",
    );
  });

  it("dev mock 搜索过滤与真实后端同语义：标签名参与关键词命中", () => {
    // 回归锚点：mock 的 list_clipboard_records 搜索只查正文/路径/文件
    // 正文，而真实后端 resource_row_matches_query（db/resource/records.rs）从
    // 0.1.10 起连标签名一起匹配——mock 落后会让「按标签命中」的 e2e
    // 假阴性、浏览器演示与真机行为分叉。三处一起钉：关键词过滤分支含
    // 标签匹配、匹配经 record.tags、大小写归一与既有口径一致。
    const mockSource = readSource("../dev/mock/commandsClipboard.ts");
    expect(mockSource).toContain("标签名进搜索");
    const searchBlock = mockSource.slice(
      mockSource.indexOf("const query = typeof args?.search"),
      mockSource.indexOf("case \"get_image_thumbnail\""),
    );
    expect(searchBlock, "mock 关键词过滤必须含标签名匹配（对齐 resource_row_matches_query）").toContain(
      "(record.tags ?? []).some",
    );
    expect(searchBlock).toContain("toLowerCase().includes(query)");
  });

  it("renders the clipboard store loadError with a retry entry", () => {
    // store 的 loadError 此前在剪切板页零消费（列表失败呈现「暂无记录」
    // 假象）：对齐资源页，必须渲染失败条与重试入口，文案走独立键。
    const clipboardPage = readSource("../pages/ClipboardPage/index.tsx");
    // 资源页失败条已随列表区拆到 ResourceListView（4a），契约基准随代码走。
    const resourcePage = readSource("../pages/ResourcePage/fileView/ResourceListView.tsx");
    expect(resourcePage, "资源页失败条是本契约的基准形态").toContain(
      'className="resource-load-error"',
    );
    expect(clipboardPage).toContain('className="resource-load-error"');
    expect(clipboardPage).toContain("{loadError && (");
    expect(clipboardPage).toContain('t("clipboard.loadError")');
    expect(clipboardPage).toContain('t("common.retry")');
    expect(clipboardPage).toContain("onClick={() => void loadRecords(false)}");
  });

  it("keeps delete and favorite failures visible on the clipboard and phrase pages", () => {
    // 删除/收藏失败此前只留 console（用户无从感知）：两页对齐资源页
    // resource-feedback 范式，在 onConfirm 内 catch 并给可见反馈条。
    const clipboardPage = readSource("../pages/ClipboardPage/index.tsx");
    const phrasePage = readSource("../pages/PhrasePage/index.tsx");
    expect(clipboardPage).toContain('showActionError("deleteFailed")');
    expect(clipboardPage).toContain('t("clipboard.deleteFailed")');
    expect(clipboardPage).toContain('t("clipboard.pinFailed")');
    expect(clipboardPage).toContain("resource-feedback error");
    expect(phrasePage).toContain("showDeleteFailed");
    expect(phrasePage).toContain('t("phrases.deleteFailed")');
    expect(phrasePage).toContain("resource-feedback error");
    // 剪切板详情视图是提前 return 的独立分支，列表分支的反馈条渲染不到，
    // 必须自带一条。
    expect(
      (clipboardPage.match(/\{actionError && \(/g) ?? []).length,
      "剪切板页列表与详情两个分支各需一条操作失败反馈条",
    ).toBe(2);
    // 删除分组：store 此前只 console 不重抛，页面的 catch 永不触发，失败
    // 反馈是死路径。
    const phraseStore = readSource("../stores/phraseStore.ts");
    const deleteGroupBlock = phraseStore.slice(
      phraseStore.indexOf("deleteGroup: async"),
      phraseStore.indexOf("createPhrase: async"),
    );
    expect(deleteGroupBlock, "deleteGroup 失败必须重抛给页面做可见反馈").toContain("throw e;");
  });

  it("confirms single-item trash purge and catches fire-and-forget invokes", () => {
    // 单条「彻底删除」与清空/批量彻底删除同为不可逆操作：行内按钮只开
    // 确认框，直接执行只允许存在于确认框 onConfirm 内一处。
    const trashPanel = readSource("../pages/ResourcePage/fileView/TrashPanel.tsx");
    expect(trashPanel).toContain("onClick={() => setConfirmPurgeItem(item)}");
    expect(trashPanel).toContain('t("resources.trashPurgeConfirm"');
    expect(trashPanel).toContain('hint={t("resources.trashPurgeHint")}');
    expect(
      (trashPanel.match(/purge_trash_items", \{ ids: \[item\.id\] \}/g) ?? []).length,
      "purge 单条命令只允许出现在确认框 onConfirm 内",
    ).toBe(1);

    // fire-and-forget invoke 一律带 catch（此前 11 处 void invoke 直弃，
    // 失败产生 Unhandled Rejection）；隐藏菜单类失败可静默，但必须接住。
    for (const file of [
      "../windows/RadialMenu/index.tsx",
      "../windows/RadialMenu/useRadialDrag.ts",
      "../windows/RadialMenu/useRadialPaste.ts",
      "../windows/RadialMenu/useRadialSchedule.ts",
    ]) {
      expect(
        readSource(file),
        `${file} 不得再有裸 void invoke("hide_radial_menu")`,
      ).not.toContain('void invoke("hide_radial_menu");');
    }
    expect(readSource("../components/AiTextPanel/useAiTextStream.ts")).toContain(
      'void invoke("ai_cancel_generation", { requestId: requestIdRef.current }).catch(',
    );
    expect(readSource("../pages/SettingsPage/sections/TranscriptionSettingsCard.tsx")).toContain(
      'void invoke("transcription_cancel_download", { requestId: progress.requestId }).catch(',
    );
    // ConfirmDialog 统一兜底 onConfirm 的 Promise（异步 onConfirm reject
    // 不再产生 Unhandled Rejection）；可见反馈由调用方在 onConfirm 内呈现。
    expect(readSource("../components/ConfirmDialog.tsx")).toContain(
      "result instanceof Promise",
    );
  });
});
