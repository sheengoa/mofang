# 更新日志

本文件的人工可读变更记录。新版本段落由 `pnpm release <版本号>`
自动生成草稿（按提交类型归组）；润色可在发布后补交，不影响已发产物。

格式参照 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

<!-- 新版本插入位置 -->

## [0.1.12] - 2026-12-14

### 功能
- 快捷输入占位符 2.0——新增星期/年月日/中文日期/带秒共 6 类，时间类支持 ±N d/w/h/m 相对偏移（如 {{date+1d}} 明天、{{date_cn+3d}} 三天后中文日期），非法写法原样保留不吞字；编辑框新增「更多」弹层按组展示全部占位符与说明；{{week}} 跟随界面语言（Rust 侧读 language 设置，缺失按中文兜底）；定时粘贴同口径到点展开；Rust 展开器重写为小型解析器并补 6 例单测（偏移矩阵/非法保留/溢出回退/双语星期），vitest 834 / Rust 456 / lint / tsc 全绿
- 采集三件套——浏览器扩展 / 截图贴图 / 手机局域网上传
- 浏览器扩展安装引导落地（回放另一会话的 WIP 并归位新结构）——插件产物经 build-extension.mjs 镜像到 src-tauri/resources/extension/ 随安装包分发（tauri.conf bundle.resources + beforeBundleCommand，占位 .gitignore 常驻保干净检出可构建），新增 ingest/extension_install.rs（目录解析/AppImage 同步/开发态回退，async 壳守规则 32）与 get_extension_dir/open_extension_dir 两命令（generate_handler、dev mock、前端 invoke 三方对齐），设置页扩展状态卡改三态语义并默认展开三步安装引导（+ExtensionInstallPanel 与 8 例组件测试，采集分区 e2e 断言同步新语义），collect 侧记「插件连上来过」跨重启支持安装引导判断；ResourcePage 的 bundle 直传部分此前已先行落地（505cd9b）无需重复；验证：cargo check 0 警告、Rust lib 单测 487 全过（360 拦截已解除）、lint/typecheck/单测 880 例全绿、e2e 串行 23/23

### 修复
- 占位符弹层两处——Portal 到 body（对话框入场 transform 祖先会把 fixed 变相对定位且被滚动容器裁切）+ z-index 高于遮罩(1000)与不透明底色（暗色 --bg-card 是 6% 玻璃会叠印 textarea）；浏览器实测定位/层级/点行追加/外点关闭全过
- 截图默认分组下拉空白选项 + 双勾（list_resource_groups 首节点是库根 name/path 空串，截图卡拍平整棵树导致库根渲染成空白行、与「未分组（库根）」选项 value 撞车同时打勾）——拍平前过滤库根，与移动对话框既有口径一致；测试夹具补库根节点锁定契约，真机验证下拉仅「未分组（库根）/手机上传」两项单选单勾，vitest 853 / lint / tsc 全绿
- 手机上传二维码微信/扫码器全部扫不出——手写 QR 编码器规范级缺陷（格式位与码字尾段与标准不一致，自解码 round-trip 测试与真实解码器不同源发现不了），换 qrcodegen 标准实现 + 金矩阵测试锁定
- e2e 采集分区用例跟上已落地的行为变更——配对码退役（dda2c04）与手机上传二维码迁出设置页（361a677）时没同步用例，HEAD 上 collectSettings 三个用例稳定失败，基线带星号
- ProjectAssetPicker「首页 500 条」用例显式放宽超时到 20s——jsdom 渲染 500+ 条单独跑约 2s，全量并行且机器内存吃紧时会超过 5s 缺省上限随机超时
- dev mock 补齐 trash_items_count 与 get_storage_path 两个缺口——资源页回收站计数与媒体地址解析在浏览器 mock 严格模式下的未模拟命令报错（Mock 命令面与后端命令面对齐）；验证：单测 872 例全绿、e2e 串行 23/23，mock 截图轮的控制台错误清单中两命令报错归零
- 控制台存量告警清零——①快捷输入页 DndContext 的传感器组随视图在 0/2 长度间摆动，DndContext 内部 useEffect deps 长度跟着变触发 React 变长告警，改为 dragDisabled 逐项禁用（useSortable disabled 官方通道，传感器组恒形）；②画布设置渠道行恢复按钮嵌在摘要按钮内（button 嵌套 button，HTML 不合法），挪为兄弟节点、视觉顺序不变；验证：lint/typecheck/单测 872 例全绿，e2e 串行 23/23，23 窗口控制台错误清单归零，截图比对仅开关旋钮 1px 级抗锯齿位移
- 资源详情往返滚动锚点 e2e 的 258px 间歇失败（存量 ~15% 抖动，多轮带仪表复现定位）——根因不是产品漂移：深滚指令完成后 content-visibility 仍有 1-2 个结算批次落地，视口上方内容增高时 Chrome 原生滚动锚定同步补偿 scrollTop（3000→2742，用户视觉全程稳定），此时测试才捕获锚点，拿到的是一个即将失效的几何（offset=-339@3000），打开详情按当时所见捕获/返回后按同一几何精确对位（trace 证实循环 frame=8 收敛 err≈0），但测试拿过期锚点测量即报 258px；修法：捕获前等几何结算稳定（sh 连续 3 个 150ms 采样不变），产品代码零改动；验证：该 spec 连续 6 轮 3/3 全过（修前约 15% 概率挂），全量 e2e 23/23
- 五巨头拆分后的全仓复审收尾——①八处指向旧单文件路径的注释同步新位置（PhraseDialog 占位符展开→paste/phrase、scheduler 定时入口→paste/scheduled、radial_window defocus→paste/defocus、clock 占位符本地时→paste/phrase、trash 按名复活去重→resource/sync、projectStore/projectTypes 建表 SQL→db/project/schema、preview 写端 markdown→clipboard/clipboard/resource_write）；②integrationRegression 的分组触达切片终点锚从 library.rs 的 get_resource_library_path（拆分后与起点跨文件、切片变宽断言变虚）改为拼接序里 records.rs 的紧邻边界（resource/tree.rs 头注释），恢复拆分前的精确切片，注释如实记录新旧机制与历史教训；③内容守恒机审：45 项校验（F1-F4 每个子文件正文+测试尾 vs git 原件对应区间逐行比对，登记过的可见性/路径/格式修正反向还原后必须逐字节一致）全部通过，F3 内嵌测试 29 例守恒、F4 16 例守恒、F5 夹具=原头部+仅登记变形（87+8 例测试守恒）——未发现任何未登记的内容漂移。验证：cargo 0 警告、pnpm test:rust 487 全过、前端 lint/typecheck/单测 880 全绿
- 复审打磨二轮——①归位一处历史错位的文档注释：poll 主循环的说明自单文件时代就悬在 should_check_clipboard_image 上方，拆分后跨文件更显突兀，移回 poll.rs 的 poll_clipboard_forever 头部并明确「重建逻辑见 start_monitor 的采集线程注释」；②两个装配头的「含各自的行为测试」表述改准确（行为测试随代码落在被测文件——paste 9 文件中 4 个、clipboard 8 文件中 5 个带测试）；③解除全仓 clippy 硬错误：db/annotation.rs 的 start.saturating_add(len) > i64::MAX 在 saturating 语义下恒为假（clippy 1.100 absurd_extreme_comparisons deny 级判定，1 处 error 使 clippy 整体跑不起来），该死防御从未生效过、位置非法由 start < 0 单独拦截，删除后行为不变（487 测试含标注校验用例全过）——clippy 现可全仓跑通（exit 0）。④clippy 前后对照机审：拆分前 e2bdefd 与当前 HEAD 各跑一次 clippy，五组新旧警告的数量与种类逐组完全一致（resource 3/3、project 5/5、paste 1/1、clipboard 3/3、resource_command_tests 19/19）——拆分零新增 lint；全仓约百条 warn 级存量 lint 属历史存量、非本项目门禁，如实登记不扩大战线。验证：cargo check 0 警告、pnpm test:rust 487 全过、前端 lint/typecheck/单测 880 全绿
- CI Linux 构建自采集功能线起的 4 处编译错误（main 红灯 13+ 提交的根因，全部是 Windows 开发机上看不见的 Linux-only 路径）——①ingest/screenshot/capture.rs：zbus 5 的阻塞版 SignalIterator 无 next_timeout（只有无限阻塞的 next），改为守护线程 + recv_timeout 兑现 10 分钟放弃线（超时放弃后守护线程随会话回收，注释言明）；OwnedValue→str 走 TryFrom（zvariant 5 无 to_str）；Message.body() 直接返回 Body，反序列化走 .deserialize()（原 .map_err 误把它当 Result）；②platform/autostart.rs：dirs 依赖摘除后的 Linux 残留，home 目录改读 $HOME（XDG 惯例来源，缺失退化行为与原 unwrap_or_default 一致）；③windows/radial_window.rs：Linux 分支缺 win_w_total 定义，补「面板 + 满额条带」期望宽——与创建尺寸（lib.rs 逻辑宽 420+440+边距）及定位的 full_strip 偏移同口径，条带钳制只发生在 hit-area 分配。验证方式：zbus/zvariant 调用链用独立小 crate 对 5.19/5.15 registry 源码做纯类型检查全过（不连 DBus 即验证 API 形状，连抓到原代码第 5 处 body() 误用）；Windows 侧 cargo check 0 警告 + 487 测试全过（Linux 块 cfg 排除，最终由 CI Linux job 实测验证）

### 重构
- 资源页分组管理改为 bundle 直传——useResourceGroupAdmin 的返回值原样交给 ResourceGroupDialogs，页面只解构自己用到的三项
- 资源页入口归位为目录入口 pages/ResourcePage/index.tsx——页面目录以 index.tsx 为入口（结构规则 3），为下一步把 60 个平铺文件分进子目录腾出干净的入口
- 媒体渲染件 ResourceMedia / ResourceMediaPlayer 归位到 components/——它们被 5 个通用组件和画布节点共用，属于共用件而不是资源页私件
- 资源页模块按主题分进三个子目录——fileView（资源库本体）、detail（详情页）、projectView（工程视图，内含 canvas/），77 个平铺文件各归其位
- 四个独立窗口归位到 src/windows/——RadialMenu、ClipboardCreateDialog、ScreenshotOverlay、PinWindow 从 components/ 搬出，components/ 只剩跨处共用的界面件
- 设置页归位为 pages/SettingsPage/——入口 index.tsx（原 components/SettingsContent.tsx）+ sections/（原 components/settings/ 整目录：13 个分区组件、录制 hook、转出入口与 3 份随行单测）
- src/testing/ 里 13 份行为测试搬到被测文件旁边——testing/ 只留守卫，「测试随代码走」落到现状
- CardActionMenuAnchor 类型下沉到基础层——utils/cardShell 此前为了一个类型反向引用 components，是基础层唯一一处向上依赖
- 后端 39 个顶层模块归位进 8 个领域目录——platform（系统集成）/ windows（窗口后端）/ clipboard（剪贴板）/ media（媒体）/ ingest（外部采集）/ infra（基础设施）+ 既有 ai、db（收编备份、自动备份、OCR、感知哈希、目录监听）
- 资源页入口按主题瘦身——列表区、工具栏、缺失操作条拆成组件，卡片大小、库设置弹层开合、Delete 键、工程视图联动、列表视图模型拆成 hook 并各配单测
- 工程详情窗按既有分段拆为 7 个主题文件——DetailWindow.tsx 只留装配与对外出口，1,571 行降到 23 行
- 资源详情页拆出顶栏与正文舞台——ResourceDetailPage 884 行降到 575 行，hooks 层与骨架不动
- 资源库文件选择器与工程数据源各拆出独立单元——行渲染件与节点派生落各自文件，两个 680 行文件降到 540 行
- 工程 store 按主题拆为五个 zustand slice——类型块落 projectTypes.ts 且从入口再出口（32 处消费方零改动），1,389 行降到 50 行组合入口；动作体逐字平移，跨区调用仍走 get()；验证：lint/typecheck/单测 872 例全绿，e2e 串行 23/23，拆分前后 23 张界面截图逐像素比对全部等价
- 画布设置页拆出生成服务渠道编辑件——ChannelRow 与新建表单落 CanvasChannelEditor.tsx，冷却心跳与剩余时间格式化落 useCooldownNow.ts（渠道行与生效预览共用），主文件 1,210 行降到 556 行只留装配与四个设置分区；验证：lint/typecheck/单测 872 例全绿，e2e 串行 23/23，拆分前后 23 张截图逐像素比对除 mock 时间戳外全部等价
- 新建内容编辑器拆出纯机制与预览灯箱——标记构建/序列化/光标锚点/选区快照/查找替换落 StashEditorModel.ts，三类标记灯箱落 StashPreviewLightbox.tsx（自带聚焦与文件正文加载副作用），StashEditor 1,552 行降到 900 行只留组件装配；回归锁只改机制字面量的读取路径，断言内容不动；index.tsx 与分组/已有内容下拉状态与窗口级事件链交织、无平移级缝，如实保留不硬切；验证：lint/typecheck/单测 872 例全绿，e2e 串行 23/23，23 张截图逐像素比对除 mock 时间戳外全部等价
- db/resource.rs 3,696 行按主题拆为 db/resource/ 目录模块——单文件读透后切在既有段落边界上，11 个文件各一主题（mod 装配 33 / sync 对账发现 637 / settle 监听结算 327 / records 列表搜索 544 / tree 分组树顺序 375 / groups 分组增删改移 447 / files 改名批量移动 504 / missing 缺失追溯 366 / note 备注 71 / library 库位置系统入口 238 / text 文本正文 227）；条目经 pub(crate) use 平铺保持在 db:: 与 db::resource:: 路径下，lib.rs 命令注册、Rust 测试、dev mock 与前端契约零改动。实现性改动仅五类：5 处 super:: 引用改 crate::db:: 绝对路径（text_version/trash/is_windows_reserved_stem，子模块里 super 语义下沉一层）；3 个跨子模块引用的私有助手提升 pub(crate)（swap_resource_file_id、collect_resource_files_under、relocate_resource_records）；删除文末孤立的「API Key Label Commands」残留注释与 sync 前失效的「Tauri Commands」分隔注释；open_resource_file 一处「{ 与首语句同行」历史格式归位。守卫随代码走：规则 31 豁免删行（resource.rs，2026-11-30 冻结清单首次销账）、integrationRegression 的 DB_SOURCE_FILES 拼接清单换成 11 个新文件（断言内容与拼接语序零改动）、ARCHITECTURE.md 巨型文件清单与进度表（新增步骤 6）同步。验证：cargo check --all-targets 0 警告、pnpm test:rust 487 全过、前端 lint/typecheck/单测 880 全绿
- db/project.rs 3,118 行按主题拆为 db/project/ 目录模块——原本就按实体分节的文件，切在节注释边界上：mod 装配 45 / schema 建表 SQL 228 / common 共享底层 274（行映射、查询助手、关联表整组替换、事件广播）/ show 剧 94 / episode 集 341 / refs 全局三库 439 / scene 场景与镜头 254 / assets 素材档案 427（含资源文件改名移动的档案跟随）/ canvas 工程画布 237 / segments 片段工作流 350 / prompt 提示词 98 / overview 集工作台聚合 327 / search 搜索 104；条目经 pub(crate) use 平铺保持在 db::project:: 与 db:: 路径下，lib.rs 注册、project_tests 的 crate::db::project:: 引用与前端契约零改动。实现性改动仅两类：common 的 23 个跨子模块私有项（10 行映射 + 10 列清单 + replace_links/query_row_with_param/emit_project_changed）提升 pub(crate)（全仓撞名检查通过）；schema 子文件无导入引用、去掉 use super::*（唯一额外的内容改动）。守卫随代码走：规则 31 豁免再删一行（project.rs，冻结清单只剩 paste/clipboard/resource_command_tests）。验证：cargo check --all-targets 0 警告、pnpm test:rust 487 全过、前端 lint/typecheck/单测 880 全绿
- clipboard/paste.rs 2,755 行按主题拆为 clipboard/paste/ 目录模块——mod 装配 67（承载跨子模块共享的 PASTING/RADIAL_ORIGIN_OWN_WINDOW 互斥状态与 PasteGuard）/ bitmap 位图缓存与写入 241 / inject 击键注入后端与环境探测 429 / filelist 文件列表剪切板 195 / defocus 失焦与注入协调 175 / stash 暂存与资源正文出段 689 / phrase 快捷输入占位符 304 / commands 命令面 317 / scheduled 定时粘贴 426；条目经 pub(crate) use 平铺保持在 clipboard::paste:: 路径下，lib.rs 注册的 11 命令、scheduler/collect/clipboard/db 的外部引用与 ipc 契约测试零改动。行为测试随代码走：原文件尾 543 行测试拆回各主题文件（md/占位符 token 测试→stash、短语偏移矩阵→phrase、HDROP 线格式→filelist、定时 payload→scheduled），断言内容零改动。实现性改动仅三类：16 个跨子模块私有项提升 pub(crate)（注入探测 4、失焦协调 6、出段解析 5、PasteGuard）；子模块 bitmap 避开与外部 image crate 的同名遮蔽（原文件内 image::load_from_memory 语义不变）；修正三处顺手清理（paste_text_file 文档注释重复句、stash 测试 use 行按拆分后归属重写、filelist/stash 无共享导入故不挂 use super::*）。守卫随代码走：规则 31 豁免再删一行（paste.rs，冻结清单只剩 clipboard.rs 与 resource_command_tests）。验证：cargo check --all-targets 0 警告、pnpm test:rust 487 全过、前端 lint/typecheck/单测 880 全绿
- clipboard/clipboard.rs 2,136 行按主题拆为 clipboard/clipboard/ 目录模块——mod 装配 43 / classify 分类与来源解析 126 / stash 暂存记录 552 / resource_write 资源化写出 519 / ingest 入库与广播 345 / capture 判重缓存与监听启动 162 / foreground 前台来源判定 253 / poll 轮询主循环 227；条目经 pub(crate) use 平铺保持在 clipboard::clipboard:: 路径下，lib.rs 注册的 4 命令与 start_monitor、paste 域的 sync_monitor_*/stash_content_for_display、db 域的判重显示引用零改动。行为测试随代码走：原文件尾 16 例测试按被测对象拆回（URI 解析→classify、暂存校验→stash、markdown 渲染与文件主干→resource_write、文件列表清洗与 PNG 编码→ingest、X11 前台来源→foreground），断言内容零改动。实现性改动仅两类：21 个跨子模块私有项提升 pub(crate)（分类探测 5、资源写出 3+结构体字段 2、图片来源 1、入库采集 4、判重缓存 3、来源判定 3+轮询入口 1）；修复两处拆分操作失误（切点差一行丢失 #[test] 属性，编译期 never-used 警告暴露后补回，测试总数 16 例守恒核对）。守卫随代码走：规则 31 豁免销账最后一条生产侧条目（clipboard.rs，生产侧冻结清单清零，仅剩 resource_command_tests.rs）；integrationRegression 三处对 clipboard.rs 的读取换成 8 文件拼接 helper（拼接序=原文件布局，indexOf/slice 标记与断言内容零改动）；ARCHITECTURE.md 巨型文件清单与进度表（6d）同步。验证：cargo check --all-targets 0 警告、pnpm test:rust 487 全过、前端 lint/typecheck/单测 880 全绿
- db/tests/resource_command_tests.rs 4,288 行按被测主题拆为 10 个测试文件 + 共享夹具——resource_query_search 543 / resource_group 439 / resource_file_rename_move 674 / resource_sync_settle 786 / resource_settle_redirect 337 / resource_text 266 / resource_stash_save 308 / resource_usage 224 / resource_missing_path 326 / resource_journey 255，resource_command_support 夹具 164（test_app/insert_* /cleanup 与 crate::db 测试面导入经 pub(super) 再导出供各主题文件 glob 引入，project_tests 借用的 test_app 引用路径同步）；87 例测试按锚点名机械提取（脚本自动回溯前置 /// 注释块），测试体与断言零改动、测试总数守恒核对通过。守卫随代码走：规则 31 存量豁免清单全部销账（生产侧四巨头 + 测试存量，冻结清单 2026-11-30 设立、2026-12-14 清零）；ARCHITECTURE.md 巨型文件登记改为完成态、迁移进度表补 6e。验证：cargo check --all-targets 0 警告、pnpm test:rust 487 全过（含拆分后的全部资源命令测试）、前端 lint/typecheck/单测 880 全绿

### 工程
- wingetcreate v1.28.1.0 的 update 提交选项为 --submit（--submit-to-winget-pkgs 已在该版移除，渠道首跑实翻车）
- 立架构标准——ARCHITECTURE.md 作为全项目目录地图与「新代码放哪」的唯一事实源，AGENTS.md 作为开发会话入口并纳入版本控制
- 结构守卫上线（规则 34–37）——管「文件放哪、谁引用谁」，让归位后的前端结构靠机制保持而不是靠记性
- 类型检查覆盖补齐到 e2e 与扩展——新增 tsconfig.e2e.json（e2e/ 与 playwright.config.ts 进 pnpm typecheck），扩展用自家 tsconfig 以 --noEmit 挂入检查链不触发 emit；顺带修出两处 expect.poll 的选项名笔误（interval→intervals，此前被 Playwright 静默忽略、按默认节奏轮询，现按作者本意 100ms）；架构文档迁移进度终更：第 4 步 4a–4g 完成，无平移级拆分缝的文件（新建窗口外壳、画布壳、三库面板、径向入口）如实登记不硬切；验证：typecheck 三段全绿、lint/单测 872 例全绿、e2e 串行 23/23、截图比对除 mock 时间戳外全部等价
- 摘除未使用的 dirs 直接依赖——代码里只有内部 infra::app_dirs 在用（外部 dirs:: 零引用，系历史遗留），tauri 传递引入不受影响；编译期 unused-dependency 警告消失，cargo check --all-targets 全绿
- CSS 巨头冻结入册——规则 30 只管 .ts/.tsx，clipboard(1688)/settings(1404)/radial-menu(1390) 三个 CSS 此前在所有行数硬线之外无界生长，按「豁免显式登记、只减不增」方针补进守卫规则 27 清单（上限 2000 冻结）；全量复审逮出的守卫覆盖缺口
- Cargo.lock 跟随 dirs 摘除——锁文件清掉 dirs v5 及其专属传递链（tauri 自身用的是 v6，不受影响）
- Rust 编译警告清零（36 条 → 0）——顺带逮出一个真 bug：错误上报 envelope 头漏写 dsn 字段（Sentry 规范必填，此前上报可能被严格端点静默拒收，现在补上）；死代码三分处置：跨平台假死的加 cfg 门（age 密钥文件簇 any(not(windows),test)、OCR 探测三件套与 crop_frame 纯测试自用 cfg(test)）、彻底孤儿直接删（latency_map、两个 count 助手、PHASH/TRANSCRIPT 的 PENDING 常量、ImageTaskResult 只写不读的 channel 字段、AiChannelRow 不读取的 enabled/status 列）；验证：cargo check --all-targets 0 警告，lib 单测 468 过 15 失败——失败全为网络 mock 用例，经干净 HEAD A/B 与独立 Node/Rust 环回探针证实系本机 360/管家对新测试二进制哈希的静默网络拦截（同代码昨夜 483 全过），非代码回归

### 文档
- README_EN 快捷输入章节同步占位符 2.0（10 类 + 相对偏移 + 更多弹层）——中文版已更新而英文版漏改，二轮审查补齐
- 迁移进度更新——第 2、3 步完成，第 4 步完成 4a–4d，4e–4g 拆分缝勘定入册
- 修正二进制目录路径——README 双语把随安装包分发的 mofang-ctl/mofang-doctor 写成 src/bin/，实际在 src-tauri/src/bin/（第 1 步文档对齐的漏网点，本次全量路径核对逮出）
- 架构终态登记——扩展安装线落地后清掉对应挂起项（随包分发已实现、dist 覆盖式拷贝系运行中浏览器持有句柄的刻意取舍、pairing.js 已不在产物中）

### 其他
- 修复+功能：采集三件套全面打磨（扩展 0.2.0 / 自动配对 / 资源管理器右键整理）——真机电池扩展 9/9、LAN 8/8、截图 8/8、服务器 8/8，Rust 484 / vitest 856 / lint / tsc 全绿
- 修复+打磨：截图延迟砍掉 PNG 编解码（原始 RGBA 直传，真机 100ms 内出画）、快捷键归位「快捷键」独立页、配对码全面退役（全自动配对兜底自愈）
- 功能+体验：手机上传入口迁出设置页——按用户习惯落在动作发生的地方（资源库页）
- 修复+加固：手机上传失败处理三缺口（用户实测截图暴露）——失败项无重试入口、无超时导致等待悬挂、重试会重复入库
- 打磨：全景复审本轮全部优化——修复复审发现的三处缺陷 + 两处体验提速


## [0.1.11] - 2026-12-09

### 功能
- 备份密码加密——整库备份包可选 age 全包裹，离开本机不再可读。动机：ai_channels 的 API Key、剪藏正文、资源文件路径（分组名进库内路径）全在 data.db 与存储树里，0.1.8 起每周自动备份把它们打成裸 zip 落用户指定目录（云同步/移动盘常见落点），包体单独泄露即全裸；zip 内建 AES 只加密内容不加密文件名，分组名等隐私仍走光，故选 age（passphrase/scrypt + ASCII armor）全包裹——密文自描述（-----BEGIN AGE ENCRYPTED FILE----- 头）、纯 Rust 零系统依赖、文件名随全包一并隐藏。
- AI 文本生成 + 语音转写检索 + 重复图检测三连——①AI 文本生成（补「只有生图、没有文本 AI」缺口）：渠道新列 text_model + 全局 ai_text_model 兜底，调度复用渠道地基（manual 策略下显式指定渠道仍直用所选渠道——面板点名渠道时不该被策略过滤拦下，审查补的测试钉住）；SSE 解析走字节缓冲按完整行切（UTF-8 多字节被网络 chunk 拦腰截断的开源踩坑经验），流中 60s 空闲超时（每 chunk 重置）替代 Client 总超时（长生成不被掐死），取消与生图同构（pinned notified + biased select + "__cancelled__" 哨兵，复用 ai_cancel_generation）；首个 delta 落地前允许渠道 failover，已出字后失败保留半文加「因出错中止」后缀。两入口共用 AiTextPanel：提示词节点「AI 扩写」（扩写/精简/译英，替换/光标处插入写回节点 metadata，源文点击瞬间捕获防 stale commit）、剧本详情窗「AI 润色 / 续写」（润色/续写/精简，插入=文末追加经 write_resource_text_content 写回文件）。②语音转写检索（本地 whisper，零上传与 OCR 同定位）：ffmpeg -vn -ac 1 -ar 16000 直出 wav（音频视频一条命令通吃，复用 canvas_media 的 resolve/spawn 工具），whisper-rs 0.16（Windows 需 bindgen→libclang：CI 两平台补 LLVM），模型目录 small/large-v3-turbo-q5_0/自定义路径，下载 hf-mirror 镜像优先自动回退 huggingface（实测 hf 直连超时场景），流式下载+可取消（pinned cancel_fut 修「notified 在同步间隙错过 notify_waiters」竞态）、临时文件+rename 原子落位、进度走事件对齐 dev mock 基建；后台轮询克隆 OCR 生命周期（状态机 0/1/2、60s 新文件窗、空闲退避），转写文本进检索但不进列表 payload（与 OCR 同口径，测试钉住）；设置默认关（有模型下载成本），设置卡含开关/语言/模型状态+下载进度+取消、下载中禁切模型档。③重复图检测：image_hasher dHash 64-bit 落库（全 0/全 255 无效哈希过滤，Czkawka 经验），两两 hamming + 并查集传递闭包聚类（10k 图毫秒级，无需 BK-tree），资源库「重复检查」入口三档阈值（严格 2/标准 5/宽松 8），组内逐张删除+「保留一张其余入回收站」（删除走既有回收站可还原）。工程：Cargo 新增 futures-util/image_hasher/whisper-rs/hound；clipboard_records 加 4 列（phash_b64/phash_state/transcript_text/transcript_state，ensure_column 幂等，旧库自愈）；CI ci/build 补 libclang（Linux apt、Windows choco llvm + LIBCLANG_PATH）。测试：Rust 412（SSE 多字节截断/TCP mock 流全链路+取消/聚类传递闭包/镜像 URL 序/文本模型解析与所选渠道规则）、vitest 797（AiTextPanel 状态机 11 例、dupes hook 5 例、剧本详情 AI 入口 2 例——详情窗双击手势在浏览器自动化难稳定触发，以确定性单测钉住）、e2e 19 全绿、tsc/eslint/gen:check 干净；浏览器 mock 实测视觉与交互全流程（面板流式打字/停止/写回两入口、重复图审查、设置转写卡下载进度，其间修 9 个缺失 i18n 键与 mock 下载态不持久）。
- 径向菜单数字键速贴——呼出后按 1-9 直贴当前列表第 N 条

### 修复
- ffmpeg 与转写模型的供应链固定——CI 由「滚动 latest、零校验」改为固定版本 + 压缩包/可执行文件双重 SHA-256 校验（scripts/fetch-ffmpeg.mjs + config/ffmpeg-pins.json + 按 pins 哈希缓存）；Linux 内置 ffmpeg 由 apt 动态版（换台机器就加载失败）改为静态构建，运行时先验证能启动再用、失败回退 PATH；精准剪辑的编码器按能力协商（随包 LGPL 构建没有 libx264，已发布的 Windows 版该功能一直报 Unknown encoder）；whisper 模型下载地址钉到仓库提交，落位前校验 SHA-256
- CI 首跑两处——phash 块尾临时值生命周期（E0597）与分组下拉测试缺 cleanup 的跨环境回调泄漏
- main 的 Linux 编译自 12-05 起常红——canvas_media 门控错位（存量）+ spawn_mock_bytes 生命周期（本轮测试基建）

### 重构
- 后端错误码机制——用户可行动错误带稳定 [code:…] 前缀（首批三类：资源重名 / 分组失效 / 命名非法），前端解析器按码分发、旧子串匹配降级为兼容回退；此前前端靠 startsWith 中文文案识别结构，改个措辞就静默退化为「请重试」，重试对重名永远无效
- db/mod.rs 拆出 schema 域——建表、列幂等补齐、版本门控迁移、启动数据修复（thumbs/临时文件记录清退）与剪贴板全文检索索引整体迁往 db/schema.rs（1975 → 1113 行，schema.rs 964 行）；mod.rs 此前离 2000 行守卫上限只差 25 行，再长一次就要破线

### 工程
- 分发管道就位——winget 自动提交、AUR 自动更新、Flathub 备料，全部按「Secrets 在场即启用、缺席 notice 跳过」门控，未开通时构建行为零变化。
- e2e 扩面到 19 例（+7）钉住 Ctrl+K 三入口与标签搜索联动，mock 搜索过滤补齐标签名对齐真实后端。
- rust-version 1.77.2 → 1.90——声明早已失真。锁定依赖图里 tauri 2.12.7 / tauri-build / tauri-macros / tauri-plugin / muda / tray-icon 均声明 rust-version = 1.90，image 0.25 要求 1.88，age 0.13 与 image_hasher 3.1 要求 1.87；用 1.77.2 工具链从源码构建会在解析 tauri 时被 cargo 直接拒绝，旧声明只会误导源码构建者。扫描 Cargo.lock 全部 789 个 registry 包（765 个本地有源码）取最大值定为 1.90；README 中英与 CONTRIBUTING 的环境准备同步写明下限。

### 文档
- 润色 0.1.10 更新日志——发布脚本草稿按提交全文直抓（数千字内部实现细节），按 0.1.9 用户可读口径重写：功能五条（标签系统/图片文字检索/匿名错误上报/自动更新通道就绪/工程视图 Beta 标识）、修复三条（标签大小写变体改名不再误清关联/OCR 扫描稳健性/三处分组树默认全折叠）、工程四条（测试拆分+守卫新规/性能基准/e2e 扩面/仓库门面）。段首置顶一条升级须知：本版本更换更新签名密钥，0.1.9 及更早安装的旧版不含新公钥无法自动升级，需手动下载安装一次，装好 0.1.10 后即可一直自动更新。格式对齐 0.1.9 润色实践（发布后补交，不影响已发产物）。

### 其他
- 交互+修复：工程视图预览与滚动三连改——①资料节点多图「一沓照片」堆叠预览：节点挂载集/主图头像/参考图集/形象绑定四源合并去重（任一入口挂图都成堆，修「永远只显最后一张」），主卡 contain 完整展示（虚影铺底沿用既有口径），后层与主卡同大从右缘固定像素探边（相纸描边+层间投影，最多露2层；初版 2°/4° 张角在拉宽节点上整层顶出主卡，实测后改像素错位恒定不失控），右下角张数徽标；拉伸态 width 扣除探边预留（DOM 实测 width:100%+margin 会被 overflow:hidden 裁掉一半探边）；组节点同步换用同一语言。②片段产出视频比例真实与就地播放：节点预览 64→100px 定框、cover→contain（VideoPoster 自带模糊帧铺底虚影），任意比例完整显示永不裁切；播放徽标独立按钮（钉右下角——居中会吃掉画布统一双击判定跳过 button 的落点，双击进详情回归；徽标吞 pointerdown/dblclick 两手势互不惊动）单击开灯箱（MediaRefLightbox 复用），封面退回 div 保住节点手势；详情窗产出区 contain+可点击开灯箱（片段/成片共用 ClickableVideoOutput，键盘 Enter/Space 可达）；灯箱 z 50→96（工程详情窗 z90 曾整层压住灯箱）；播放器卡片宽度随视频自适应上限 92vw/78vh（竖屏 1080×1920 实测 539×959，原固定 860px 卡竖屏仅约350px），标题行加显著关闭叉（屏角钮不显眼）。③剧本/提示词纸片滚动与盒语言：WheelGate 加 className 透传充当纸片盒（滚轮=滚正文不缩放画布、滚到底不带动画布，jsdom 断言不冒泡）；提示词正文默认约6行窗高超出滚动（拉伸态解除上限）；剧本盒语言对齐提示词（用户定案「滚动条贴盒边、与正文留间隙」）——盒自身滚动替代内层 p 滚动（内层滚动使滚动条悬在盒中且非合成层走系统经典粗条带箭头，5 组对照探针逐项排除结构/display/元素类型后定位），四周留边、去盒内重复文件名标题（节点头栏已承担）、正文排版 10.5px/1.7→12px/1.55 与提示词一致，pc-paper 死样式随之清退；WheelGate 其余调用方零影响（className 可选参数）。测试：新增 projectCanvasBodies 10 例（堆叠合并去重/挂载集优先/单图不堆/绑定图并入/灯箱点击路由/missing 禁用/封面非按钮/两纸片滚轮隔离），vitest 777、eslint/tsc/gen:check 干净、e2e 19 全绿；全程 CDP 直连真实 WebView 验收（层级 elementFromPoint、几何量测、双击手势手动指针序列）。
- 性能+修复：同步命令的文件 IO 卸载出 UI 线程（38 条命令改 async + blocking_io）+ 存储迁移全程持库锁
- 安全：AI 渠道 API Key 封存——落库即加密（Windows DPAPI / Linux 本机密钥文件 + age），旧明文启动补封并清残留，换机 / 换账户的库一律「需重新输入」；此前 Key 以明文躺在 SQLite 里，备份包、云同步的存储目录、被拷走的库文件都直接可读
- 性能：缩略图传输编码统一 JPEG——两个缩略图命令（get_image_thumbnail / get_resource_file_thumbnail）恒回 JPEG base64（透明像素合成白底，q75），带磁盘传输缓存；此前传输 PNG，截图类缩略图比 JPEG 大 3.2 倍、照片类大 16 倍，列表按 base64 走 IPC，编码即载荷体积
- 测试：真机冒烟——release 二进制以隔离数据目录启动，CI 发版构建自动验证「起得来、建库、写日志、无 panic、存活」；此前 GUI 应用的「编译过 ≠ 启动得了」没有真实启动验证，发布产物能否在干净环境跑起来全凭用户首启反馈
- 复查：⑤ 错误码的展示面收尾——分组管理的四个错误出口（重命名 / 打开 / 删除 / 移动分组）此前仍 String(error) 原样展示，码化后会把 [code:…] 前缀透给用户；统一走 describeResourceSaveError 剥码，守卫规则 20 的展示面清单补入并注明「发新码接新界面时同步补清单」；describe 对未知码（解析器尚未认识的新码）兜底剥前缀，码先落地、界面后跟进的窗口期不再漏码。附带核对结论：update_resource_group 的重命名撞名返回无码明文「目标分组已存在」，无污染；径向拖出的 group_missing 只进开发日志，不达用户。测试：解析器 +1（未知码剥前缀 / 非码原样），vitest 810 / Rust 441 / e2e 19 / lint / tsc / gen:check 全绿（e2e 含本轮终树重跑；此前一次单例失败经隔离与全套重跑确认为滚动时序抖动，非回归）。
- 加固：三线并进——前端异步失败零静默零未处理拒绝、粘贴热路径卸载出 UI 线程、ffmpeg 随包 LGPL 合规与 CI 供应链钉版
- 决定收尾：ffmpeg 书面要约补入声明、wingetcreate 钉版+哈希、Node 支持线实测收敛 22/24、About 许可入口


## [0.1.10] - 2026-11-30

> ⚠️ 从 0.1.9 及更早版本升级的用户：本版本更换了更新签名密钥，旧版无法自动升级到 0.1.10，**请到 [Releases](https://github.com/sheengoa/mofang/releases) 手动下载安装一次**；装好 0.1.10 之后即可一直自动更新。

### 功能
- 资源库标签系统——资源可以贴多个标签：「灵感」「待整理」这类横切维度不用再塞进分组。详情页加/摘标签（输入联想既有标签、回车即加），卡片显示标签行（点击即按该标签过滤），批量多选「打标签」，工具栏按标签筛选；标签名参与搜索——资源页搜索、径向菜单、Ctrl+K 全局搜索都能靠标签命中。单条最多 20 个标签、单个标签名最长 32 字。
- 图片文字检索（OCR）——截图里看得见的关键词从此搜得到：本地引擎（Windows 系统内置识别 / Linux tesseract）后台逐张提取图内文字进搜索，完全本地、零上传；暗色截图自动反色、小字自动放大。设置「存储 → 图片文字检索」可开关（默认开）；大图库首启会在后台逐张补建索引，不碍使用。
- 匿名错误上报（可选）——应用崩溃时本地留存崩溃日志（设置页可打开目录查看）；设置里可选择开启匿名上传，帮助定位问题。只上传技术摘要，绝不含剪贴板与资源内容，默认关闭。
- 自动更新通道就绪——发版自动产出官方签名的更新包；从本版本起安装的用户，后续新版本可自动升级。
- 工程视图 Beta 标识——「工程视图」tab 常驻琥珀色 Beta 徽标，明示测试版身份；悬停可见完整说明。

### 修复
- 标签重命名为自己的大小写变体（如 ABC→abc）不再误清该标签的全部关联，语义为更新显示大小写。
- OCR 扫描更稳：不再边扫边写库；新入库图片尚未写完盘时不会被误判为「永久失败」，稍后自动重试。
- 「移动到分组」「分组管理」「工程画布选库文件」三处的分组树默认全折叠，与资源页分组下拉同口径。

### 工程
- db 测试大文件（1.05 万行）拆为 27 个按领域分档的模块；架构守卫新增行数上限规则（前端全域 1600 行、Rust 2000 行，存量豁免只减不增）。
- 1 万条规模性能基准入库（核心路径全部 <20ms）；标签检索与图片文字提取实测无性能回归。
- 浏览器 e2e 扩面：标签过滤、详情编辑、批量打标三链路共 3 例入库（合计 12 例）。
- 仓库门面：新增 CONTRIBUTING 贡献指南；错误上报接入指引见 config/error-report.md。


## [0.1.9] - 2026-11-29

### 功能
- 新建窗口成为本地文件入库的正式通道——分组下拉默认全折叠（按需自行展开）、支持按名字搜索分组（命中自动展开所在层级并高亮）、可就地新建分组与子分组（创建即成为保存目标，重名等错误就地提示、改名即可重试）。从文件管理器把文件拖进窗口即生成可逐个移除的导入清单，自动按首个文件名预填资源名称（可见可改），选好分组点保存即完成入库。
- 「已有内容」列表跟随所选分组——资源模式下按保存目标分组（含子级）过滤可编辑资源，选「未分组」才是全部；找要改的资源不必再翻全库。
- 径向菜单与主窗口资源页的分组下拉同步上述体验（默认折叠、搜索、命中高亮），三个窗口口径一致；分组下拉首行不再留出多余空隙，内容贴左对齐。

### 修复
- 主窗口详情页「编辑内容」保存后，径向菜单与主窗口对这条记录的粘贴失效（此前须再经新建窗口保存一次才能恢复）——现已直接按文件最新内容出段粘贴，编辑保存、版本还原、外部修改文件后粘贴内容始终最新；编辑中删除的图片/视频胶囊也不再被贴出。
- 下拉列表滚动时搜索框与滚过的内容重叠——搜索框背景改为不透明，滚动到底零透出。
- 全应用滚动条统一为细圆角形态（无箭头按钮，亮暗两套主题色，滚动时浮现）——新版浏览器内核的原生滚动条粗且带箭头按钮，直角轨道压住下拉与列表容器的圆角，现已全局接管。

### 工程
- 发布流程清理 GitHub Actions 2.3GB 历史产物释放存储配额；e2e 滚动锚点场景容差口径与同族场景对齐（Linux CI 字体度量差暴露的用例不一致，非产品缺陷）。

## [0.1.8] - 2026-11-26

### 功能
- Ctrl+K 全局搜索——主窗口统一搜索入口，剪藏、快捷输入、资源三域一起按关键词搜（资源连文件正文一起搜），方向键选择、Enter 直达详情，结果跨页直开不必先切到对应页面；Esc 先清词再关面板，输入法组词中的快捷键不误触。
- 每周自动备份——开启后后台每周把整库（数据库 + 存储 + 资源库）自动打包到指定目录，滚动保留最近 N 份，备份失败弹系统通知不静默。设置里可选目录、份数（1–50，默认 8），可随时「立即备份一次」；应用没开着跨过备份点，下次启动自动补跑。

### 修复
- 资源库「按名复活」劫持真实文件——此前新文件名只要恰好是某条已归档路径的结尾（新文件 1.png 撞历史 01.png、改名把文件名裁短等都中招），真实文件反而不入库、列表上看不见，且「归档→复活」在后台对账里每轮循环永不收敛，受害文件数周不可见。现改为按文件名精确匹配复活：改名/重建的文件正常入库显示，后台对账收敛不再空转，已受害的文件启动对账即自愈回库。
- 自动备份状态误报——快速连续两次手动导出可能让「正在导出」误报空闲，自动备份让路守卫随之失效；「立即备份一次」撞上后台定时任务这类正常调度碰撞，不再误弹「自动备份失败」桌面通知。
- 中文输入法组词中搜索框 Esc/Enter 误触——组词中按 Esc（撤销候选）会误清已输入关键词，按 Enter（确认候选）会误把半截词的搜索结果直接粘贴出去。现径向菜单与主窗口搜索框同口径：输入法合成中的 Esc/Enter 不触发清词与粘贴。

### 样式
- 全应用动作按钮统一浮起白卡视觉语言，根治阴影光晕被头部底边线截断的「切割感」；主窗口搜索框同步对齐径向菜单的 Esc 清词交互与视觉提示。

### 工程
- 引入 Playwright 浏览器 e2e 并钉住两批滚动锚点场景——径向菜单与资源库详情的「换视图归零/往返还原」这类单测永远测不出的 bug 类别（真实滚动布局、异步 IPC 等待期、程序赋值不派发 scroll 事件）有了可重复的自动防线，0.1.5/0.1.7 两处修复的浏览器回归场景固化为 9 例 e2e 用例进 CI。


## [0.1.7] - 2026-11-24

### 功能
- 径向菜单搜索接入内容关键词——资源库搜索连文件正文一起搜：标题不含关键词、但正文里有的资源也能命中，搜索词在结果摘要与正文预览中高亮；剪藏/资源两个 tab 与主窗口资源页同一搜索链路，Enter 直接粘贴第一条命中，呼出/收起菜单自动清空过滤不留残留。

### 修复
- 主窗口快捷键呼出错位/被裁——面板被拖到贴屏幕边缘、多屏切换或 DPI 缩放后，快捷键呼出可能顶部出屏或压住任务栏且永不自愈。现在每次呼出自动把窗口收拢回当前屏幕可见区域（贴顶停靠等正常形态不受影响），启动恢复的窗口尺寸也加上屏幕工作区上限。
- 应用内改名后重建同名文件不显示——改名/移动/分组后重建的同名文件不再被静默吞掉，正常入库显示。
- 径向菜单换视图滚动残留——在分组里浏览/粘贴后切到「全部」，列表仍停在上次的滚动深度。现在任意视图切换（tab/分类/分组/搜索词）一律回到顶部；同一视图内粘贴、后台刷新、重开菜单仍保留原停留位置；加载等待期的快速连切与往返切换也不会残留旧位置。



## [0.1.6] - 2026-11-22

### 功能
- 视频独立为第三附件类——[Video #N] 与图片/文件并列：新建窗口粘贴/插入/编辑/预览全支持可播放视频，文件粘贴免按钮直插正文，资源详情图文混排展示。
- 媒体引用胶囊全族「始终如一」——资源详情/库卡片/径向菜单/新建窗口四处统一 [Image|Video|File #N] 胶囊渲染，点击胶囊才是完整预览（图片原图/视频播放器/文件文本窗），markdown 原文语法不再裸露；视频胶囊带真实画面帧缩略（抽帧一次全应用共享缓存）；带图/带附件的 .md 解除双击编辑门槛。
- 胶囊「云絮玻璃」重塑并整体缩约 1/3——全圆胶囊 + 玻璃高光 + 悬浮轻抬，视频独立紫罗兰色一眼可辨，亮暗双主题一致；高度 30→22px，缩略位改正方形。
- 详情编辑态胶囊化——正文编辑不再是裸 markdown 文本域：媒体引用渲染成与阅读态同族胶囊（带真实缩略图、内容不可删改防误触），文字照常编辑，保存逐字节还原原文；查找替换在胶囊排版下照常工作。
- 预览面板段落流 + 单媒体直出——径向菜单「完整内容」预览改为与详情页同排布（胶囊回到粘贴时的行内位置，不再一行一个）；「一张图 / 一段视频 / 一段音频 + 无正文」的文档直接展示媒体本体（原图/播放器），不再缩成一颗胶囊。

### 修复
- 资源库瀑布流「尾部空腔」——分列算法从等数量轮流升级为高度感知最短列优先：各列收尾高度接近，滚动到列表尾部不再出现「两根长列孤零零在左、右侧大段空白」。

## [0.1.5] - 2026-11-21

### 修复
- 资源库详情返回滚动位置错位——纯像素恢复撞上卡片占位布局（content-visibility），滚得越深偏得越多。升级为条目级精确对位：关闭详情时把「视口顶条目」摆回进入前的偏移，多列瀑布流锚点列精确对位，返回后所见内容与进入前一致；锚点条目被删除时退回像素兜底。
- 画布保存节点「先设名后重抽」名字套上旧产物——基名/分组详情改为只作用于下一批产物（撤销 2026-11-10「详情变更即重存」定案）：改基名/分组不再重存现有产物，重新抽取的新产物按当前基名落库；命名一次性保留（保存成功清名），存量节点升级首刷不冗余重存。改已有产物的名字走资源库改名。
- 详情页正文编辑每次键入视口跳动——编辑器高度自伸缩测量撞上滚动钳制。测量前后显式保存并回滚滚动祖先链 scrollTop，键入视口完全静止；文末输入的合法增高与 IME 合成输入不受影响。
- 画布固定高节点（pc-resized）拉伸时视频画面不跟手——视频等比盒漏重置基类 330px 自动高帽（图像侧一直带两轴重置而视频侧只写了 max-width）。加载/预览/抽帧/保存视频四处补齐；连带修正加载/预览音频拉伸后播放条贴顶（垂直居中被 flex-grow 吞掉、从未真正生效）。
- 资源库卡片默认尺寸偏大且滑杆小端文字跌出可读——默认档 460→320（1280 主窗 2 列单卡 556px → 3 列单卡 367px），内容缩放下限 0.8→1.0（拖小只收窄卡片增加列数，文字永不低于基准，滑杆 200–800 全轨标题 ≥12px）。

## [0.1.4] - 2026-11-19

### 功能
- 新建窗口附件文件——stash 保存支持多选文件、各文件独立成条，正文可空（有文件即存）。入口：编辑器底栏「添加文件」（pick_files 多选与拖拽二路），路径经 classifyStashPaths 纯函数分流（滤空、批内去重，可解码图片进编辑器图片占位流，svg/heic/无扩展名等其余一切进附件托盘 chip，可逐个移除）。Rust 侧：save_stash_record 增 files 参数（Option<Vec<String>>，wrapper 透传）；新命令 select_stash_files 走 pick_files 多选（取消报 cancelled、超时报 timeout，前端静默）；normalize_stash_files 落库前归一化——滤空、批内去重、逐个校验存在，提前拦截避免正文记录写完后才因文件问题失败造成重试时的重复保存；validate_stash_save 替代原空正文一刀切：正文与文件至少有其一，文件独立成条不进正文、不参与图片占位符配对（图片仍走 validate_stash_content）；persist_stash_files 各文件独立落库——database 模式引用原路径建 file 记录（insert_and_emit 自带 2s 去重与事件），resource 模式复制进目标分组（import_file_into_library_opts，重名加「 (n)」序号、watcher 同款登记），单文件时自定义名 base_name 生效；中途失败报错带文件名、已成功条目保留不回滚；纯文件保存（无正文）文件成条后即返，编辑态清空正文再加文件同样走此分支、旧记录不受影响。伴随重构：api_key_metadata/is_toast_shown_internal/mark_toast_shown_internal 的 AppHandle 裸类型泛型化为 <R: Runtime>（行为不变）。dev mock 补 select_stash_files/save_stash_record/get_stash_record_images 与 stashSavedRecords 内存账本（保存记录 prepend 进列表，浏览器可验「保存→剪切板页可见」全链路）。i18n 中英各 4 键（addFile/removeFile/fileTray/pickFileError）；CSS 添加文件 chip 与窄屏退化纯图标；clipboardCreateMount 测试补 webview 拖放事件 mock，integrationRegression 的 stash 源码扫描切到 save_stash_record_inner。测试：stashFiles.test.ts 分流用例；cargo 325 / vitest 578 全绿
- 设置页「关于」分区 + 检查更新/自动更新——更新器自 0.1.0 起休眠注册（pubkey/endpoint/capability 全备零行为），本迭代补齐前端接入与关于页。页面参照 CC Switch 定版：头部卡（层叠造物 logo 暗/亮双版随主题换装，与侧栏/任务栏同源 logo_top.png——弃用全项目零使用的旧版蓝色 Icons.logo）+「墨坊 MoFang」+ 版本 v{package.json}（release.mjs 统一四处版本号的权威源，浏览器 mock 同源可用免 getVersion invoke）+「检查更新」按钮，导航 Icons.info 末位。检查更新完整状态机：检查中→已是最新/发现新版本（latest.json 发布说明限高滚动展示）→下载（Started 总长+Progress 累计折算百分比进度条，服务端无总长退化为不定进度文案）→安装→「重启以完成更新+立即重启」（relaunch 复用 plugin-process 既有惯例），失败行内报错可重试；重复检查对上一轮 Update 资源显式 close() 释放（防 Rust 侧资源句柄与已下载字节累积）；Windows 侧安装器拉起后应用自行退出重启，就绪态主要服务 macOS/Linux。「自动下载更新」开关与 Star 横幅关闭记忆走 settingsStore 新增 autoUpdateEnabled/starBannerDismissed 两布尔设置（字段/默认/加载解析/乐观 set+set_setting 即时持久化 setter 四件套，同 autoHideOnBlur 惯例）：开启后 App 启动 loadSettings 完成后静默 runStartupUpdateCheck——check→downloadAndInstall→广播 update-ready 事件，UpdateReadyToast（ApiKeyToast 同骨架：事件驱动、api-toast 家族容器第三层堆叠偏移、成功绿图标、不自动消失——重启时机由用户决定）提示重启；全程失败只落日志不打扰启动；浏览器 mock 下 plugin:updater|check 走 plugin: 静默兜底返回 null 即无更新，天然安全。链接行（官方网站 mofang.sheengo.ai / 更新日志 GitHub CHANGELOG / GitHub 仓库）与 Star 横幅（暖底 star+去点 Star+×关闭记忆）外链走新 Rust 命令 open_external_url：http/https 前缀白名单，explorer/open/xdg-open 三平台分派，与 open_resource_file 同款 std::process::Command 惯例零新插件。domain 层新增 appInfo.ts（版本/官网/仓库/CHANGELOG 常量单一来源 + openExternalUrl 封装）与 updater.ts（更新逻辑单一来源：checkForUpdate/downloadAndInstall 进度折算/runStartupUpdateCheck，关于页状态机与启动钩子共用同一实现）。新前端依赖 @tauri-apps/plugin-updater@2.14.1（Rust 插件早已在库）；tsconfig 增 resolveJsonModule（package.json 版本导入）。i18n 中英 settings.nav.about + settings.about.* 21 键。测试：AboutSection.test.tsx 五例（版本与链接行渲染/检查无更新/有更新→下载→就绪→relaunch/报错重试/横幅关闭持久化）、updater.test.ts 五例（无更新不广播/有更新广播 update-ready/检查失败吞错不打扰启动/进度折算含无总长分支）、settingsStore 两 setter 落库断言；mock 补 open_external_url no-op。验证：eslint/tsc/pnpm build 生产构建/vitest 578/cargo 325 全绿，浏览器 mock 真组件暗亮双主题实拍回归（logo 主题换装/检查链路/横幅关闭记忆/开关落库）。顺手修复 node_modules 遗留 copy-creator 时代虚拟 store 路径失效（pnpm add 报 ERR_PNPM_UNEXPECTED_VIRTUAL_STORE，删除重装自 lockfile 再生零漂移）
- 新建窗口文件改行内占位模型——推翻上一版「托盘+每文件各自成条」，文件与图片完全同构：添加文件/拖入文件在正文插入 [File #N] 蓝色行内标记（tooltip 文件名，Backspace/Delete 可删、撤销可用），一次保存整体一条记录（正文+图片+文件在一起）。attachments 约定图片在前文件在后，消费端按正文图片占位数拆分（旧记录全图片零迁移兼容）；剪藏板模式文件引用原路径（resolve_storage_path 绝对路径透传，不落盘无回滚项），资源模式文件复制进 .copy-creator/attachments/{id}-{tx}/ 保留原文件名（撞名扩展名前插 -n 序号），md 内 [File #N] 渲染为 [附件 N](相对路径) 链接——render_resource_markdown 双类 token 位置序交错替换（先出现者先消费），缺 token 收尾报错走既有回滚。粘贴 StashSegment 增 File 变体：双类占位统一位置序扫描，连续文件占位（中间无文本无图片）合并为一次 CF_HDROP 列表粘贴减少注入次数，编排顺序 文字→图片→文件，文件段后间隔放宽 400ms 防剪切板被后续段竞态覆盖（paste_files_then_text 同款注释依据），即时 paste_stash_record 与定时粘贴 execute_scheduled_paste 同构；split_stash_attachments 按序消费计数拆分（正文手打的更高编号字面量不误计）。radial_drag 拖出从仅首个附件改为全部附件整组拖出。StashEditor data-file-id 并行标记体系与图片标记共用光标锚点/删除/选区/查找替换/撤销快照全套机制（MARKER_SELECTOR 并集一处定义），insertFilePaths 即插无 pending（路径即刻可得）；编辑回填按占位数拆分 attachments 重建双类标记。详情/径向预览 RadialPreviewSegment 增 file 段（文件名条渲染，ResourceSegments/ContentPreviewPanel 两处消费端），getResourceSummary/Title 剥离 [File #N]（[文件] 占位同 \uFFFC→[图片] 惯例）。dev mock 改单条记录+全量 attachments 账本（get_stash_record_images 按 id 返回，编辑/预览链路浏览器可验）。i18n 删 fileTray/removeFile（托盘退役）。测试：cargo 331（validate 占位配对含 object 模式优先语义/段解析含连续合并与位置序交错/md 渲染含交错与缺 token/attachments 拆分，6 新例）；vitest 580（splitStashAttachments 拆分+文件段预览含缺 token 尾追，3 新例）。验证：eslint/tsc/pnpm build 全绿；浏览器 mock 全链路（标记插入→保存→草稿重置→列表首位单条记录→编辑「编辑中/更新资源」→标记带 tooltip 原位重建）+浅暗双主题截图。真机遗留：真实拖放与三段粘贴（文字→图片→文件）编排手感
- 剪藏建档文件标记点击灯箱预览——[File #N] 与图片标记同族可点开：文本文件读外部路径前 1 MB 截断正文（复用资源库文本判定口径），非文本文件给元信息卡 + 系统应用打开；新增 read_stash_text_preview 绝对路径直读命令（不做库根约束，口径同 get_resource_file_thumbnail 外部文件）
- 资源库选择浮层缩略图点击预览——缩略图按钮化（zoom-in 指针 + 悬停提示），灯箱按类型分流：图片原图 contain、视频/音频复用 ResourceMediaPlayer 播放、文本读库内 1 MB 截断预览、其余文件元信息卡 + 系统应用打开；× 锚定内容容器右上角跟随内容尺寸（图片用视口绝对值约束规避百分比循环解析，卡片头部行预留 × 位）；缩略图点击 stopPropagation 不触发行选择，行其余区域点击仍走挂靠/选择
- 资源页卡片原生比例瀑布流——预览框随素材自身比例伸缩零留白（竖版视频满宽拉高、横图满铺，取代统一 16:10 的左右死空间），媒体比例由加载回调实测上报（缩略图/原图 img naturalWidth、video videoWidth；domain/mediaRatios 进程内缓存键=路径+文件版本，覆盖保存自然失效；hooks/useMediaRatio 经 useSyncExternalStore 只重渲染快照变化卡），未测量回退 16:10；超高素材钳 1/2.1 + 「点开看全图」角标（选择模式让位左上勾选框），超宽钳 3:1；非媒体卡按内容价值定档（文本 0.8/音频 1.0/文件 1.3，cardGrid.NON_MEDIA_PREVIEW_RATIOS）；信息区标题两行完整展示（.resource-columns.is-native-ratio 容器作用域，剪切板/快捷输入不启用零波及）；卡片大小滑块小档解锁——列数上限参数化（useCardColumns 第三参 maxColumns），资源页传 RESOURCE_COLUMN_MAX_EXPANDED 放开 8 列（此前 5 列触顶致 360px 以下列宽冻结滑块无效），剪切板/快捷输入不传维持 5 列历史口径；i18n 增 resources.tallPreviewHint。测试：mediaRatios 11 新例 + resourceUtils 列数用例按参化断言；vitest 598/eslint/tsc/build 全绿（SchedulePanel 23 点段时钟 flake 为存量）；mock 浏览器三页几何实测（剪切板/快捷输入容器与预览逐格确认无波及）

### 修复
- 新建窗口文件入库审查修复——整锅自查（双模式全链路模拟+四态视觉回归）揪出四处：①纯文件保存分支对非法 storage_mode 静默回退 database，吞掉主流程「保存位置无效」的既有报错语义——match 显式三态（DATABASE|None→database、RESOURCE→resource、其余报错）对齐；②normalize_stash_files 对目录/失效路径报错文案「文件不存在」在拖入文件夹场景有误导（is_file() 拦的是目录，文案却像路径丢了），改「文件不存在或不是有效文件」；③「添加文件」取消静默从严格相等 e===\"cancelled\" 对齐 ResourceTraceDialog 同款 /cancel/i 正则判定（项目惯例，覆盖错误串包装形态）；④dev mock get_clipboard_record_content 只认 clip-text-1 静态底稿与内联补丁，浏览器里编辑新建窗口刚保存的记录会回填错误正文——先查内联补丁、再查 stashSavedRecords 账本、最后回退静态。验证：tsc/eslint/vitest 578/cargo 325/pnpm build 全绿；浏览器 mock 双模式全链路（保存→重置→列表可见→编辑回填「编辑中/更新资源」）+ 浅暗双主题/拖拽高亮/窄窗紧凑档四态截图复验
- 关于页头部图标放大裸展示——图标本身自首笔提交起就是真实应用图标（public/logo_top.png 与 src-tauri/icons/icon-1024.png 图标母版字节一致，任务栏/安装包/favicon 同源；暗亮双版随主题换装同 favicon 机制），但 32px 塞在 46px 边框盒子里三卡层次被压没、亮版在浅色卡片上近不可见，观感如同占位图。改为 44px 裸展示、去边框盒子（图标位图自带圆角与底色，CSS 不再叠加），对齐 CC Switch 的裸图标样式；注释写明图标同源事实防日后误改。暗亮双主题浏览器实拍回归，lint/tsc/vitest 578 全绿
- 关于页更新检查报错本地化——正文换本地化文案，插件原始报错降级为悬停提示与控制台（私有仓库匿名 404 等失败不再直出英文原文）
- 资源库选择浮层预览灯箱被面板包含块钳制——预览层原挂在 .project-dialog 内，其 pageEnter 动画（both 填充保持 transform 关键帧值）使面板成为 fixed 后代包含块，inset:0 只等于面板盒：背板盖不住全窗、横版大图按视口宽度计算被面板 overflow:hidden 两边裁剪、× 被挤出不可见（用户实测横版图无法关闭）。挪到浮层根（面板外）成为真全屏灯箱；× 底片改深色（rgba 0.5/0.65）——白色半透明底压亮色图片角上不可见

### 工程
- release.mjs 网络抖动重试加固——0.1.2 发布实战两次撞上 GitHub SSH 瞬时断连（kex_exchange_identification，重试即过）：preflight 的 git ls-remote 查 tag 占用是裸 execSync，断连把 throw 透传成满屏堆栈直接崩脚本（同函数里的 git fetch 早有 try/catch 降级，此处漏包）；推送 main/tag 与 --repair 强推均无重试，tag 推送断连只能手动补推（本次即手动补推过）。修法：新增 execRetry/runLiveRetry 两形态重试（间隔 5s 共 3 次，git 自身报错已随 stdio 透出无需额外解释，本地命令不走重试失败即刻上抛）——fetch/ls-remote 过 execRetry，ls-remote 全败从崩脚本改为明示网络问题带重跑指引干净退出；三处 git push 过 runLiveRetry（非网络类失败如远端拒绝会快速复败，无害）。node --check 与 eslint 过，pnpm release --check 全流程实跑验证（fetch 走新路径正常）
- .gitignore 收录本机 MSVC 前置脚本 .build/.dev/.test-msvc.cmd——与 dev.cmd 同性质（vcvars64 + 本机绝对路径），仅本机留存
- SchedulePanel 自定义时刻用例时钟窗口 flake 根除——默认时刻=(当前小时+1)%24 整点，真实时钟落在 23 点段时 (23+1)%24=0 顺延为「明天 00:00」，「今天 HH:00」断言必挂（此前 22:00-23:59 运行全量必红）。固定系统时钟到 6 月 15 日 10:30（useFakeTimers shouldAdvanceTime，定时器仍随真实时间推进 waitFor 照常），用例不再随运行时间漂移

### 文档
- 0.1.2 CHANGELOG 润色——总述段（视频工具家族补剪辑节点 + 径向菜单三区搜索两条主线）与条目收敛，发布后润色补交惯例（不影响已发产物）


## [0.1.2] - 2026-11-19

0.1.1 后首个迭代：自由画布视频工具家族补上第六节点「视频剪辑」——此前五个视频节点产物皆为图/GIF/音频，「把视频裁成视频」一直缺位；现源视频进、成段 mp4 出，单段裁剪配精确剪（重编码帧级精准，默认）/ 快速剪（流直拷秒出，切点对齐关键帧）双模式，产物可进预览/保存/合集/生成全下游，AI 生成参考收集同步补齐（wildcard 吞臂的隐性回归一并根除）。主窗口侧，径向菜单三区（剪藏/快捷输入/资源）各得一行常驻关键词搜索：实时过滤、命中高亮、Enter 即贴首条。

### 功能

- 自由画布视频剪辑节点（video_trim）：视频工具家族第六节点，源视频进、成段 mp4 出（工具家族首个视频产物）。时间轴拖一条选区导出单段（不拖即整段），侧栏双模式即切——精确剪（libx264 重编码帧级精准，默认）/ 快速剪（`-c copy` 流直拷秒出，切点对齐关键帧，源编码与 mp4 容器不兼容时报错行内可见、可切回精确）；完全复用家族基建（监视器+缩略图时间轴+选区循环小样、ffmpeg 外部三件套、产物落 canvas-gen 回环预览），执行后监视器保持播源片，完成态「已剪辑」徽标可重剪。预览/保存/合集/生成占位四个下游入口 accepts 全部放行；AI 生成参考收集补齐剪辑产物行级路径臂（wildcard 吞臂无编译报警，产物进生成会被静默丢弃——回归测试把日后新增产物节点再漏臂挡在门内）；dev mock 入库 kind 按扩展名派生，视频产物入库不再误标图片
- 径向菜单三区关键词搜索：剪藏/快捷输入/资源导航栏下各一行常驻搜索框（唯一新增元素，视觉同主窗口搜索框），关键词在当前选中范围内实时过滤并高亮命中（条目主文本、备注、资源标题三处）；打开菜单自动聚焦直接打字即搜，Enter 粘贴首条命中（空词守卫防误贴），Esc 两段式（有关键词先清词、无关键词才收菜单），× 一键清词，每次呼出全新会话；分组下拉拆出独立组件，画布域千行红线守住

### 工程

- prototypes/ 原型产物目录补进 .gitignore，对齐 prototype/（单数）既有「仅本地留存不入库」约定，本地设计产物原样保留

### 文档

- 0.1.1 CHANGELOG 润色——首个补丁版本总述与条目收敛，构建链两修复并作一条（发布后润色补交惯例）


## [0.1.1] - 2026-11-18

0.1.0 后首个迭代：画布渠道两处体验补全，与发布管线的首次实战校准。设置页渠道编辑/新建必现的「界面出现异常」崩溃根除（前后端列表契约对齐 + 前端形状守卫）；渠道行新增「获取模型列表」一键拉取可用清单点选即用；随 Linux 安装包分发的快捷键控制器自 shell 脚本重写为 Rust 独立小二进制（externalBin 分发）。发布 gate 实战暴露并修掉两处 Linux 侧盲区——externalBin 路径校验前置与控制器编译错误，控制器与 X11 诊断工具自此纳入交叉编译验证。另含径向菜单定时粘贴。

### 功能

- 径向菜单定时粘贴：到点自动粘贴、可选回车发送、主窗口角标管理
- 渠道行「获取模型列表」：设置页画布渠道编辑表单的模型字段旁一键拉取该渠道可用清单，点选即提交落库。OpenAI 兼容与 Gemini 双协议（`{base}/models`、`{base}/v1beta/models`），Key 只在 Rust 侧持取拼头绝不回传前端，渠道级 > 全局两级代理回退与超时钳制同测速语义；中转站非标准信封宽容回退（`models[]` 信封、Gemini 缺 supportedGenerationMethods 视为支持）；弹层就地展示、外点关闭、多行互斥、拉取失败行内可见报错

### 修复

- 设置页画布渠道编辑/新建必现「界面出现异常」崩溃（2026-11-18 实证）：后端 create/update_ai_channel 误返单渠道对象，前端当数组 .filter 渲染当场 TypeError 崩穿根级错误边界——两条命令改回全量列表（按 sort_order 排序），前端 store 补数组形状守卫（形状漂移以可见错误上抛，绝不污染 store），dev mock 同契约对齐（create/update 均返回排序全量列表、apiKeySet 以真实 Key 推导），守卫回归测试三例
- Linux 构建链两处修复（0.1.1 发布实战暴露）：tauri-build 构建脚本在一切 Linux cargo 命令（含 gate 的 cargo test 与 bundle:ctl 自身）都校验 externalBin 路径存在，并非仅 bundler 阶段——build-mofang-ctl.mjs 先落 0 字节占位满足校验、编译成功后真实产物覆盖，CI 两个 workflow 的 Rust 测试前置落位；mofang-ctl 连接失败提示分支把 &format! 临时值嵌在 if 表达式参数里致 E0716（临时值生命周期不透过 if 表达式延展），改为先落 let 再借用。两个 bin 均经 x86_64-unknown-linux-gnu 交叉 cargo check 验证，Linux 侧编译盲区关闭

### 工程

- mofang-ctl 控制器重写为 Rust 独立小二进制：scripts/mofang-ctl（shell）与 radial-input-doctor.py（Python X11 诊断）迁入 src-tauri/src/bin/（mofang-ctl.rs 纯 std+libc Unix socket 控制器 / mofang-doctor.rs x11rb input shape 取证工具，均带非宿主平台兜底 stub）；Linux 打包改 externalBin 分发（tauri.linux.conf.json 收窄 appimage+deb，打包前 pnpm bundle:ctl 落位，bundler 不编译 externalBin）；test.cmd 批处理退役改 pnpm test:rust（RUSTFLAGS 注入 tests.manifest，CI 同语义内联切换）；Cargo.toml default-run 指明主程序二进制


## [0.1.0] - 2026-11-15

首个独立版本：由 Copy Creator（fork 自 hu-qi-jia/copy-creator，MIT）更名演进为「墨坊 MoFang」——面向内容创作者的 PC 端桌面工作台。

### 功能

- 剪切板管理：卡片化历史、FTS 全文检索、一键粘贴、保留策略、隐私防护（暂停采集 / 按来源排除）
- 快捷输入：场景分组话术、`{{date}}` `{{time}}` `{{datetime}}` `{{clipboard}}` 占位符、点击即粘贴
- 资源库：多级分组、文本标注、版本历史、查找替换、缺失追溯、回收站、整库备份导出导入
- 自由画布：节点式 AI 生图——OpenAI 兼容 + Gemini 双协议 Rust 全转发（Key 不进前端）、多渠道与两级代理、逐张回传、产物自动入库、视频抽帧
- 工程画布：剧 → 集 → 场景 → 镜头分镜管理，角色 / 场景 / 道具三库跨剧复用，提示词 → 图 → 视频生成溯源
- 径向菜单：鼠标位置快捷面板（剪切板 / 快捷输入 / 资源三标签），整组粘贴与原生文件拖出
- 图标 V6「层叠造物」黑白灰三色，暗 / 亮主题双版随主题换装（favicon + 侧栏 logo）
- 中英双语界面；Windows（NSIS / MSI）与 Linux（AppImage / deb）双平台分发

### 工程

- 仓库布局拍平：项目内容位于仓库根，目录与文件名不再含 copy-creator
- CI 双工作流（Linux / Windows）与发布管线适配扁平布局；release.mjs 兼容首次发布（无 tag 时 CHANGELOG 草稿退化为全量提交归组）
- 数据兼容：资源库磁盘约定（附件目录 `.copy-creator/attachments`、自动命名前缀 `copy-creator-{id}-`）保持不变，既有资源库无缝延续


## [0.3.28] - 2026-11-14

本版本主体为主窗口卡片化重塑（原型两轮定案）：剪切板与快捷输入两页从通知行列表整体升级为资源库同款卡片形态——V2 混合形态（纯文本/链接紧凑条正文直排 1-5 行自适应无大框、媒体 160px 矮横幅保留视觉锚点、真瀑布流列内紧贴无行洞、三页统一轻阴影立体感、搜索高亮与骨架屏同源）；点击卡片打开资源库同款详情视图（hideResourceOps 复用：隐藏标题块/备注/版本历史等资源特有件、返回按钮主窗口语境），正文编辑完全复用资源库「双击进编辑态、页内保存」交互无弹窗（剪切板走 update_clipboard_record_content、快捷输入走 updatePhrase 注入通道，文件类记录只读），粘贴职责完全归径向菜单（store 直连不受影响）；共享基建三件套 cardGrid/useCardColumns/CardVisual 三页同构；拖拽链整体迁 DOM 序域（rectSorting+交错逆变换 restoreInterleavedOrder 提交还原逻辑序）。三连审查修复三真问题：排序把手 Space/Enter 冒泡误开详情且键盘拖拽无法启动、瀑布流碰撞检测失效（默认 rectIntersection 对互不重叠网格无解→closestCenter+sortableKeyboardCoordinates 官方网格配方）、窄窗列数下限 2→1（minWidth 480 下 190px 双列文字破碎，同步救活被内联样式压死的 <560px 单列响应式）；另补截断渐隐 useIsClamped 接线（CSS 类有了组件没人设置的半成品）、链接紧凑条 is-link 样式、EditRecordDialog 死文件与过期注释清理；拖拽提交逆变换补 11 例单测含「还原序重新分列展平=拖后 DOM 序」往返不变量。同版含保存节点面板分组树四入口就地新建分组（行悬停＋/搜索命中＋/空态一键建/树底顶级新建，建完自动选中链路展开）。

### 功能
- 保存目标面板内新建分组——用户定案（原型 specs/原型-保存目标面板-新建分组.html，悬停「＋」出现、搜索空态建在当前选中分组下两待定夺点均按原型）：分组树里没有想要的分组时不必跳去「管理分组」再回来重找位置，面板内四入口全覆盖——①分组行悬停「＋」在该分组下建子分组（行内输入行插在父分组子级末尾，缩进表达层级，父折叠时紧跟父行）；②搜索命中行「＋」清搜索回树视图、链路展开、输入行就地出现（与点击选中衔接语义一致）；③搜索空态一键建（搜索词预填为分组名，建在当前选中分组下、未选中=顶级，搜不到=直接建一步到位）；④树底固定「＋ 新建顶级分组」。创建成功重拉分组树+自动选中新分组+链路展开（建完接着确定就存）；同级同名前端先拦（红边提示不丢词，文案比后端「分组已存在」明确），后端报错原样透出可改续建；Enter 创建、Esc 取消不冒泡（面板不收）、失焦取消但焦点在新建行内（✓/✕）不取消——按钮 mousedown preventDefault 保住焦点（WebKitGTK 按钮 mousedown 不聚焦，无此防点 ✓ 即被 blur 取消吞掉）；搜索输入即放弃行内新建（防清搜索后带旧词复发）；输入行/错误行超出固定树高 132px 时 scrollIntoView(nearest) 最小位移滚到可见——错误行优先：输入行本已完整可见时 nearest 不会为它下面的错误行滚动（视觉验证实测抓出），首帧恒高约定不改树高只滚；effect 置于条件 early return 之前（rules-of-hooks，放 return 后被 eslint 拦）。实现：行结构改 rowwrap（行按钮+并列「＋」钮——button 嵌 button 会被 HTML 解析器拆出行外，原型阶段实测踩过），is-active 背景上移壳层、文字色留按钮（既有测试 closest(button).is-active 断言兼容），行分隔线随壳层；纯逻辑 createGroupPathOf/siblingGroupNames 收 saveTarget.ts（react-refresh 约定）；后端零改动——create_resource_group 本就支持多级路径自动补建父级；save.css 涨至 1087 行触发架构守卫规则 27，fc-save-panel-* 整段面板样式拆出 save-panel.css（571+518 行，App.tsx 紧随 save.css 导入，选择器集合与 HEAD 比对无损、唯一删失为刻意替换的行分隔线）；tauriMock 分组树改动态账本+create_resource_group（重名报错同后端语义，浏览器验证创建后重拉链路）。测试：saveTarget.test.ts 新增 createGroupPathOf（父拼段名/顶级/trim/空名空串）与 siblingGroupNames（顶级/子级/深层同名不误拦/大小写敏感/父不存在回退）六例；saveTargetPanel.test.tsx 新增七例——行「＋」建子分组（placeholder 带父分组、Enter 后重拉树自动选中）、同名拦截（错误文案/词保留/is-error/不发起创建）、Esc 取消不收面板、树底顶级新建、搜索空态一键建（预填+位置提示+创建）、搜索命中行「＋」衔接、搜索放弃行内新建（动态 mock：create 落内存账本、get_resource_groups 重拉含新建分组；jsdom 无 scrollIntoView 按 useArrowKeyNav.test 惯例 polyfill；顶级新建时未分组行 path 同为空串曾致输入行重复插入被测试抓出即修）。vitest 492 全绿 + typecheck 过 + 改动文件 eslint 过；浏览器 mock 实测暗/亮两主题：建子分组→自动选中→确定落库（目标行 segments/第二集素材）→重开记忆链路展开高亮、同名拦截红边完整可见、空态一键建、顶级新建、行悬停「＋」真 hover 显隐（CUA 实指针）、错误态滚动兜底
- 主窗口剪切板/快捷输入卡片化——V2 混合形态（文本紧凑条+媒体矮横幅）真瀑布流、详情页复用资源库+页内双击编辑、粘贴归径向菜单；三连审查修复拖拽/窄窗/渐隐三问题（用户定案 2026-11-14，原型 specs/原型-卡片混合形态[V2].html）

### 修复
- 搜索命中高亮暗色主题形同消失——mark 白字配不透明浅黄底——HighlightText 组件自 0.1.6 起一直渲染 <mark class=search-highlight>，但唯一落点 .resource-card-title mark 是不透明浅黄 #ffe9a8 + color:inherit：亮色继承深字可读，暗色继承白字、白字浅黄底近零对比，主题「跟随系统」（=暗色）的用户搜索时命中标记形同消失，误报「点亮功能没了」（组件未回归，浏览器 mock 实测对账：暗色 markColor=白/markBg=#ffe9a8 不可读，亮色同底深字可读）。修法：高亮样式收敛全局单源 mark.search-highlight（components.css）亮暗两套——亮色维持 #ffe9a8 原视觉，暗色改 color-mix #f5c542 38% 半透明黄底透出深底、继承白字可读（与 0.3.27 保存面板 fc-save-panel-hit-name mark 同配方）；资源卡标题/正文预览/剪切板/快捷输入各处统一收敛，resource.css 卡片标题重复定义删除。工程视图搜索结果（ProjectSearchResults）原先纯文本渲染零高亮一并补齐：标题与提示词正文接入 HighlightText，search 由 ResourcePage 渲染处传入，与文件视图卡片同源（径向菜单资源搜索仍未接高亮，本次未动）。测试三例（标题命中段渲染 mark.search-highlight/空搜索不包 mark/提示词条目正文命中段同样高亮，title 可空的 ?? 收窄），vitest 492 绿 + typecheck 过 + 改动文件 eslint 过；暗色浏览器实测 markBg=color(srgb .96/.77/.26/.38) 白字可读

### 文档
- 0.3.27 CHANGELOG 补版本概述段（发布后润色补交惯例）
- 保存目标面板内新建分组交互原型（低保真可操作，用户已确认）——分组树里没有想要的分组时不必跳去「管理分组」再回来重找位置的体验载体，四个入口：分组行悬停「＋」在其下就地插入输入行建子分组（Enter 创建/Esc 失焦取消、同名红边不丢词）/ 搜索命中行「＋」清搜索回树视图链路展开后就地建 / 搜索空态一键建（搜索词预填为分组名、建在当前选中分组下、未选中=顶级）/ 树底固定「＋ 新建顶级分组」，另注创建后自动选中链路展开、行「＋」悬停出现 vs 常显与空态落点两个待定夺点（本次均按原型定案：悬停出现、建在当前选中分组下），实现提交引用此定案
- 主窗口卡片化交互原型两轮（低保真可操作，用户已确认）——原型-卡片混合形态.html 首轮对照（左现状纯 16:10 卡片 vs 右提案混合形态：文本/链接紧凑条正文直排高度自适应、媒体保留预览卡，交互完全不变），V1 混合形态用 CSS grid 按行对齐暴露行内空洞问题（矮条旁格子被行高撑出空白）；原型-卡片混合形态V2.html 修正提案（左右对照 V1 问题 vs V2）：真瀑布流 JS 轮转分列列内紧贴无行洞 + 媒体压成矮横幅保留视觉锚点 + 文本条 1-5 行自适应，一屏可扫条目数翻倍；用户定案「这样看着确实还不错 可以实施了」，实现提交引用此定案（横幅高度实现时按用户反馈再调档 84→160px）


## [0.3.27] - 2026-11-14

本版本主体为资源库收录与检索兜底、保存节点分组选择体验：资源库搜索接入文件正文句中关键词（实时读盘参与匹配、进程内缓存与负缓存、外部改写自然失效），收录侧 is_collectable_resource_file 单源判定放行第三方点前缀目录音视频、按文件头魔数嗅探兜底无扩展名媒体；保存节点面板分组树换折叠+搜索定位形态（原型定案：记忆链路自动展开、命中平铺带父路径），命名改一次性（保存成功即清 auto_name、分组路径保留），滚轮两轮降速到浏览节奏（一格 25px/line 12px）；另含分组列表修订号锚定根除对账竞态、watch 收录记录补分组归属、release.mjs 盯构建按 head_sha 对准防盯到陈年 run，及收录判定矩阵测试字面量分隔符平台中立收尾（0.3.27 发版一度被 Linux CI 连红拦下的根因）。

### 功能
- 资源库搜索接入文件正文——文件承载文本句中关键词必命中——文本入库后 content 归一为文件路径（文件是唯一事实来源：启动归一与详情页编辑都会搬空 DB 全文），而搜索只匹配 content/资源路径/相对路径/备注四字段，正文句中关键词必不命中，且「刚入库能搜到、重启归一或编辑后搜不到」正是时灵时不灵的根由；现四字段未命中时对文本扩展名文件实时读盘正文参与匹配（上限 1MB 同预览档；不截断匹配——截断会让后文实际存在却搜不到，正是要根除的假阴性；非 UTF-8 读失败按无正文处理不阻断），进程内缓存键=路径+大小+修改毫秒（缩略图缓存同口径），外部程序改写文件后旧键自然失效、检索永不过期，负缓存避免坏文件每次重读，四字段已命中的记录不付 IO；Rust 测试四例（文件承载正文句中命中+刚入库形态对照/外部改写后新词立即可搜/超限正文跳过且路径兜底/图片与非 UTF-8 不读不 panic），cargo 296 过（唯一失败为 main 既有夹具缺陷，下一提交修复）+ vitest 464 全绿
- 资源库收录兜底——第三方点前缀目录音视频放行与媒体魔数嗅探——用户诉求「文件管理器可见且系统可播放的视频，资源库必须可见可预览可用」，真机对账诊断两缺口：①库根常被第三方素材工具（Billfish）直接管理，点前缀数据区（.bf 等 4369 文件）里用户可见可播放的音视频被「所有点前缀目录整体忽略」一刀切排除，永不收录（实锤 .bf/.recycle/WanVideoWrapper*.mp4）；②无主名「.mp4」与无扩展名视频 Path::extension() 为 None，判 File 失去视频预览。修法：is_collectable_resource_file 单源收录判定（扫描/监听发现/清退三口径一致）——应用自身目录（.copy-creator/thumbs/.trash）整树全忽略，其他点前缀目录按扩展名放行音视频（零 IO，图片/文本/其他仍忽略防元数据缓存涌入），正常目录语义不变；media_kind 扩展名全未命中时按文件头魔数嗅探兜底（ftyp/EBML/RIFF-AVI/WAVE/OggS/ID3，只认高置信魔数宁缺勿滥）；分组树与顶层枚举对点目录放行（第三方纯缓存区 count=0 不显示，树不被工具内部结构污染）；resource_folder_for_path/resource_directory_relative_path 磁盘推导改纯规范化——原经 normalize_resource_folder_path 用户输入校验拒绝点前缀分组名，是其下文件被扫描丢弃的深层根因；media_server mime 嗅探兜底（无扩展名媒体按魔数给精确 content-type，octet-stream 兜底不变）。测试五例（收录判定矩阵/点目录端到端收录/分组树条件显示/嗅探判定/mime 嗅探），cargo 302 全绿 + vitest 464 绿 + typecheck 过；真机闭环：.bf/.recycle 视频、无主名 .mp4、无扩展名视频全部收录并判定视频，media_server 206 + video/mp4 + Range 响应验证
- 保存节点分组折叠树+搜索定位、命名一次性——分组多嵌套深时找目标太慢与命名错误记忆的双根除——面板分组树原为全量递归拍平（所有层级一行行列完塞 132px 滚动区），分组一多嵌套一深只能逐行滚且无搜索手段；auto_name 持久在节点上保存成功不清空，下一批产物继承上一批的名字（叠加 (1) 序号）——名字属于上一批文件被错误记忆，分组路径才是该保留的。现（原型 86d2d6d 用户定案）：①树默认折叠只列顶级分组，点行展开/已展开再点折叠（选中始终生效，叶子行只选中），isGroupRowVisible 按祖先段过滤渲染行；②搜索框输入即过滤：命中项平铺、主行命中段名 mark 高亮+次行父路径（末级名不再受长路径截断吞掉，搜「形象」命中深层「形象图」一眼可见），点击即选、清搜索回树视图并展开该链路；③上次选中分组的祖先链初始即展开高亮（groupAncestors），复用路径零点击直接确定，分组标签行加「上次选择已保留，可直接确定」提示；④命名一次性：保存成功即清 auto_name，指纹同步按空名重算落库（savedFingerprintAfter）——只清名不动指纹会让管线下一拍因指纹不符当场把现有产物冗余重存一份（不只是首刷），对齐后 paths 不变即不重存，用户再设新名走详情变更语义照常重存；失败重试不受影响（失败不落指纹，重跑仍用旧名）；目标行名称空=「用产物原名」弱化斜体一眼可辨（sep 拆 span 保 textContent 空格）；名称 hint 补「保存成功后自动清空」；mock 分组树补一层子级（segments/第一集）供浏览器验证折叠与记忆链路。测试：saveTarget 纯逻辑新增 isGroupRowVisible/groupAncestors/searchGroupRows/savedFingerprintAfter 四组+flatten hasChildren，面板测试新增折叠默认不渲染子级/点父展开再点折叠/记忆链路展开高亮/搜索平铺命中 mark+父路径+点击回树展开链路/搜索空态五例并更新文案断言，全量 vitest 475 绿 + typecheck 过 + 改动文件 eslint 过；浏览器 mock 实测全链：展开面板折叠树生效→搜「第一集」命中平铺高亮→点击回树链路展开选中→输名确定→目标行「segments/第一集 · 测试成片」→生成自动保存→目标行自动变「segments/第一集 · 用产物原名」（清名分组保留）→重开面板名称空+记忆链路展开高亮
- 保存节点分组树滚轮降速——原生滚轮步长快过浏览节奏——用户反馈悬浮分组树滚轮「在看的过程不需要特别快」：面板对树容器加原生 wheel 监听（passive:false preventDefault 后按 0.5 系数手动滚，line 模式按行高 16px 归一），一格 100px→50px；WheelGate 截留职责不变（不冒泡画布缩放，实测 zoom 前后一致），指定路径目标无树 ref 空跳过，搜索态与树态同容器一并生效；单测三段（pixel 一格 50/连滚累计/line 归一 24），全量 vitest 476 绿；浏览器实测：注入临时占位行使容器可滚后派发 wheel，scrollTop 0→50→100、line 模式 +24，缩放 60% 恒定
- 分组树滚轮降速二轮加档 0.5→0.25——用户实测仍嫌快——浏览层级是慢节奏的「看」，一格 100px→25px（约容器高 1/6），line 模式 3 行 12px；单测断言同步（25/累计 55/line 12），全量 vitest 476 绿；浏览器实测一格 25 两格 50

### 修复
- release.mjs 盯构建抓陈年 run——repair 移 tag 后 head_branch=vX.Y.Z 上还挂着上一轮失败 run，watchBuild 只按分支名 find 会盯到尸体（0.3.26 实翻车：tag 移动成功、Build #64 正常启动，盯守却报旧 run 的 failure 误导修复判断）；现要求 head_sha 等于本次 tag 指向的提交，未匹配到就继续轮询满 60s（新 run 在 API 注册有延迟，降级匹配等于没修），两个调用点（正式发布/repair）都传 git rev-parse HEAD
- 资源分组列表修订号锚定——对账竞态下列表停留旧数据根除——真机验证新增分组时暴露既有兜底盲区：启动对账是后台线程，前端挂载加载分组时对账可能未完成，对账完成的事件存在 WebView 丢弃竞态（resource-groups-changed 是单次事件），而修订号轮询首轮 seen=-1 只记录不重载——当首次实际拉取发生在对账 bump 之后，基线被污染为最新值，此后永远判定「未落后」，列表停留挂载时的旧索引（实测启动后新收录的 .bf 分组在已开窗口持续不出现）。修法：loadResourceGroups 数据落定后即锚定当前修订号（数据与修订号同步锚定），轮询 revision 变化即重载——无论事件是否丢失、对账先后，页面可见时 10s 内必然收敛到最新索引
- watch 收录记录补分组归属——外部移入文件按发现时间入库时 group_name 缺失恒空串——列表显示/过滤/计数按 resource_path 动态推导不受影响，但分组改名/移动按 group_name 匹配更新记录，空值让 watch 收录的记录在 DB 层不跟随分组变更（显示由动态推导兜底正确，且 relocate 的 UPDATE 带 group_name 会在下次目录变动自愈，存量影响极小）。修法：INSERT 补 group_name=resource_group_for_path 推导值，与启动/周期对账补录（sync）同口径；真机多维度验证中发现，全新文件收录实测 group_name 正确落库
- 收录判定矩阵测试字面量平台中立——Windows 反斜杠字面量在 Linux CI 全炸——发布 0.3.27 前推送触发 CI 首红（HEAD 0e543a8 的 test job Rust 测试 exit 101）：eb499e6 新增的 is_collectable_resource_file 判定矩阵用 r"D:\lib\..." 字面量断言，该函数按 path.components() 逐祖先段判 .copy-creator/.bf 等点段——Windows 上 \ 是分隔符段解析正常故本地全绿，Linux 上 \ 不是分隔符、整个字面量成单组件、祖先循环为空，!is_collectable 断言必炸（本批 Rust 提交此前从未推送、Linux 编译测试从未验证过）。修法：矩阵 12 处字面量改 r"D:/..."——std::path 在 Windows 同样把 / 解析为分隔符（组件解析等价、测试意图不变），Linux 上组件正确分段断言可验证；0.3.26 基线既有的 17 处同类字面量（path_within_any/is_recorded_file_path 段）实测 Linux 绿且其中 recorded_file_path 断言依赖 Windows 分隔符形态（一把梭替换后 Windows 即红一处实证），保持原样不动。Windows cargo 302 全绿实证收窄边界正确
- 收录判定矩阵字面量分隔符补齐归一——0.3.27 发版未打出的根因收尾——发布前推送 CI 连红两场（0e543a8 首红：eb499e6 矩阵用 r"D:\lib\..." 反斜杠字面量，Linux 上 \ 不是分隔符、.copy-creator 成不了祖先段，!is_collectable 断言必炸；3fefa81 修复只改了半截：12 处仅把第一段 r"D:\lib 换成 r"D:/lib，残留 r"D:/lib\.copy-creator\... 混合字面量，Windows 上 \ 仍是分隔符本地全绿，Linux 上 lib\.copy-creator\attachments\x.mp4 整体还是单组件，is_collectable_resource_file 按 path.components() 逐段判照样 true，tests.rs:932 断言原样再炸）。release.mjs preflight 要求 HEAD CI 绿，红着即拦——无发布提交、无 v0.3.27 tag、build.yml 未触发，故无 0.3.27 二进制。现把矩阵 12 处残留 \ 全部补成 /（std::path 在 Windows 同样解析 / 为分隔符，两边组件解析等价，Linux 上断言才真正验证意图：.copy-creator/.trash 祖先段全忽略、.bf 点目录仅放行音视频）。基线既有 r"D:\" 字面量（path_within_any/import/recorded 段）上轮 CI 实测 Linux 绿（298 过 1 挂，唯一红灯即本矩阵）保持原样。Windows test.cmd 全量 cargo 302 绿

### 文档
- 保存目标面板分组选择与命名交互原型（低保真可操作，用户已确认）——折叠树默认只列顶级分组 / 搜索命中平铺带父路径 / 保存成功清名分组保留记忆 / 记忆链路自动展开四个设计点的体验载体，实现提交引用此定案


## [0.3.26] - 2026-11-10

本版本主体为保存节点目标可视化配置：保存图像/视频/音频三族的产物可配置库内分组与保存基名（目标行 + 节点内嵌配置面板，配置纳入自动保存指纹、变更即重存旧文件保留），面板经「悬浮浮层→内嵌展开」两轮形态迭代（贴边翻转/防跳动/玻璃质感→节点一体展开，附 revealNode 视口守护与宽度守护），另含存量节点指纹兼容与模式互换对称入口。

### 功能
- 保存节点产物入库支持库内分组与基名——canvas_save_to_library 加 group_path/base_name 可选参数（多级分组自动建层、规范化拒绝路径穿越；基名留空沿用产物原名，同名加 (1) 序号不覆盖沿用库内惯例；指定任一详情时库内源也复制一份=另存语义），copy_into_library_root 泛化为 copy_into_library_at（库根路径行为不变，基名带点号时序号名不拆错），NodeMeta 三保存变体补 auto_group/auto_name serde default 兼容旧节点；Rust 测试三组（库根旧约定锚点/分组建层+基名+穿越拒绝/入库目标详情端到端）
- 保存节点目标行与配置浮层——库内分组/保存基名可视化配置——目标已设时等待/产物区下方加「分组 · 名称」目标行（名称空弱化显示默认原名、指定路径目标显示目录），点开浮层：名称输入（留空=产物原名，占位提示单张直接用/多张 -1/-2/同名 (1) 不覆盖）+ 分组树（get_resource_groups，未分组首行带计数、子级缩进）+ 指定路径模式目录提示与重选目录 + 恢复默认/确定；详情纳入自动保存指纹（saveFingerprintOf 产物+分组+基名），变更即对现有产物重存一份旧文件保留，管线经 saveBaseNameOf/saveDirFileNameOf 展开多张并传 groupPath/baseName；浮层挂在 fc-node-form 滚动容器外以 pc-node 为锚，打开期间宿主节点 z-index 抬升 70 防兄弟节点遮挡（实测发现），Esc/点外关闭；i18n zh/en 十四键、mock 补 canvas_save_to_library；前端新增 saveTarget 纯逻辑与浮层/目标行组件测试共 16 例，全量 454 绿 + typecheck 过 + 改动文件 eslint 绿；浏览器 mock 实测全链：设目标→目标行出现（ready 守卫解除生成解禁）→浮层配置 scripts/示例图→生成 4 张自动保存行保持→重开浮层值持久化→恢复默认行回退
- 保存目标面板宽度守护与分组树滚轮直滚——用户两点反馈——①节点尺寸不够显示选项时自动调整：面板理想宽 222（默认 250 节点的内容宽，按钮行 nowrap 实测单行下限），展开时节点逻辑宽不足 246 则走 commitLayout 自动加宽（与拖拽手柄同管道落库，只改 width 高度仍自适应，paint 前完成不闪窄帧；加宽持久保留收起不缩回）；比较用 offsetWidth 布局像素而非 getBoundingClientRect——视图缩放 ≠100% 时屏幕系会误判（54% 缩放实测修正）；面板 min-width 与节点内容宽逐像素校准（226/224 均比内容宽多 2px 被右缘裁切，实测收敛 222 归零）。②分组树包 WheelGate（现成滚轮隔离门，取媒浮层同款）：指针悬浮树上滚轮直滚列表不惊动画布缩放，实测树上 wheel 零冒泡到画布。测试补宽度守护窄加宽/足够宽不动/滚轮截留三例（offsetWidth getter mock 按类名区分），全量 461 绿 + typecheck 过
- 指定路径面板补「改用保存到资源库…」模式互换——深审补对称性遗漏——库目标面板有「改用指定路径…」，dir 面板却无反向入口（只能点绿点回二选一绕行）；现底部链接位作模式互换（库→弹选目录、dir→切回资源库），「重新选择目录」收进目录提示行尾内联链接（222px 面板三链接挤不下），孤儿键 savePopRePickDir 删除换 savePopUseLib/savePopRePickDirShort；测试更新 dir 用例断言并补切回资源库用例，全量 463 绿 + typecheck 过

### 修复
- 0.3.25 发版被 CI gate 的 lint 拦截——DetailWindow 的 episodeEntities useMemo 依赖 entityId，而 entityId 后续作为参数传入 ops.setImageBindings/setVoice 等未知实现方法，React Compiler 保守判其「may be modified later」，手写 memo 无法保留即报 preserve-manual-memoization 两条 error（构建并未启用 compiler，纯 lint 门禁拦截）。entityId 本身 useMemo 化（deps sourceKey/overview）后编译器认可 memo 产出的原始值不可变，其余代码零改动。本地门禁验证：lint 0 error / tsc 通过 / vitest 438 全过
- 新建窗口最小化成孤儿 + 快捷键唤起洗草稿——窗口创建 skip_taskbar(true)→false，打开期间任务栏有「新建」条目、最小化后可点击还原（径向菜单仍是 true，勿全局替换，windowChrome 测试钉住）；clipboard-create-show 监听按是否携带上下文分流：裸唤起（storage_mode 为空：全局快捷键/ctl 脚本/最小化还原）草稿与编辑态原样保留，仅同步主题、按当前保存位置刷新列表（镜像 ref 防闭包过期）、焦点回编辑器；带上下文唤起（剪切板页新建=database、资源分组新建=resource+分组）才 resetDraft+切上下文，防旧草稿误存进指定分组；保存成功照旧清空。integrationRegression 新增守卫测试钉住裸/带上下文分流语义。门禁：lint 0 error / tsc 通过 / vitest 439 全过 / cargo check 通过；真机验收：最小化-任务栏还原与快捷键唤回草稿保留均 OK
- 保存目标浮层视口自适应与节点质感——贴边不再弹出可视区外，标题行加 × 显式关闭——用户反馈节点靠画布下缘时浮层弹到窗口外看不见：打开/分组树加载后按「默认下方假设」推几何（宿主节点 rect + 浮层实高，间距/边距随视口缩放换算），下方溢出且上方放得下翻到节点上方（top 让位 bottom），两侧都不足 clamp 上移溢出量贴视口底，水平左右溢出各 clamp 回视口；浮层卡面改 .pc-node 同款玻璃配方（半透明 blur24 saturate1.8 + 白细边 + 内高光 + 顶部反光，亮暗两套同步 shared-chrome 单源，浮起件叠加更重外投影）；标题行右侧 × 关闭钮（另有 Esc/点外部）；测试新增 × 只关不写详情/贴底翻转 top 让位/上下都不足 clamp 贴底共 3 例（jsdom mock getBoundingClientRect 按类名注入几何），457 全绿 + typecheck 过；浏览器实测：节点拖至贴底后浮层整体翻到节点上方且完整落在画布视口内，玻璃质感与节点一致
- 保存目标浮层弹出位置跳动——分组树容器 max-height 改固定高——用户反馈浮层弹出位置一直在跳：分组数据异步加载前树容器被内容撑矮、到齐后变高，浮层总高两次不同导致位置推算两次结果不同（首帧下方矮位上屏、树到齐重推跳到新位），每次开关浮层重复一次；树容器改固定 168px（空态「暂无分组」居中占满），浮层总高从首帧起恒定、首帧 paint 前一次推算永久有效；推算 effect 同值保持引用（placement/shift 不变不再触发多余重渲染）。浏览器实测：连续三次开关浮层位置逐像素一致（166/113/207），打开瞬间与树到齐后位置一致（166.3/112.9/207.1）；typecheck 过、浮层测试 10/10 绿
- 保存指纹空详情保持旧格式——存量节点升级首刷冗余重存根除——整体回顾审查发现：指纹改版（join→JSON 含详情）对已保存过的存量节点必然不匹配，升级后首次打开画布每个已设目标的保存节点都会对现有产物冗余重存一份（库内多出 (1) 副本）；现分组/基名双空时指纹逐字保持改版前 join("\n") 格式（存量节点升级零重存），任一详情非空走 JSON 格式（设详情仍正确触发重存；恢复默认后与最初无详情保存匹配不补存，旧文件保留原则一致）。补兼容用例（空详情逐字一致/任一非空走新格式），全量 462 绿

### 重构
- 保存目标配置浮层改节点内嵌面板——展开/收起替代悬浮弹层（用户定案「从节点扩展出来，确定后收起，不显乱」）——点目标行面板在节点内目标行下方展开（内嵌层样式：半透明底+细边+节点玻璃同源质感，树固定 132px 高度首帧恒定），确定/×/Esc/点节点外收起，节点高度随之复原，画布永不被遮挡；浮层期整套视口推算（翻转/clamp/缩放换算）随内嵌化删除，宿主节点展开期 z-index 抬升保留；新增 services.revealNode（FreeCanvas 一次性请求模式，DOM 实测节点矩形、溢出才最小位移夹回，不脉冲不居中——与合集 locateNode 的脉冲居中语义区分）守护贴底节点展开后确定按钮被推出视口的问题，实测贴底展开自动平移后节点完整可见；面板操作行按钮 nowrap 防窄面板折行（实测发现）；测试迁移 saveTargetPanel（去翻转/clamp 用例，新增 Esc 收起/点外收起分域/toggle 展开收起/确定闭环四类），全量 458 绿 + typecheck + eslint 过；浏览器实测：展开面板一体感与节点一致、贴底 reveal 夹回、确定后节点恢复原高且目标行更新

### 工程
- 发布流程一条命令化——release.mjs 升级为三模式（发布/--check 校验/--repair 修复），发布前强制校验工作区干净/main 分支/与远端同步/tag 未占用/HEAD CI 已绿（gh 查询，不可用降级警告，0.3.25 顶着红灯打 tag 白等一场 gate 的教训）；推送改显式 main+tag 两条命令（脚本打的轻量 tag 不被 push --follow-tags 覆盖，历史上靠手工补推）；推送后 gh run watch 盯到出结果，失败直接给 --repair 指引；--repair 带防呆——已有产物的 Release 拒绝移 tag 防孤儿；build.yml gate 头部加 tag 与 package.json 版本一致性秒级校验（仅 tag 触发）；CHANGELOG 头部润色指引改为可发布后补交


## [0.3.25] - 2026-11-09

本版本主体为工程视图节点化收官与实体详情窗体系重做：工程画布整体迁上自由画布节点基座（几何层 ctx 化、六口连线/挂靠语义、详情窗三段式重做、外围件迁入、旧实现退役），实体详情窗建立「当前/全部」双视角与形象卡方案 A（每图独立绑定 + 节点多选挂载），「全部」视角最终收敛为全窗唯一归并并标注引用节点；另含画布媒体「等比精确盒」黑边根除准则、生图尺寸清单全量放开、AI 渠道故障恢复、资源详情页「刷新」按钮与一批真机验收修复。

### 功能

- 工程视图节点化收官（阶段 A–E）——工程画布整体迁上自由画布节点基座：几何层数据源 ctx 化（默认实现=现行为）、工程 8 类节点注册与渲染移植（scope free/project/both 作用域互斥）、连线语义接入（六口按数据类型匹配/唯一来源顶掉/组认领线/按集暂存线/成片输出线）、详情窗重做（三段式骨架/30 张一批懒加载/批量挂靠多选/占位两级装入/角色音色字段）、外围件迁入新壳（场景框/缺项条/集信息卡/新建栏/表单弹窗/空集工作流种子）；旧 ProjectCanvas 九文件退役删除、死样式 65 块与 i18n 孤儿键 50 条清理；节点 chrome 玻璃化与连线色表对齐自由画布，两画布风格统一（质感配方上提 shared-chrome.css 单源）
- 详情窗形象卡方案 A——一张图对应一份数据：每张形象图各自绑定名称/音色/人设/提示词/时段（角色=音色+人设+提示词、场景=时段+描述+提示词、道具=描述+提示词），未绑定回退实体级默认，白卡胶囊「跟随/独立」两段切换；三库参考图集多张化（reference_paths JSON 数组，旧单张 ref_path 自动并入展示首图），添加形象弹对应库面板选条目（名称/人设/提示词等资料自动带入为独立绑定），画布节点预览定框虚影保比例
- 详情窗「当前/全部」双视角与节点多选挂载——当前=本节点选用形象集（按集 nodeFaces 按节点记忆，头像/主图恒兜底首张），添加弹标准库面板、点选双写（图收进实体列表 + 挂上本节点，已在列表只补挂载），每张选用卡带「移出本节点」只动节点集合；全部=本集挂接的该类实体分组陈列（组头=实体名+张数+独立添加钮，组内编辑写入所属实体跨集生效）；节点预览图跟随挂载集首张（同角色多实例各挂各的），库级删图级联撤下节点挂载，「设为头像」仍是全局换脸，与节点级挂载分工
- 详情窗「全部」视角全窗唯一归并——同一素材整个「全部」只在首个含它的实体组陈列一份（组内脏数据重复与跨组重复一并消除，库数据不重写），卡上「挂载 N」徽标悬浮列引用节点（节点 key 解析实体名）+「也在 X」跨实体归属标注，组头/段头计数与实际陈列一致
- AI 渠道故障可见性与手动恢复——限流冷却橙点+每秒倒计时、自动停用红点、「恢复」按钮一键清停用/错误/冷却三态，调度报错细分（全冷却/全停用/混合各自明示），单次超时不再锁渠道 5 分钟，测速成功同时清冷却
- 画布撤销补重做（Ctrl+Y / Ctrl+Shift+Z）——撤销⇄重做双向往返一致，create 动作补节点快照，新动作入栈清空重做栈（线性历史惯例）
- 工程剧本/提示词纸片删除后 Ctrl+Z 可恢复——文件关联随节点 metadata 入撤销快照带回
- 节点选择框升级——键盘 ↑↓ 循环选择/回车建节点（与指针点击同落点语义）/ESC 关闭、白玻璃精修（亮暗双主题渐变描边/三层投影/分组标题吸顶）、建节点菜单极简一笔画线形图标、搜索框输入法组合守卫
- 合集成员行点击追踪源节点——边缘脉冲闪烁定位 + 源节点不完整可见时平移居中（缩放不动），同节点可连点重触发，拖拽排序不误触发
- 图像生成尺寸清单统一全量——10 项清单（auto + 7 种比例 1K + 16:9/9:16 的 2K），条目比例主文案 + 档位角标 + 真实宽高比形状示意小框，取值展示比例为主、分辨率为尾注；落库统一显式像素（Gemini 最近比例归档），旧值经 legacyValues 兼容
- 资源详情页顶栏「刷新」按钮——重读正文同步本应用其他入口或外部程序的修改（库内纯文本重查记录、文件承载重读全文、失败回退截断预览兼作重试入口），编辑态与历史版本预览态隐藏
- 片段窗输入一图一卡——实体全量图集逐张成卡（与实体窗参考图集同语义）、组逐成员逐张成卡，横滑条带陈列全部（竖向滚轮映射横向滚动），删除弱化为悬浮图标+确认框；点卡跳对应详情窗，窗内跳转带回返回键（「跳过去也要跳回来」）
- 片段产出挂接入口——详情窗钉底「挂产出」开素材选择浮层；成片输出节点双击开详情窗；镜头卡双击挂靠接线（补上漏接的节点入口）
- 资源选择浮层加宽加高——面板 780→960、缩略图 88×64（修复基块 64×48 被三库面板同类名覆盖的历史级联事故）、行距与播放角标同步放大
- 画布空态守护——列表有画布但选中态悬空/重启丢失时自动打开最近画布，不再误显「还没有画布」诱导重复新建积压

### 修复

- 详情窗目标与状态守卫系列——实体被删自动关窗、转正后已开窗重定向主剧本、切集清窗清返回栈、装入切集竞态守卫、工作流种子切集竞态守卫（跨集 offset 污染根除）、nodefaces 脏数据形状防御
- 工程装入链路根除系列——资料节点位置钉住（非拖动绝不移动：首现钉住+占位位置转交+merge 读改写+自愈铁闸四层）、占位转正实例模型（同实体允许多实例，重复装入不再消失/合并）、概览补 character_ids 字段（装入自动连线根除）、首装入前僵尸线清场、成片输入口与连线错位对齐、工程节点默认尺寸统一 208
- 画布媒体黑边根除——「等比精确盒」定为画布媒体唯一准则（组件只写实测几何变量、呈现形态一律 CSS 消费、媒体预览不得自备底色）：加载/预览/保存图像三处、视频工具五节点、节点拉伸态、监视器去框化全量落地，任意拉伸媒体只放大、留白透出节点表面永无黑边
- 视频工具系列——Windows 选片/执行闪终端（CREATE_NO_WINDOW）、横版视频侧栏挤压根除、首帧/尾帧已载视频无法叉掉换片（未执行/失败/完成三态全覆盖）、执行瞬间视频重挂白闪（媒体盒单实例零重建）、执行完平移卡几秒（抽帧产物 PNG→JPEG 高画质 + img 异步解码双管）
- 生成链路——多张生成必现请求超时（默认超时 60→300s 适配生图量级）、参数行悬浮说明系列（遮挡邻行改卡侧胶囊/贴控件距离/全胶囊圆角/WebView2 backdrop-filter 方角伪影根除）、张数步进器与下拉钮几何统一、尺寸取值态比例角标被箭头遮挡（级联特异性失效）
- 画布手势——刚画连线快速断线失灵（乐观 id 换代窗口按行参数兜底）、删除路径残留根治（暂存线/位置记忆清理+孤儿暂存线自愈扫描）、双击判定阈值 500→600ms（慢双击失手）
- 三处输入框补输入法组合守卫——节点选择框搜索/画布重命名/便签编辑的组合态 Enter 误触发（误建节点/误提交/误退出）
- 加载节点盘选本地文件预览 404 根治——授权清单持久化（settings 表 FIFO 上限 500）+ 路径形态归一（\\?\ 前缀剥除与反斜杠归一，登记/落库/查找同形态）+ 启动按已引用路径自愈补登记 + 404 落原因日志 + 图像加载失败可见占位
- 详情窗实测 P1–P3 全清——工程浮层被详情窗遮挡根治（四族浮层统一 portal 到 body，层规一揽子明确）、浮层选完即关、参考图展示还原旧卡片网格形态并改自然比例、切换钮主题配色、场景主图卡禁移出、默认区标签按类区分、折叠钮 tofu 方框换 SVG、亮暗主题对比度、「添加形象」按钮中性化、角色库「未关联」徽标改「出场 0 集」
- 画布健壮性杂修——节点选择框 ESC 键帽纯装饰化、MediaPlayback CSS 自定义属性类型断言、i18n 键命名空间归位、detailWindow 测试夹具补 canvas_w 字段（HEAD typecheck 红）
- 资源详情页窄视口动作行放不下换行——「刷新」加入后五按钮在 480px 最窄窗口溢出视口（「删除」不可见），≤560px 断点动作行补 flex-wrap 换行承接

### 重构

- 画布平移/缩放与 React 渲染解耦——手势期 transform 直写不进渲染（实时视口逐帧直写 DOM + 提交版一次性 setState 喂渲染层），中键平移逐帧全树重渲染根除，节点与媒体再多不掉帧
- 退役旧工程画布实现——ProjectCanvas.tsx 与全目录删除，在用引擎与图层迁入 ProjectShell/ 改内部互引；节点化复查收尾（旧详情弹窗 173 行、死样式、失效 fork 指引清理）
- 连线流动光点与箭头——真机验证后撤下（用户定案无增益），退回静态色线；玻璃 chrome 与媒体色对齐保留
- 建节点菜单图标极简线形化——7 枚一笔画几何线形对位替换（首帧/尾帧/抽帧/转GIF/抽音轨/保存/预览等族）

### 工程

- 浏览器 mock 验证基建三处——画布三表持久化镜像 localStorage（对齐真实后端 SQLite 语义）、get_all_settings 全量缺省表（消 settingsStore 每分钟刷屏 TypeError）、图片缩略图真字节（http 路径 fetch 转 base64，选择浮层/列表真预览）
- mock 短片改 9:16 竖版——与时间轴轨道声明一致，浏览器端可复现用户真机竖版场景

### 文档

- 工程视图节点化可执行实施计划 v3——接口设计（几何层 CanvasDataCtx/工程 provider 语义映射）、两作用域互斥定案、五阶段文件级分解、终验矩阵与回退策略；实施完成标注（A–E 各阶段提交号与实机视觉模拟矩阵结果）及复查收尾补记

## [0.3.23] - 2026-11-04

本版本主体为画布域大文件拆分收官：自由画布节点基座化（21+1 种节点全部长在声明式注册表基座上）、双画布引擎/渲染分层、样式与 Rust/mock 同标准拆分——画布域全部源文件收敛至 ≤800 行（组合层 437/857 行），并以编译期行数守卫防回潮；另含统一自研媒体播放条与一批真机验收修复。

### 修复

- 画布媒体选片三入口按节点类型过滤——资源库浮层新增 kindFilter（图像节点只见图片、视频工具只见视频、音频节点只见音频，空态与导入拦截点名类型）；本地选片对话框传扩展名过滤器并在返回后二次校验兜底（对话框「所有文件」可绕过 filter）；OS 拖入与两入口共用同一份扩展名清单，杜绝图像节点选到视频只得空白格的错配
- 保存节点产物盒按类型分流——此前一律 <img> 渲染，音频/视频产物解码失败成空白盒（产物到位无任何视觉反馈）；图像维持缩略图，音频/视频改走可播放播放器并保留落袋动效，多产物格出类型图标占位
- 视频工具监视器随视频真实宽高比自适应——抽帧/转GIF/抽音轨原为 16:9 固定窗，竖版视频被缩成中间一条；改用后端时间轴实测宽高内联 aspect-ratio 动态覆盖（未回传前回退 16:9），完成态产物帧容器同比例跟随；用户拖过尺寸手柄的节点保持接管布局（画面 contain 不变形）
- 统一播放条视觉审查两处——画布按钮 reset 的 :where 选择器被 .pc-root 前缀抬高特异性，统一播放条紫钮底色/白图标被压成透明/继承暗色（整个选择器移入 :where 兑现真零优先级，工程画布按钮视觉无回归）；视频工具监视器补 MediaPlayback 同语适配规则（画面吃满、播放条悬浮下沿）
- 画布媒体一律不自动播放（用户定案）——媒体挂载/节点重挂（含切画布）不再未经点击开播；加载/预览/首尾帧等依赖默认值的接入点一次全关，播放只由点击触发，真机验收切画布后零自动播放
- 视频尾帧抽取真尾帧——旧命令 -sseof -0.5 + 单帧实为「结尾前半秒的第一帧」（红/绿/蓝分段实验实证抽出绿帧），改末尾 1s 反向寻址、无帧数上限逐帧覆盖写至流结束（窗口 ≥ 一帧间隔覆盖低至 1fps 源，实测 1080p30 全程 0.2s、4K60 0.8s）；任意抽帧播放头贴轨道末端时退回真尾帧兜底，不再误报「视频可能没有视频轨」；真机分段色 6 用例像素全对
- 时间轴缓存临时目录跨视频全局回收——陈旧 .tmp- 清理原只匹配当前视频哈希前缀，其他视频中断遗留的临时目录永远无人回收（实测积压 46 个跨视频目录）；改为匹配 strip-* 内任意 .tmp- 目录并挪到缓存命中判断之前，真机 46→0、活跃生成目录不受影响
- 组框下缘穿帮——成员包围盒实测尺寸优先：height=null 自动高度节点的兜底高只影响 bottom 计算，向上/左/右扩展正常、唯独向下拖成员跑出组框（实测高接近兜底的节点不穿帮）；改 nodeMetrics 实测优先、未实测首帧回退 store 尺寸，浏览器四方向拖拽与底缘定义成员下拖实测框实时跟随（+60/+60）节点恒在内
- 视频工具两处徽标重叠——音轨完成态「MP3 音频」徽标与悬浮播放条同域叠渲染，徽标抬到播放条上方（GIF/抽帧完成态无播放条不受影响）；时间轴选区时长徽标 top:-19 探出条带压住「重新抽取」按钮，选区模式预留等高空间，单针模式布局不变
- 画布视频预览黑边——ratioFit 按视频真实比例收敛元素盒（宽度 min(容器宽, 330px×比例) + aspect-ratio 锁定，元素盒恒等于视频盒，contain 不再产生黑边），加载/预览/保存视频三接入点启用，横屏满宽、竖屏按高度帽收敛居中，任意尺寸零黑边
- 迷你地图内层缩略画布补与外框同心的圆角——svg 圆角 = 玻璃外框 13px − padding 5px = 8px，视口矩形 rx 2→4 与外框圆角语言一致（自由/工程两画布同步）
- 浏览器 mock 验收环境三处——种子节点重叠错开；建节点 canvas-changed 事件与 store 本地 push 竞态去重（一次点击产生两条同 id 节点）；种子连线 to_port 对齐节点口 id（摘线/顶掉匹配不到该线）
- 架构守卫三处静默失效——规则 27 前端 walk 误用仓库根相对路径拼 frontRoot（src/src 不存在被 catch 吞掉，行数守卫从未生效；改 frontRoot 相对路径并以 1007 行探针验证红/绿）；规则 27 Rust 覆盖扩为 ai/ 与 db/canvas/ 目录全部 .rs（原仅列 4 文件）；规则 24 CSS content 扫描改递归，覆盖拆分后的 canvas/project 子目录

### 重构

- 画布节点基座化——22 种节点类型的端口矩阵/主题色/尺寸表/菜单分组/选片白名单/拖入扩展名内聚为 nodes/ 各 def 文件的声明式注册表（Record<CanvasNodeType,NodeDefinition> 形状即注册完整性守卫）；外壳 chrome 上收 NodeShell 基座（note 差异参数化，DOM 契约 data-key/pc-port/pc-resize 保真）；上游聚合/生成前提/便签编辑/节点错误下沉查询与服务层；预览/保存（含自动保存管线）/合集（含 dnd-kit 同款拖拽排序）/加载/生成占位/图像生成（含流光相位机编排）/视频工具五节点（含时间轴运行时）/便签十二族渲染与运行时逐族迁入自持模块；OS 拖入/批量白名单/撤销恢复归一改查注册表，NodeProps 与服务 API 面收紧——21+1 种节点全部长在基座上，新增节点 = 写一个 def + registry 登记 + Rust serde 变体 + i18n 两条，FreeCanvas 4737→437 行
- 自由画布引擎/渲染分层——手势状态类型与连线几何纯函数上移 engine/（fork 自 ProjectCanvas 的对齐点不变）；视口/节点实测/撤销删除/复制粘贴/手势会话/键盘/OS 拖入八个 hooks；连线/切痕/分组框/节点层/建节点菜单/迷你地图/浮层集合各渲染层；均零改动搬运，浏览器手势链路 20 项验收全过（拖动/撤销/框选/摘线放回/接回/切线/粘贴/打组/迷你地图等）
- 工程画布同法分层——模块层（types/layout/colors/TextPaperBody）+ engine 九 hooks（手势引擎/数据层/组操作/视口与详情/端口语义/节点实测/删除键盘/详情动作/工作流种子）+ layers 九组件（chrome/场景框/连线/镜头卡/资料层/杂项节点/浮条菜单/对话框/详情窗），全部组件体零改动搬移、deps 解构注入，ProjectCanvas 5944→857 行；工作流种子真机 28 集验证、拖动落库/切集恢复/摘线放回闭环 CDP 实测
- 样式按原分区拆分——canvas.css → styles/canvas/ 六文件、project.css → styles/project/ 六文件，拼接切片与原文件逐字节一致、App.tsx 按原级联顺序引入，亮暗双主题浏览器截图核对无差异
- Rust 同标准拆分——ai.rs（1904 行）→ ai/ 七模块（尺寸映射/OpenAI 协议/Gemini 协议/调度/上游收集/取消 + 编排与命令 mod，单测按主题随迁）；db/canvas.rs（1184 行）→ meta（NodeMeta serde 25 变体与宽松解析）/store（内层 CRUD）/mod（schema + 命令薄壳）三模块；实现段除可见性标注外逐字一致，cargo test 281 全过
- 浏览器 mock 拆分——tauriMock.ts（1330 行）→ mock/db（类型+内存库种子）/mock/media（媒体合成与 AI 生成模拟）/tauriMock（命令分派装配）三文件，单向依赖无循环，浏览器冒烟全过
- 画布媒体播放统一自研播放条——新增 MediaPlayback（一套控件逻辑驱动 audio/video：紫色播放钮+可拖进度+时间码+音量滑条+失败兜底「在系统播放器打开」），替换画布全部 WebView 原生控件与 AudioMiniPlayer 共 8 处（预览/保存盒/加载节点/首尾帧与视频工具监视器/抽音轨试听）；监视器时间轴联动（程序 seek + 播放头回写）经组件透传保持，进度/音量滑轨以 button 承载不与画布手势冲突

### 工程

- architectureGuard 新增规则 27 画布域行数守卫——CanvasPage/**、ProjectCanvas/**、styles/canvas|project/**、dev/mock/**、tauriMock.ts 与 Rust ai/db canvas 模块上限 1000 行（拆分目标 700-800），超限即红强制过评审；useGestures（窗口级手势单 effect，fork 对齐区）显式豁免
- 浏览器 mock 验证基建补齐——资源库补图片/音频文件；canvas 域增删改命令补 canvas-changed 事件对齐真实后端语义

### 文档

- README 开发指南补「画布架构与新增节点」——画布域行数守卫（规则 27）、nodes/ 编译期注册基座与 engine/layers 分层说明、新增节点三步（类型 + def + registry 登记）、fork 对齐约定；项目结构补画布目录注记

### 其他

- 打磨：生成节点结果主图去按钮痕迹——主图为纯展示（开大图走下游预览/保存节点），删除死代码按钮样式与手型光标

## [0.3.22] - 2026-11-02

本版本主体为画布区从零到全量落地（自由画布 + AI 生图 + 渠道调度 + 视频工具）。

### 功能
- 画布区从零建成——canvases/canvas_nodes/canvas_connections 三表数据层（serde 严格分型 + Rust 测试 8 例）、图谱 store（幂等订阅/视口防抖落盘）、侧栏第四顶级区（画布库条/新建/重命名/删除确认）、FreeCanvas 自由画布（引擎件零改动搬运，连线子系统按节点级重写：拖线建连/摘线换目标/空白弹菜单接回/切线）
- 节点体系 v2——生成/加载/输出三类链路 + 类型化端口，生成参数与输入全部内联到节点体（ComfyUI 式，右侧属性栏移除）；文本黄/图像蓝/视频紫/音频绿媒体类型色；节点操作图标化 + NodeHint 悬浮说明全覆盖
- AI 生图——reqwest 双协议（OpenAI generations/edits multipart + Gemini generateContent 并发多请求）逐张回传/取消/产物落库；设置页 AI 渠道管理（ai_channels 表、拖拽排序、四策略调度、故障停用与限流冷却、失败转移、测速按真实最小生图请求计耗时）
- 生成节点——等待「流光」动效定稿（参数收合/渐密/融合扩散谢幕/两态直切落格）、完成态主图大图 + 横滑胶片条 + 重新生成胶囊、空画布一键示例工作流、Ctrl+C/V/A 复制粘贴全选、OS 拖入图片/视频/音频自动建节点、多选批量生成队列
- 保存节点——预设目标自动保存管线（资源库/指定路径二选一，产物自动落盘）；多图可看：+N 角标即单图/缩略图格切换开关，点小图看那张、再点角标回选，格子限高 330 内滚、悬停提亮、键盘可达
- 视频抽帧与视频工具节点——视频抽帧/转 GIF/抽音轨三件套（ffmpeg）：监视器预览 + 还原画面内容的胶片带时间轴（4 帧/秒整段重抽，播放头/选区手势免疫画布缩放）、GIF palettegen 两遍 12fps、MP3/AAC 音轨、缩略图时间轴哈希缓存；视频首帧/尾帧节点进图片出
- 合集节点——图像/文本/视频三类多线汇入、dnd-kit 同款拖拽排序（抓取浮起/让位过渡/零跳变落位）
- 资源选择浮层多级分组树——全部/未分组/多级分组含子级计数，画布加载/抽帧、工程挂靠等 5 处调用方一并受益
- 设置页升级为左分类导航七页（通用/快捷键/剪切板/径向菜单/画布/存储/备份），画布页含渠道管理与生成默认值
- 建立 ui/ 控件基准目录（Toggle/Segmented 等），全部设置页与资源侧栏接入统一控件与中性语言（蓝色只作交互反馈色）
- 杂项——资源批量选择 Delete 删除、径向菜单 Shift+点击取消加选、主窗口默认 1440×900、窗口拖入按扩展名建对应节点、加载入口「溜走」收合动效

### 修复
- 生成链路——gen_image 被旧 image 类型硬校验拒成「只有图片节点可以生成」；网络失败提示只有「error sending request」一句废话（reqwest source 链展开真实原因）；渠道测速命令级失败静默吞掉（写 lastError 见红点）；取消路径等待谢幕卡死；切画布丢后台生成进度且可对同节点并发重复计费
- 流光——光团群三层结构拍扁致 CSS 渐变规则匹配不到、从未绘制（「渐密」不可见）；密度轴纯按回传进度单张无中间值（加 30s 时间保底轴）；完成先闪一帧再跳完成态（两态直切）；WebView2 遮挡误判挂起整族节流豁免（保留作保险）
- 保存节点——产物到位后目标状态点退场（有图不挂绿点）；失败红叉被 overflow 裁掉一半；+N 角标按钮化后字体退回 UA 默认
- 视频工具——时间轴缩略图缓存写向未落位目录必然失败；无法移除已选视频；播放头/手柄点一下松手后跟着鼠标走（指针捕获被画布手势夺走，手势排除清单补轨道）；选区中段平移失效（命中测试依赖不可命中元素改纯几何）；GIF 未拖选区时徽标显示整段与兜底 3s 自相矛盾；AudioMiniPlayer 在 setState updater 读合成事件致整树崩溃；抽帧进度条拖动所见非所得（draft 不落 metadata）+ 坏视频重试风暴
- 画布健壮性——两画布键盘监听跨页泄漏（隐藏面板隔着 Delete 删节点）；画布设置空态类名与无线画布同名冲突劫持成透明拦截层；主窗口「凭空消失」看门狗（合成层死亡自愈）+ 根级 ErrorBoundary 兜底；NODE_MIN_SIZE 缺抽帧节点条目拖手柄抛 TypeError；窗口异常小尺寸落库致每次启动挤成一团
- 合集拖拽系列根治——纯几何槽位判定/世界坐标换算/落位残值清理
- 界面杂修——生成按钮塌缩、参数收合容器吞卡片下边缘、加载文本矮节点裁输入框、确认框文案层级、空态排版等

### 重构
- 画布区 fork 工程画布基座（引擎零改动）；旧 AI 生图设置分区移除并入画布设置页
- 设置页精确订阅（useShallow）与 ui/ 基准控件全量接入；settings.css 退役类清理
- 生图参数与输入内联节点体（属性栏移除）

### 工程
- 发布构建接入 ffmpeg 放置步骤——Windows 用 BtbN LGPL 构建、Linux 用 apt 版，成品自包含抽帧引擎（二进制不进 git）
- 浏览器验证基建——mock 接通生图/时间轴/GIF/音轨命令与事件回传、8 秒测试视频、拖放测试钩子
- 漏提交修复——settingsStore.ts 与 AudioMiniPlayer 组件补入库；.gitignore 补根 node_modules
- 排查辅助——开发期渲染冻结探针与 CDP 调试端口（已随排查结束摘除）

### 文档
- 画布区方案 v2 与决策记录 13–21（节点体系/媒体色/组合框/动效/保存管线/设置页等定案全记录）；README 补画布区功能章节

### 其他
- 测试与守卫——settings.css/canvas.css/ui.css 全局类名隔离防线、控件基准架构守卫、确认弹窗两段式文案守卫（15 处确认文案统一 10px 小字）、渠道纯函数与时间轴/filmstripCells 单测等

## [0.3.21] - 2026-10-31

### 功能
- 混合批量粘贴命令 paste_mixed——一次剪贴板事务同时写入文件列表与合并文本
- 径向菜单多选粘贴支持任意格式组合——分类归并替代纯文本/纯文件二选一
- 混合多选粘贴改为串行两贴——文件列表与合并文本先后落地
- 混合选区拖拽放行文件子集 + 混合粘贴接入串行两贴
- 分组与类型筛选 chip 行统一为分段槽风格——浅灰槽+选中白卡浮起
- 按钮家族统一分段语言——主按钮浮起白卡、次级软灰无边框、搜索框对齐 32px
- 页面级动作按钮统一浮起白卡——回收站/资源库设置/选择/显示更多
- 风格统一收尾——侧栏/设置页/工程视图栏/新建窗口的分段与主按钮接入共享令牌
- 画布提示词纸片节点——双击从提示词库选一条，替换错建的素材占位
- 批量选择条动作按钮统一浮起白卡——删除以红字保留危险语义
- 终扫收尾——画布详情窗/对话框主按钮/版本还原/缺失条/查找替换执行键统一浮起白卡
- 管理分组行内动作钮与详情页删除键统一浮起白卡
- 片段输入口拆出独立剧本口——六口分色，兼容分三档
- 新建集默认模板改为连线完整的双片段工作流
- 拖线悬停的落点输入口点亮放大——摘线换口与新连线同款光圈
- 摘线到空白的菜单取消（Esc/点空白）改为整组断线——不放回原口
- 剧集树库入口滚动下限——随集数逐级下落、钳于栏底，无透行无跳变
- 片段连线表新增 owner_key 线归属——同一实体多组认领时各线可归到名下组
- 片段资料口唯一来源顶掉语义——新来源落上即断开旧线，不再拒绝
- 初始节点模板改为两排阵型——每片段一组占位贴片排布

### 修复
- 串行两贴在注入间补消化等待，防 Linux 剪贴板竞态
- 摘线拖到占位节点换源静默失效——nodeKeyParts 不认占位 key
- 双击占位装入实体后组节点消失——组员自愈误用集级列表判生死
- 新建/选择按钮白卡常态隐形——phrase-add-btn 漏设常态投影，悬停才浮现
- 摘线拖到其他片段换目标＋出生锚点重挂空档
- 摘线同片段换口——拖到同一片段的另一个输入口也能换接
- 提示词纸片暂存线不渲染——boxOf/sizeOfNode 漏处理 prompt key
- 模板占位改为每片段一条横向占位带——彻底排开不重叠
- 摘线换口无类型校验——剧本线可接到角色/场景/道具口；摘线甩空白菜单按原口兼容过滤
- 连线吸附按估算行位取近口——光标下的口常输给邻口，改用实测行位
- 摘线拖动双输入口同亮——亮口统一由 wirePortHoverRef 记账，拖回原口按放回点亮
- 资料组成员可跨节点复用（解除组间互斥）＋装入后节点不再消失
- 连线表 UNIQUE 约束扩到 owner_key——同实体多组认领时第二组落线不再被静默吞掉
- 连线表重建迁移期间临时关闭外键——历史孤儿行不再阻断启动
- 整体审查三处边角——转正合并顶掉、反拖自动接线护栏、菜单指针捕获
- 资料节点输出口与连线对齐片段口类型色——角色粉/场景绿/道具橙
- 模板首组上排越出世界顶边距——片段起点下移一个卡高
- 模板组间距被起点下限吃掉——上一组下排与下一组上排叠压
- 摘线收尾的无库身份转接排除成片——成片无输出口不可作线的来源（防御）

### 重构
- 清理分段槽改造后的死样式——chevron 残留暗色规则与标签主按钮旧覆盖
- 移除画布素材节点——占位/散件/相关交互整体退场，存量一次性清理

### 工程
- 发布门禁补 Windows 编译检查与 lib 测试 job

### 文档
- 画布区方案——复用工程画布基座、Rust 全转发生图、产物落资源库闭环


## [0.3.20] - 2026-10-29

### 功能
- 工程数据层——AI 视频制作域 12 张表与全套 CRUD 命令（工程阶段 1/6）
- 资源页工程视图骨架——文件/工程视图切换、剧集树与集工作台（工程阶段 2/6）
- 全局三库与集关联角色——角色/场景/道具面板、图文同屏卡（工程阶段 3/6）
- 场景与镜头结构层——集工作台场景板、镜头卡、出镜多选（工程阶段 4a/6）
- 素材挂接与文件路径联动——资源库文件挂进工程、改名移动自动跟随（工程阶段 4b/6）
- 提示词库与生成溯源——即点即复制、素材溯源链、跨视图定位（工程阶段 5/6）
- 工程搜索、跨视图定位直达与文档收尾（工程阶段 6/6，收尾）
- 工程库一致性工作流扩展——镜头状态/景别运镜时长/生成参数/音频用途/角色参考图集/集完成度聚合。对比成熟 AI 视频工作流项目后补齐六项 schema 缺口：project_shots 加 status/camera/duration（镜头板表单可标注待生成/已生成/已废弃与景别运镜时长，行内状态 chip 区分）、project_assets 加 gen_params/audio_role（素材浮层记录模型/seed/分辨率与音频用途，仅音频类显示）、project_characters 加 reference_paths（三库面板参考图集增删与缩略图列表、卡片徽标计数）、project_list_episodes 聚合 done_shot_count（集树完成度徽标）。新库 schema 同步建列，旧库由 ensure_column 六项幂等补齐（新增旧库升级一致性测试）；领域常量 SHOT_STATUSES/AUDIO_ROLES 与容错解析入 projectView，store/UI/i18n（中英）同步。验证：Rust 230 测全过、前端 313 测全过、lint 0 error、typecheck 干净、build 成功
- 工程库健壮性批次（审查 P2 六项）。集列表与集工作台聚合去掉 N+1——镜头统计/出场角色/出镜道具/素材改为按剧或集各一次批量查回再分组（查询量与集数镜头数解耦，行为与排序不变）；工程搜索在名称之外覆盖描述正文（剧备注、角色/场景/道具 bio，搜索体提取 project_search_inner 便于直测，新增 bio 命中测试）；素材浮层溯源软引用失效时显示「已失效（原记录已删除）」占位而非静默丢值；角色头像/三库卡片缩略图 ResourceImage 传 updated_at 版本参数，同名文件更新后缓存即时刷新；提示词库新增「存为快捷输入」（统一收入「工程提示词」分组，无则自动建，复用 phraseStore 既有命令）；六处删除确认文案补「该操作不可撤销」。验证：Rust 231 测全过、前端 313 测全过、lint 0 error、typecheck 干净、build 成功
- 剧改名接线 + 死命令清理（命令覆盖盘点成果）。盘点 45 个工程命令的前端真实调用，四条零调用：list_scenes/list_shots/list_assets 是集工作台聚合上线前的工作方式，实现与注册一并删除（与 P0 删 get_asset_by_path 同惯例）；update_show 只写 note 且 UI 无备注编辑入口，删除并在原位留注释（改名走 rename_show）。真正的缺口是剧改名：后端 project_rename_show 与 store.renameShow 均已就绪却无任何 UI 入口，剧建错名只能删除重建并级联丢失全部集/场景/镜头。剧选择器菜单新增「重命名剧」（预填当前名、Enter 确认、同名自动跳过），复用新建剧对话框模式。顺带修复本轮引入的 TDZ：renameOpen 的 useEffect 引用了其后声明的 currentShow（测试抓到 Cannot access before initialization），移至声明之后。验证：Rust 233 测全过、前端 315 测全过（新增 renameShow 路由断言）、lint 0/0、typecheck、build 全绿
- 挂靠选择器支持从电脑导入并挂靠——库外文件（如 AI 工具输出目录里的素材）不再需要先手动搬进资源库。选择器浮层底部新增固定入口「从电脑导入并挂靠」（列表滚动区之外，大库列表不影响可达），点击弹系统文件框（复用 select_resource_trace_file 通道），选中后一条龙自动完成：复制进库根「未分组」（重名自动加「 (n)」序号，与追溯重链/回收站恢复同约定；复制非移动，原文件保留）→ watcher 同款登记资源记录并 bump 修订号（文件视图心跳即时感知）→ 落工程档案（file_path UNIQUE upsert，重复导入改归属）。已在库内的路径不复制直接挂靠（容错）。边界：文件框取消静默无动作；导入失败在按钮下方红字提示且浮层不关；导入中按钮禁用。顺带修类型诚实度：project_link_asset / project_import_asset 即时返回补 missing 标（ProjectAsset 类型要求，overview 同口径检测；先解析库根再锁 conn 避免重入死锁）。实机验证（CDP 直调后端 + UI 层组件测试）：导入→副本入库→记录登记→镜头挂靠→overview missing:false 全链 168ms；重名二次导入自动「 (1)」副本落散件；重复挂靠 upsert 改归属 id 不变。Rust 235 测（新增导入重名锚点）、前端 321 测（选择器测试扩至 6 个：分页/防抖搜索/onLinked/已挂靠不可点/导入成功/取消静默/失败展示）、lint 0 error、typecheck、build 全绿
- 三库图片路径改为带预览的选择器，不再让用户手填路径——角色形象图/参考图路径、场景与道具参考图路径、角色参考图集的输入框尾部各加「从资源库选择」按钮，点开与挂靠同款的搜索/分页/缩略图选择浮层，点选即回填（形象图下方预览即时显示；参考图集浮层保持打开可连续多选）；底部「从电脑导入」同步可用（库外文件复制进库「未分组」后回填）。用户反馈：要求手填「角色库/陆离/设定图.png」这类相对路径等于让用户去文件管理器一层层点开再复制回来，流程不成立。实现：把挂靠选择器抽成通用 ProjectFilePickerDialog（标题/动作文案/占用标签皆参数化，开与关归调用方），挂靠变薄壳；后端抽出 import_file_into_library 纯入库函数，新增 import_resource_file 命令（只入库不落工程档案，project_import_asset 复用它）。手填路径保留兼容，提示语改为引导按钮。实机验证：角色库编辑框点按钮 → 选择浮层（500 条带缩略图）→ 点选兔子 svg → 路径回填 + 形象图预览即时显示 + 浮层关闭；参考图集多选浮层保持打开。Rust 235 测、前端 321 测（导入链路断言更新为新命令分工）、lint/typecheck/build 全绿
- 工程画布数据层——素材/镜头/场景画布坐标列 + 手动工作流连线表 + 布局批量保存与连线命令
- 工程视图画布化——无限画布主视图（看/摆/连）+ 列表双模式
- 画布镜头卡片化 + 三库资料/剧本上画布 + 素材丢显修复
- 画布节点 hover 左上角浮现类型标注
- 连线改造为 ComfyUI 形态——左右类型接口 + 距离比例贝塞尔
- 画布接入成片输出节点与工作流缺项提醒
- 双击空白弹出节点选择框 + 画布便签节点
- 节点选择框支持按住拖到画布松手落位
- 片段工作流数据层——分段表/输入口连线表/本集场景关联
- 画布接入片段节点与端口列——8 类节点工作流成形
- 双击菜单补「剧本」——挂接/定位入口与缺项提醒打通
- 挂剧本即自动接入全部片段提示词口
- 节点双击填充 + 默认工作流模板 + 连线层显式尺寸（WebView2 可见性）
- 节点自由尺寸 + 资料节点自由拖动 + 双击详情预览窗口（当前/全部切换）
- 画布加载类交互四项统一——节点出生在鼠标处 + 详情窗可反复添加 + 片段窗口三类资源分区切换
- 资料节点聚合多实体（一节点多角色/多场景/多道具，一条线接入片段）+ 节点双击统一
- 资料节点预览改首图大卡片 + 多图右侧堆放（亮暗双主题）——角色/场景/道具的圆形小头像换成贴宽照片卡：单实体平铺无堆放，组节点首位成员大图在上、其余成员图边向右堆（层数上限 2，总数看标题 ×N 与详情窗）；无参考图用类型色淡底 + 名字首字占位（同一卡片形态，道具节点顺带接上此前未使用的参考图字段）；空白节点改虚线待加载卡；剧本改同系列描边纸片卡。组节点不再随成员数增高（高度与单实体一致），标题去重（×N，类型名标题条常显）。dev 实测亮暗双主题：图片卡、×2 堆放、占位卡、虚线空态、剧本纸片全链路截图验收
- 画布节点按下即选中并点亮边缘——选中态从单边框变色改为节点类型色实色描边 + 柔和泛光（亮暗主题自适应），正在操作哪个节点一目了然；资料/空白/片段/成片节点此前不参与选中，补齐按下选中与选中类绑定（镜头卡/散件沿用原逻辑）；点空白取消选中沿用框选清理。实测镜头卡蓝光、资料节点绿光、暗色下光晕清晰，点空白后点亮消失
- 框选覆盖全部节点类型 + Delete 键删除选中节点——框选收集从镜头卡/散件扩展到资料节点（含组与剧本）、空白占位、片段、素材占位与成片节点，选中即边缘点亮；Delete/Backspace 按各节点工具条同语义删除选中（资料实体解除连线并移出本集关联、组节点解散、剧本解挂、空白/素材占位移除、片段移除、散件断开、成片取消输出，镜头卡走原确认对话框），输入框聚焦或弹层打开时不响应。工具条删除按钮改用提取后的同一删除函数。实测框选两类节点同时点亮、Delete 一并删除（13→11），镜头卡删除弹确认框确认后删除，详情窗打开时 Delete 不误删
- 节点接口移入卡片内（ComfyUI 行位）+ 删除交互修复三则——①镜头卡/散件/资料节点的边缘圆点接口改为卡内行位（输入行靠左、输出行靠右、名称常显，与片段/成片端口行同款），连线锚点由端口实测驱动自动跟随，资料卡高度常量随之调整；②删除镜头不再弹确认对话框（Delete 键与工具条同语义直接删除，场景帧确认保留）；③便签支持按下选中（点亮描边）与 Delete 删除；④修复片段 Delete 删除无效的根因：removeSegment 仅调后端不刷新本地概览，删除后重取当前集。实测亮暗主题：各节点卡内接口行与连线锚点正常、卡内拖线可连、镜头直删无确认、便签单击选中发光后 Delete 删除、片段选中 Delete 后消失
- 多选组拖 + 复制粘贴（Ctrl+C/V）+ 撤销（Ctrl+Z）
- 全节点可连接 + 剧本两段式统一 + Ctrl+G 手动打组（用户三项需求）
- 连线交互对齐 ComfyUI/Blender——①点击已连线的片段输入口=摘下该线拿着（ComfyUI 式换源），原线隐藏、行数据不预删：落到兼容源节点松手即换源转接（逐行先写后删）；拖到空白弹节点选择框，创建的新节点接回原口（占位新源走暂存线、实体/片段新源走正式线），点空白/Esc/建无口节点一律原样放回；②Shift+右键滑动切线（Blender 着色器式）：光标换小刀、划出白色亮痕实时切断扫过的连线，四类线按 data-cut 分发删除（正式行整组断、暂存线移除、手动参考线解连、成片总输出清空），隐式聚合线不可切；③移除连线悬停红色叉号（DOM+CSS+wireRemove 文案），删线统一走切线快捷键，画布 tip 补充两种新手势说明
- 摘线+空白建节点改为「换目标」——线整个交给新节点

### 修复
- v0.3.20 发布门禁拦下的两个资源移动缺陷（新增 Rust 用例暴露，随批推送即打 tag 致 CI 未及先过）。①同名多候选错误继承：外部删除与两个同名新文件同窗结算时，旧记录先被监听清退转存回收站，发现补建的「按名复活」仍会把它链给先到的同名候选，与 relocate「同名多候选保持缺失」裁决相抵触；同批同名多候选一律按新文件补建，旧记录留回收站可手动恢复（Linux/Windows 双平台同挂的用例已转绿）。②分组移动图片路径同步用例在 Windows 误报：期望值经 `PathBuf::join` 保留了 POSIX 风格字面量分隔符，比较改用既有 `slash_normalized` 归一，实现本身（规范路径拼接）无需改动。验证：本地 test.cmd Rust 246 测全过
- chip 统一 30px 后新建/选择按钮（phrase-add-btn）矮一截——按内容撑起约 25px，与同行 chip 和加号按钮不齐；补 min-height 30px 并同步圆角 6px。该按钮在快捷输入分组条与剪切板筛选行两处与 chip 同行。审查验证：样板页实测两行控件全部 30px 对齐、圆角一致；lint 0 error、typecheck 干净、前端 290 测全过
- 全维度审查发现的漏网——「显示更多」按钮（clipboard-load-more，剪切板/资源两页列表底部）仍是白底 8px 圆角旧规格，统一为灰底（--chip-bg）6px 圆角 30px 高、hover 灰底加深、去白底内阴影高光，与次级按钮家族一致。其余维度审查结论：构建打包无错、响应式媒体查询与改动类名无交集、reduced-motion 降级仅去动画无冲突、焦点环规则未被触碰、git diff 逐行抽查无误伤（chip-base:active 的 scale 删除属死样式整体移除、全部真实控件按压反馈保留）、新建窗口 clipboard-create-chip-trigger 为输入域家族（--input-bg）合理保留。验证：lint 0 error、typecheck 干净、290 测全过、pnpm build 全绿；样板页亮/暗双主题终验（load-more 灰底、英文长文案 chip 无裁切、搜索框默认/聚焦两态可区分）
- 多维审查 P0——排序接线、集关联可解除、集号可改、死命令清理
- 整体复查发现的工程查询致命缺陷与三处小问题。核心缺陷：query_all 固定以空参数执行（rusqlite 0.31 对 [] 走 ensure_parameter_count(0)），凡 SQL 带 ?N 占位符必报 InvalidParameterCount——波及剧集树集列表/场景列表/镜头列表/素材列表/提示词分类筛选/集工作台聚合共 8 处读命令，自工程阶段 1 起即存在，前端 catch 吞错 + 本地乐观更新掩盖致未暴露（用户实测后未再启动验证过工程页）。修复：新增 query_all_params 带参查询，8 处全部迁移，query_all 加 debug_assert 防误用回归；补三个真实调用测试锚定（集列表排序与统计聚合、集工作台场景/镜头/素材分组与散件归位、搜索 bio 命中），overview 与 episodes 提取 inner 便于直测。小问题：素材行溯源徽标在提示词被删后渲染空箭头，改用「已失效」文案与浮层占位一致；素材浮层预览图补 updated_at 缓存版本参数（AI 同名覆盖产物后浮层不再显示旧图）。验证：Rust 233 测全过、前端 313 测全过、lint 0 error、typecheck 干净、build 成功
- 实机点击测试揪出的三个交互/查询缺陷。新建镜头表单从未渲染——阶段 4a 起表单条件 shotDraft?.id === shot.id 只匹配已有镜头，新建 draft（new-场景id）不在镜头列表里永远落不进渲染分支，点「+ 镜头」无任何反馈（与 query_all 缺陷同源的未实测盲区）；提取镜头字段行与表单脚注为共用函数，新建 draft 在镜头列表末尾渲染表单（无出镜/道具行，保存后再添加）。i18n 六键裸显键名——P1 把「field.status」等写成带点扁平键，t() 按点号逐层解析永远命中不了（守卫的 flatten 拼串恰好掩盖差异），镜头表单状态/景别/时长与参考图集标签全部显示原始键名；六键移入正确的嵌套层（中英同步），i18n 守卫新增「键名禁含点号」断言防回归。工程搜索 LIKE 通配符未转义——搜「100%」「a_b」时 % _ 被当通配符扩大匹配；转义后配 ESCAPE 子句按字面匹配，测试补下划线字面命中断言。验证：Rust 233 测全过、前端 314 测全过、lint 0 error、typecheck 干净、build 成功；全部经 WebView2 实机点击复验（新建镜头/表单字段/参考图集/搜索）
- 实机续测揪出集树排序失效与素材挂靠白屏两个致命交互缺陷。集树上下移无效——project_list_episodes 按集号 number 排序而 project_reorder_episodes 重写的是 sort_order，reorder 后 project-changed 刷新按集号重排，换位效果在刷新瞬间被吞（实机测出：点上移无视觉变化，刷新后才见真实顺序已换且持久化）；列表改 sort_order 主序、集号作次序兜底，与场景/镜头的排序口径统一，测试夹具改为 sort_order 与集号相反验证主序。素材挂靠选择器必白屏——useShallow 的 selector 内 new Set 每次渲染产生新引用，浅比较恒不等触发无限重渲染，React 以 Maximum update depth 卸载整树（点「挂靠资源库文件」必现）；改为订阅 overview 引用 + useMemo 派生，全局扫描确认仅此一处该模式。实机全链复验：挂靠选择器打开、文件挂靠入镜头、素材浮层溯源设置、删提示词后浮层「已失效（原记录已删除）」占位 + 禁用态、集/场景/镜头三级上下移与边界禁用、剧改名。验证：Rust 233 测全过、前端 315 测全过、lint 0/0、typecheck、build 全绿
- 工程素材与资源库文件状态连通的两处缺口——①库里删除/移出文件后挂靠档案原地悬空且不可见：集工作台 overview 逐档案检测文件存在性并带 missing 标（与资源库「文件缺失」同口径），镜头 chip、集级散件行、详情浮层横幅三处显形；详情浮层提供「重新挂靠」（打开同归属选择器，挂新档案后自动撤销旧档案），缺失档案禁用打开/在文件管理器显示；顺带修掉视图切换刷新断链：原「首次进入工程视图才拉数据」一次性守卫让切回后 overview 永远陈旧（库文件操作不发 project-changed，缺失标记与改名同步全靠新鲜 overview），改为每次切入工程视图全量 refresh（保住当前选中）。②挂靠选择器硬编码 limit 200、无分页、搜索仅前端过滤，库过 200 条后半永远选不到：改后端搜索（250ms 防抖）+ 500/页 + 「显示更多」翻页（跨页按相对路径去重保留）。实机全链验证（CDP 驱动真实 WebView2）：挂靠→文件视图删除→缺失标记三处显形→重新挂靠替换（镜头级+散件级双路）→500/1000 分页与后端搜索命中；期间抓到并修复 SceneBoard 的 sheet 未接 onRelink（镜头 chip 的浮层由 SceneBoard 自渲染，与 ProjectView 散件浮层是两份）。Rust 234 测（新增 overview 缺失标记锚点）、前端 318 测（新增选择器组件测试：分页/防抖搜索/onLinked/已挂靠不可点）、lint 0 error、typecheck、build 全绿
- 画布按钮吃到 WebView 默认边框底色——补按钮 reset；玻璃卡对比度加强
- 画布节点无法拖动——mousedown 排除类误盖镜头卡整面
- 镜头卡悬停工具条被 overflow:hidden 裁掉，永远不可见
- 「脚本」正名为「提示词」——剧本与提示词是两类语义
- 镜头产出可连片段 + 拖线到空白弹节点菜单自动接上 + 菜单补全八类
- 画布四连——拉线被禁/误弹菜单/成片黑块/节点 ComfyUI 化重构（浏览器实机复现验收）
- 整体审查揪出素材落位错写旧散件的隐性竞态 + 六项打磨
- 连线层改为视口等尺寸渲染——根治用户端「拖不出线/看不到线」
- 关联场景/道具点击后毫无响应——挑选面板落库后不刷新本地概览，标记与新节点都不出现（数据其实已写入，重进才冒出来）。对照 setEpisodeCharacters 补 selectEpisode 重取，三库关联行为对齐
- 添加菜单选 角色/场景/道具 仍先弹库挑选面板——违反「先出节点、再从节点加载」。改为立即创建空白资料节点（虚线空态、可拖动、按集记忆），双击节点从详情窗「从库加载…」单选实体，占位原位变成实体资料节点并把实体并进本集关联；挑选面板只在节点详情窗内出现，创建路径零弹窗。菜单三项提示语同步改为「创建空白X节点，双击加载」；适配包围盒覆盖空白节点；i18n 中英同步。验证：lint 0 error、typecheck 干净、321 测全过、build 绿；dev 实测 创建→拖动→双击→单选加载→原位变实体 全链路无面板
- 整体审查两处——空白资料节点补删除按钮（此前建错无法移除，删除时同步清理位置记忆）；剧本窗「重新挂接」不再先关窗（保持打开，重选后条目就地刷新）。审查模拟 9 组用户交互：菜单提示/创建无面板、Esc 分层、删除、已关联实体位置迁移、挂剧本+重挂、片段常驻挂产出+选择器叠层、切集往返隔离、暗色空节点视觉、角色占位加载+继续添加，全部通过。验证：lint 0 error、typecheck 干净、321 测全过、build 绿
- 单击不再弹节点选择框——空镜头卡整卡是「挂靠素材」按钮（点卡、拖卡轻抖松手都会弹），改为纯展示空态；双击镜头卡才弹挂靠面板（缩略图/工具条/缩放角标上的双击不抢，缩略图双击仍是打开素材查看器），文案同步「未挂素材 · 双击挂靠」。资料节点实测单击无浮层、双击开详情不受影响
- 拖拽中的连线去虚线，与正常连线同规格（实线、2.6 宽、0.95 透明度，类型色与非法落点标红保留）；手绘落库的 manual 线同步去掉永久虚线——否则松手瞬间会从实线跳回虚线，违背全程统一。顺带同步空镜头卡文案的英文条目
- 空集画布不再出现空的「本集资料」虚线框——该框的作用是圈组本集资料节点（标签条有数量与关联入口、拖标签整体挪动），没有资料节点时空框只是占位噪音；改为仅有资料节点时渲染，「适应全部」包围盒同步跳过空框，空态提示文案一并移除。实测新建空集画布干净、有资料节点时分组框正常
- 接口严格对齐 ComfyUI 参考图 + 全节点四角自由缩放补全（用户返工）
- 全量回顾 14 笔提交发现的四处回归与边界缺陷（用户要求整体复查）
- 成片输出节点连线错位——片段→成片隐式聚合线与总输出线终点仍是旧的「卡片左缘中点」硬编码（端口内移到卡内前的约定），且纵向用的是持久化高度而非实测高度，线头悬在卡外不落在「成片」口上；两处终点统一改为 inPointOf 实测「成片」输入口（随卡体尺寸与端口行实测跟随）
- 详情窗关闭按钮移到右上角——片段/剧本等无头部切换的窗口里 × 紧贴标题计数（头部 flex 无推右项），不符合窗口惯例；关闭钮改 margin-left:auto 靠右，有当前/全部切换的窗口由切换按钮的 auto 占位推右、关闭钮保持原间距（兄弟选择器约束），间距与悬停样式不变
- 剧本节点支持多次添加（与其他节点统一）——剧本从「单例」改为画布多实例纸片：添加菜单每次点击都放一个空纸片（出生在点击位置），双击纸片从库选文件；本集还没剧本时首个挂接的文件转正为主剧本（script_path 落库、自动接入全部片段提示词口、位置尺寸原位移交、暂存线由全量接入覆盖），已有剧本时纸片独立持自己的文件、不动本集剧本。剧本连线后端以集为锚（from_id 必须为集 id），纸片连线走画布层暂存线且画实线（无「加载转正」语义）；删除纸片可 Ctrl+Z 原位恢复（含暂存线）；Ctrl+Z 撤销时清掉残留出生锚点，恢复节点不再被锚点挪离原位。旧版空主剧本标志自动迁移为空纸片（迁移后移除旧键防复活）。移除不再使用的 typeEpisodeLocatedHint 文案
- 摘线草稿线锚到源头输出口——拆线「拿在手里」的观感
- 片段缩略图改双击打开素材详情——单击不再抢「点节点=选中/拖动」
- 便签创建不再自动进入编辑——双击编辑与其他节点节奏统一
- 切线四则——划痕不可见、滑动跳帧、参考线切不断、擦边漏判
- 画布交互三则——单击误弹窗根治、切痕重做、松手线卡住根治
- 画布三则——连线断线节点整体漂移根治、切线松手丢失自愈、暂存线改实线
- 画布二则——摘线换源断链接、便签缩放内容不跟缩
- 加载实体/填充素材后画布幽灵残影——落账与概览整刷次序颠倒
- 菜单新建片段不落在鼠标位置——位置落库输给 segPos 默认初始化
- 摘线只拿走口上一条线，并存的多条线残留原口
- 开新拖拽前复位指针捕获标记
- 统一画布连线收尾与搜索框交互
- 使用指针事件收敛画布连线拖拽
- 取消中断时恢复画布连线状态
- 统一连线松手判定并补回归测试
- 刷新概览时保持画布稳定
- 组节点摘线换接落库
- 让画布预览跟随节点尺寸和显示帧
- 同步更新连线端口锚点
- 忽略过期的概览刷新响应
- 避免缩放节点裁剪工具条

### 重构
- 砍掉工程视图列表模式，只保留画布视图
- 清理画布迭代遗留的死代码——删除旧版场景板/镜头表单 UI 的 35 个无引用 CSS 类（.project-scene-*/.project-shot-*/.s-* 状态色/.pc-media-loading/.project-avatar-mini，约 460 行，含暗色覆盖）与 25 个无引用 i18n 键（已挂接定位提示、本集资料框标签条、旧镜头表单/场景板文案，zh-CN 与 en 同步）；复合选择器保留活的一半（.pc-media .resource-media-loading）。全部经静态扫描（类名 token/动态拼接证据/i18n 动态键 helper 收集）+ i18n 守卫测试 + 321 测全过验证
- 合并重复的剧本文件名函数——ProjectCanvas 本地 scriptFileLabelOf 与 domain 的 scriptFileLabel/projectFileDisplayName 语义重复且实现漂移（后者不处理反斜杠路径）；反斜杠归一化上移到 domain 的 projectFileDisplayName，画布删除本地副本改用 domain 版本，ProjectView 对反斜杠路径的显示随之修正
- 收敛画布按集持久化的手写三件套——新 hook usePerEpisodeStorage 统一「加载 effect + setter + persist 回调」模式，替换 ProjectCanvas 内 11 处逐字重复的手写实现（便签/素材占位/空白占位/资料组/尺寸/位置/暂存线/分组/剧本纸片/资料框/成片位置，约 -180 行）；实体占位/资料组/暂存线/分组/剧本纸片五个类型上移模块级（空数组 fallback 常量与解析器需要模块级引用）；view（saveView 只写不设+fitAll 兜底）与 templateFlag（布尔非 JSON）形状不同保持原样；hook 语义与手写版逐字一致（episodeId 空瞬态跳过、解析失败回退、写失败仅不记忆），拖动位置跨刷新像素级验证一致，321 测全过、构建绿

### 工程
- test.cmd 补 MSVC/SDK bin 到 PATH——本 VS 安装的 MSVC bin 下没有 mt.exe（清单工具随 Windows SDK 发行），/MANIFEST:EMBED 链接时 link.exe 找不到它报 LNK1158；SDK bin 一并前置，真实 MSVC 工具链继续压过 Git Bash 的 usr/bin/link.exe。.gitignore 忽略 src-tauri/.cargo/config.toml（本机工具链配置：VS 在非标准路径 F:\install\L、SDK 注册表缺失，文件内钉 MSVC link.exe 并注入 INCLUDE/LIB，使 cargo 单测/检查不依赖 dev.cmd 的终端环境；与 dev.cmd 同为本机惯例，不入库）
- 清理列表视图遗留的死样式与死键
- 浏览器直开 dev 页面的内存后端——前端验证与模拟不再依赖 Tauri

### 其他
- 打磨：主窗口全部 chip 统一为径向菜单的灰色调规格——灰底灰字、黑底白字选中、颜色全变量化。此前五处 chip 各自为政：快捷输入分组条与剪切板类型筛选背景硬编码 #fafaffaf（亮色偏白发亮、暗色无适配依赖专门覆盖规则）、资源页分组条与筛选条用 --card-inner-bg（78% 白，同病）、圆角 6/7px 混用、高度 27/28/24px 三种、选中态阴影与 hover 变字色行为不一。统一到 radial-menu-category-chip 规格：--chip-bg 底 + --text-secondary 字 + 0.5px 边框 + 6px 圆角 + 30px 高 + hover 仅灰底加深 + 选中无阴影（暗色白玻璃 18%），资源页 chip 字号 10.5px 提到 12px 与他处一致；分组条相邻按钮（group-add-btn、resource-group-action、chevron）与拖拽虚影同步规格；对话框 chip 形按钮（label-panel-chip-btn）secondary/primary 对齐默认/选中态；顺带删除无引用死样式 .chip-base 与三处冗余暗色覆盖规则（变量自带暗色值）。验证：lint 0 error、typecheck 干净、前端 290 测全过（含架构守卫）；临时样板页亮/暗双主题截图对照验收，六组 chip 与径向菜单基准一致
- 打磨：搜索框与资源页工具栏次要按钮统一灰色源——顶部工具区不再残留白块。chip 全部变灰后，搜索框（三页共用 SearchInput）与资源页次要按钮（回收站/库设置等 resource-secondary-button）仍用 --card-inner-bg（78% 白），成为页面上仅剩的"发白"元素、与灰调 chip 并排突兀。搜索框本质是大号输入 chip：背景改 --chip-bg、聚焦时浮起为 --card-bg（暗色聚焦为略亮的白玻璃 10%，否则比未聚焦更暗）；次要按钮背景同步改 --chip-bg、圆角 7→6px 与 chip 一致、hover 统一为灰底加深。验证：lint 0 error、typecheck 干净、前端 290 测全过；dev 实机浏览器截图确认搜索框灰底与 chip 协调、无渲染异常
- 打磨：侧栏 logo 缩至 28px——40px 深色圆块在 72px 折叠侧栏里占比过半、压过下方 20px 级线性导航图标而显得孤立突兀（用户实机指出）；缩到 28px 与导航图标同尺度体系，品牌区退为轻量锚点，圆角 12→8px 同步收紧
- 打磨：文件视图分组条上移到视图切换按钮同一行，省一行纵向空间。原「文件视图/工程视图」切换独占一行、分组条再独占一行，首屏纵向开销大；现分组条作为 children 渲染在切换按钮右侧（CSS 弹性撑满剩余宽度，分组多时行内横向滚动不变），工程视图不传 children 且 spacer 回落，剧选择器布局与此前完全一致。实机验证：亮/暗双主题新行协调、分组点击筛选正常、文件↔工程往返切换布局互不干扰。
- 打磨：复查上轮布局改动揪出剧选择器位置回归并顺手清零 lint。children ?? spacer 的 ?? 不会回落 false——工程视图传出的 children 恒为 false，spacer 消失后剧选择器从行尾紧贴切换按钮（上轮实机验证只查了元素存在没查位置，漏网）；改用 || 回落并实机复验双视图（工程视图剧选择器贴行尾、文件视图分组条 1275px 弹性撑满不受影响）。ResourceDetailPage 的 mainElReady 依赖为刻意设计（异步加载后触发滚动容器重解析），以 disable 注释固化意图，lint 达成 0 error 0 warning。
- 打磨：挂靠选择器卡片加文件预览——图片出真缩略图、视频出封面帧+播放角标、音频/文本/文件出类型占位（图标+类型字），复用资源卡片的 ResourceFileImage / ResourceVideoPoster（真懒加载：滚动到视口才解码，500 条大库不卡；进程内+后端双层缩放缓存）。用户反馈：选择器只有文件名看不出内容，预览让「挂靠哪个」选得有把握。暗色适配随变量走，实机亮/暗双主题截图验收：缩略图清晰、占位协调、懒加载按视口工作（500 卡仅解码视口内 11 张）
- 打磨：整体审查四项——适配包围盒/剧本定位跟随自由拖动 + 片段高度防裁切 + Esc 关窗 + 手柄双击屏蔽
- 打磨：节点悬浮工具条全类型统一 + 四角自由缩放——信息/空白/成片节点补齐此前缺失的工具条（查看=开详情窗、删除=与 Delete 键同语义；成片为移除输出），删除类按钮图标统一为回收桶（此前空白/占位/散件混用 X）；工具条与节点之间留出间隙（3px→约 9px），便签工具条并入同款悬浮样式；全套图标描边统一 1.7（含 2.4 特例），观感更细腻；缩放从单右下角斜纹把手改为四角小方块把手（悬停浮现、悬停高亮），拖任意角自由缩放且对角固定——西/北角缩放联动挪动节点位置并随尺寸一并持久化（散件/片段/素材占位），修正松手重算覆盖实时尺寸的旧逻辑。实测亮暗主题：各节点工具条统一、资料节点查看/删除可用、nw 角拖拽位置联动、se 角原位放大、尺寸跨刷新保留（位置持久化在 dev 受 mock 内存库限制，真实应用同命令落盘）
- 打磨：缩放把手按 ComfyUI 弱化存在感 + 工具条改选中驱动（用户反馈）
- 打磨：缩放把手由方块改为月牙弧钩（用户反馈形状不贴切）
- 打磨：月牙弧钩只保留贴合圆角的 90° 段（用户反馈裁掉多余弧段）
- 优化：收敛画布端口测量触发
- 修复资源目录移动后的图片路径同步
- 修复径向菜单多选批量粘贴


## [0.3.19] - 2026-10-24

### 功能
- 回收站改移系统回收站（Windows 回收站 / Ubuntu 废纸篓）：删除的资源文件进系统回收站，应用内回收站保留记录、随时可恢复；在资源管理器里删除的文件同样能在应用内一键找回（此前应用内回收站基本只会显示「文件已丢失」）；「彻底删除」与 30 天到期清理会连同系统回收站中的文件一并永久清除；旧版本隐藏目录中的回收站文件在启动时自动迁入系统回收站
- 资源文本「改动记录」：详情页保存自动记一版（外部扫描入库的资源同样生效），历史面板可预览任意一版、一键还原且永远可逆（还原动作本身也记一版）；点「当前」随时回到最新内容；每条最多保留 20 版，自动淘汰最旧
- 资源库「打开所在位置」：卡片「⋯」菜单与详情页顶栏直达系统文件管理器并选中文件（Windows 资源管理器 / macOS 访达 / Linux 文件管理器；文件缺失时置灰并提示）

### 修复
- 外部扫描入库的资源此前编辑后不产生改动记录（保存时未关联记录行），现与库内新建资源行为一致
- 改动记录面板交互收尾：点选历史版本自动收起面板（不再遮挡「还原此版本 / 退出预览」按钮）；面板打开时按 Esc 先关面板、不会误触返回；版本列表拉取失败不再卡在「加载中」
- 资源库外部新增（视频/图片）偶发不显示：Windows 文件监听偶发丢事件且遇到错误会静默停止监听，新增 60 秒周期兜底对账自动补录漏网文件
- Windows 上启动与打开设置页时终端窗口闪烁（后台探测类子进程被分配控制台窗口），相关探测仅在 Linux 执行
- 径向菜单拖出图片偶发迟钝与失效：拖动虚影缩略图未就绪时静默回退磁盘全尺寸解码（2MB 级 PNG 约 1 秒，期间界面毫无反应）；快速松键时拖动在松开后才真正接管鼠标，文件被当场丢在光标位置（落在文件夹上即一次意外复制）。现删除解码回退（缩略图缺失即无虚影、立即启动，与视频/文本一致），并在拖动接管鼠标前检查左键状态、已松开一律干净取消

### 变更
- 资源库不再提供「使用」入口：使用动作回归径向菜单与剪藏页，资源库专注浏览与管理（剪藏页复制功能不受影响）

### 工程
- gitignore 增加 .zcode/（会话工具产物目录）

## [0.3.18] - 2026-10-20

### 功能
- 查找替换（Ctrl+F，资源详情页与新建窗口正文编辑通用）新增历史面板：查找过的词、执行过的「查找词 → 替换值」自动留痕（去重置顶、上限 10 条，跨窗口共享且重启不丢），点击条目一键回填两个输入框；条目可单删，也可一键清空
- 查找替换新增一键对调：交换按钮把查找框与替换框内容整体对调，交换后焦点回到查找框、匹配计数自动重算；双输入框为空时按钮禁用
- 仅查找过的词后续执行替换时，历史条目自动升级为完整替换对；删除类替换（替换为空）记为「→（空）」

### 修复
- 历史多窗口一致性加固：从未开过查找条的窗口不再展示启动期陈旧快照（面板展开即重读存储）；本地记录、其他窗口同步与在途读取竞态时，过期快照一律丢弃不回写；连按 Enter 导航不再重复写库
- 无匹配时替换框内按 Enter 不再误把「查找词 → 替换值」写入历史（替换并未发生）
- 视觉修正：交换按钮不再悬浮在查找条卡片边框上，收进卡内且不遮挡输入内容（亮/暗主题截图验收）

### 文档
- README 内容库功能清单补正文查找替换说明


## [0.3.17] - 2026-10-17

### 修复
- 修复 Linux「桌面部分区域无法点击」：径向菜单窗口隐藏后仍驻留屏幕，靠"清空点击穿透区域"实现隐形，此前两条时序路径会让穿透失效、留下看不见但拦截点击的区域——① 应用启动时清空动作跑在窗口渲染就绪之前被静默跳过，从启动起整窗拦截点击、连焦点一并抢占，直到首次呼出径向菜单才恢复；② 菜单停泊（隐藏）之后仍有展开/收起操作乱序迟到，把穿透区域重新留在非空状态
- 启动期清空改为渲染就绪后自动重试（50ms 间隔、成功与跳过均留日志）；运行期点击穿透区域收敛为单一状态机：停泊优先、迟到写入一律拒绝、所有写入按当前状态整体重放——无论命令以何种顺序到达都不再产生残留；呼出瞬间再次触发停泊的竞态窗口一并封死

### 工程
- 新增径向窗口输入区域诊断脚本 scripts/radial-input-doctor.py：再遇到"某些区域点不动"时一键取证（拦截区矩形 + 屏幕坐标 + 结论判定），配合应用日志可精确定位


## [0.3.16] - 2026-10-15

### 功能
- 资源库新增「文件缺失」治理：类型筛选行出现「⚠ 缺失 N」入口，一键过滤全部缺失记录；操作条支持「重新检查」（立即重查磁盘，文件已回到存储的自动恢复）与「清理全部缺失」
- 缺失记录可「追溯文件」：先在资源库内自动匹配同名文件（唯一直接关联、多个列出候选挑选），找不到再手动指定——选到库外文件会自动复制入库（同名自动加序号），记录名称跟随新文件，备注与分组保留；卡片「⋯」菜单与详情页均有入口
- 清理自带安全护栏：删除前逐条实时复查磁盘；资源库目录无法访问（存储未挂载/被移动）时直接拒绝清理，绝不误删；缺失规模异常（过半且量大）时升级强确认；删除走回收站，记录信息可恢复
- 缺失记录的「复制」置灰并悬停说明原因（文件不在，复制必然失败）

### 其他
- 新增守卫规则 23/24 与 IPC 载荷命名契约测试：序列化命名错位、CSS 生成内容与界面文本重复等缺陷类别自动拦截

## [0.3.15] - 2026-10-15

### 修复
- 修复保存资源报「文件名过长 (os error 36)」：文件名长度此前按字符数控制，中文等多字节字符按 UTF-8 字节计超出文件系统单文件名 255 字节上限——内容自动派生名改为按字节预算截断，自定义名称超限时给出可读错误而非系统报错
- 分组名补齐文件系统约束：字节长度上限（emoji 等多字节长名不再创建失败）、Windows 非法字符与保留设备名校验（跨平台同步更稳）、多级分组路径层数与总长上限

## [0.3.11] - 2026-09-28

### 功能
- 剪切板支持全文搜索：FTS5 trigram 索引加持，长文本即时命中
- 剪切板文本/链接记录可直接编辑正文，保存后所有窗口即时生效
- 隐私三件套：一键暂停采集（托盘/设置均可切换）、历史条数上限（不限/500/2000/10000）、按来源窗口标题或进程名排除敏感复制（Windows 与 Linux X11）
- 快捷输入支持占位符：{{date}}、{{time}}、{{datetime}}、{{clipboard}}，粘贴时自动展开
- 主题新增「跟随系统」：明暗随系统深浅色即时切换
- 主窗口可选失焦自动隐藏（启动器式行为，默认关闭）
- 列表支持键盘方向键导航；资源瀑布流支持左右键跨列
- 设置页新增「粘贴环境」自检：显示会话与注入工具状态并附安装指引（Linux），Windows 显示原生注入就绪
- 双平台能力对齐：Linux 单实例守卫（release 构建）与 X11 来源识别补齐

### 修复
- Windows 键盘钩子回调消除裸 unwrap，杜绝 panic 穿越 FFI 边界引发的全局输入故障
- 剪切板 FTS 索引接入启动期完整性校验与自动重建，杜绝搜索静默失效
- 修复方向键导航与快捷输入键盘拖拽的按键冲突
- 修复图文暂存记录误入「编辑内容」入口（其正文占位符须由图文编辑器维护）
- 修复编辑对话框文本域样式类与共享类冲突；记录编辑后其他窗口即时刷新
- 回退剪切板列表虚拟滚动实验：修复初次打开「显示更多」与卡片重叠、滚动偏移累积致首屏空白等问题，恢复既经验证的稳定渲染路径

### 重构
- 数据库 schema 迁移接入 PRAGMA user_version 版本门控，已升级库的启动不再重跑历史迁移
- 设置页降噪：静态说明统一收进行尾 ⓘ 悬停气泡，粘贴环境并入剪切板区
- 清理剪切板 store 遗留缩略图缓存子系统与 i18n 孤儿键；README 功能清单同步更新

## [0.3.10] - 2026-09-28

### 功能
- 主窗口与新建窗口增加最小化/最大化按钮
- 全局快捷键注册失败时在主窗口弹出提示——后端记录启动期失败供前端拉取，补齐用户可感知性
- Windows 剪贴板事件驱动采集——WM_CLIPBOARDUPDATE 即时唤醒替代纯轮询，800ms 轮询降为兜底，录入延迟显著降低；单实例守卫仅 release 启用
- 资源卡片移除底部来源行与快捷使用/删除按钮
- 资源库设置新增「卡片大小」滑块，卡片整体缩放

### 修复
- 窗口控制按钮与关闭键同容器，不被头部 space-between 分散
- 最大化时收起阴影边距与圆角铺满屏幕，禁用缩放手柄
- 新建窗口最小化后无法再唤回，toggle 排除最小化并显式还原
- 切换到无内容分组不再闪烁骨架屏，空态乐观显示
- 剪切板与资源页空列表间切换闪烁骨架屏，统一 loadedOnce 门闸
- 径向菜单最小化后无法唤回，弹窗还原与 toggle 判定收口共享助手
- 无边框窗口三键统一幽灵钮样式，新建窗口窄宽度下动作条不再溢出互压
- 资源区工具栏按钮统一为 36px 高度，与搜索框等高对齐
- 新建窗口最小宽度下取消按钮盖住已有内容 chip——紧凑档对保存按钮显式压掉 132px 保底宽
- 新建窗口英文界面最小宽度下按钮仍互压——极窄时 chip 在左侧组内换行，弹性基准钳到保底宽度保证换行判定准确
- Linux 启动日志措辞改为准确的键盘钩子说明；单实例守卫移至 builder 首位注册
- 剪贴板启动静默窗改按真实时间计——事件唤醒会让迭代计数制静默窗瞬间耗尽失去保护
- 主窗口不可见时快捷键失败记录不消费——避免开机自启隐藏启动下提示在不可见窗口过期丢失；前端按 (action,key) 去重
- 恢复 Linux 编译——剪贴板唤醒 cfg 收窄到函数级，单实例守卫限定 Windows
- 文本资源详情编辑态无修改时双击空白可直接退出

### 重构
- 新建窗口级联契约结构性收口——保存按钮保底宽改经变量注入、chip 选择器 :not 互斥消除源码顺序依赖；主题蓝衍生透明度收敛为 CSS 变量
- 剪切板采集与快捷键路径的锁 unwrap 收敛为带上下文 expect，中毒时 panic 信息可定位

### 工程
- 接入 Tauri 自动更新管线（休眠注册，签名密钥就绪即生效）
- 填充更新签名公钥，更新产物配置就绪

### 文档
- 清理已实施完成的规划文档
- README 补充 Windows 非默认 VS 位置与 Git Bash link.exe 冲突的构建说明
- Linux 系统快捷键指南补「新建内容」绑定（new-clipboard），中英双语同步

### 其他
- 应用退出链路补 ExitRequested 日志，静默退出可事后定位
- 补 path_within_any 跨平台语义用例


## [0.3.9] - 2026-09-23

### 修复

- 新建窗口保存失败不再一律提示「请重试」：重名、目标分组已被删除、名称含非法字符等可行动原因直接呈现——重名时展示冲突文件名并自动聚焦名称输入框，分组失效时提示重选并自动刷新分组列表，改名即可直接重存
- 资源详情页正文保存失败显示后端具体原因（正文超 1 MB、文件已被外部替换等），不再误导为可重试
- API Key 标签保存失败改为面板内提示，不再静默丢失：保存成功才关闭面板，失败保留面板并显示原因
- 径向菜单滚动停留位置不再被后台刷新顶走：列表记住视口顶条目，最近使用重排（任意窗口粘贴/收藏）、资源增删、重开菜单等内容变化后自动回到原停留处，资源区偶发位置重置的问题就此根治


## [0.3.8] - 2026-09-20

### 修复

- 文本资源统一以磁盘文件为唯一事实来源取材，修复详情页编辑保存引发的系列不一致：编辑过的 .txt 资源卡片只显示 180 字摘要、外部编辑器改动文件后粘贴与详情页拿到过期内容（存在旧稿覆盖文件的数据丢失风险）、径向菜单预览面板内容过期且文件拖出失效；详情页编辑保存后记录归一为文件承载形态，存量降级记录由启动迁移自动修复

### 重构

- 移除无调用方的 update_clipboard_record 死命令及其源码回归断言（其重分类 type 的语义与文件承载原则相悖）


## [0.3.7] - 2026-09-20

### 功能

- 收藏状态直接由星标按钮本身表达：已收藏常显为灰色实心星（悬停不再变黑），未收藏仅在悬停卡片时显示描边星；移除卡片头部金色角标，径向菜单已收藏星同步改灰，主窗口星标补充 aria-pressed 状态标识

### 工程

- release 脚本兼容 CRLF 检出的 Cargo.lock，Windows 环境可直接执行发布


## [0.3.6] - 2026-09-19

### 功能

- 数据备份：设置页一键导出 / 导入整库压缩包（剪切板历史、快捷输入、设置，可选资源库）；逐表校验通过才切换，失败不碰现有数据
- 收藏：剪切板记录可收藏——星标操作、防保留期清理、列表恒定浮顶，主窗口与径向菜单均支持，并新增「收藏」筛选视图
- 资源回收站：应用内删除资源改为移入回收站，默认保留 30 天；支持单条恢复、彻底删除与一键清空，切换资源库后仍可恢复
- 查找替换：资源详情编辑模式与新建内容窗口支持 Ctrl+F 查找替换——匹配计数、上一个 / 下一个、替换与全部替换，Esc 关闭
- 双击编辑：资源详情页双击内容直接进入编辑，Ctrl+Enter 或双击空白处保存，双击文本内仍为选词

### 修复

- 备份导入先完成全部校验再落位资源库，校验失败不再覆盖现有数据；未随包导出资源库时保留本机库位置；导出经临时文件落位，中途失败不再损坏目标路径已有备份
- 删除资源入回收站后不再出现指向回收站的重复卡片；存量重复卡片会在升级后首次启动自动清理
- 切换资源库后仍能从旧库根恢复回收站文件；存储迁移完整保留回收站条目；保留期极端取值不再导致清理异常
- 编辑模式（详情页与新建窗口）打字时输入光标不再被查找功能抢占；查找条固定于内容区右上并随滚动常驻；Ctrl+F 可开 / 关查找条
- 径向菜单收藏星标与相邻动作按钮尺寸、焦点环、hover 反馈统一；星标按下不再误触发文件拖出
- 收藏 / 取消收藏跨窗口实时同步；并发刷新不再导致列表卡在加载态
- 回收站返回键与激活态样式、资源详情返回键样式与整体交互统一

### 其他

- 架构守卫新增 4 条规则（类别过滤唯一来源、动作按钮共享基类、卡片动作组覆盖检查等），防止同类问题复发
- 文档：新增备份 / 收藏 / 回收站实施计划与多轮复查结论记录

## [0.3.3] - 2026-09-15

### 修复

- 资源、剪切板与快捷输入的图片预览全部恢复：改经本地回环媒体服务加载，不再依赖已停用的 asset 协议
- 快捷输入的图片短语在编辑对话框中可正常预览：库外原始文件改走缩略图并纳入媒体服务放行
- 删除图片文件短语后不再残留缩略图缓存目录


## [0.3.2] - 2026-09-15

### 修复

- 深翻页新卡片不再隐身数十秒（入场动画延迟封顶），记录更新后深翻页不再回退第一页
- 短语「最近使用」排序不再受时间格式混排影响，改用数据库生成列排序
- 切换剪切板类别筛选不再丢失资源面板的分组浏览位置
- 径向菜单复用媒体预览时样式缺失，共享样式迁入公共分包
- 剪切板采集与资源监听线程异常后自动重建，后台捕获不再静默失效
- 存储迁移完整复制业务数据并搬迁附件目录，行数校验通过后才切换；迁移确认改用应用内对话框
- 启用 SQLite 外键约束，跨表引用完整性真正生效
- 资源库监听重建后补发防抖重扫，间隙丢事件可自愈
- API Key 预览按字符截断，非 ASCII 内容不再崩溃
- 设置装载失败不再被永久缓存，自动延迟重试
- 粘贴失败、文件夹选择失败与超时给出可见提示，不再静默吞掉
- 确认对话框支持 Esc 关闭与焦点管理，卡片键盘可达

### 性能

- 剪切板列表新增创建时间索引，深翻页与清理任务显著加速
- 资源列表改为数据库层过滤排序，页面组装更轻
- 整组粘贴/拖出只扫描目标分组子目录，未分组仅列库根一级文件
- Windows 剪贴板图片改用序列号判断变更，驻留期间不再反复全量拷贝
- 剪贴板缩略图直接从内存生成，采集路径不再整图解码
- 短语缩略图 LRU 缓存、隐藏面板暂停轮询、样式按窗口分包、logo 体积压缩约 15 倍

### 安全

- 媒体服务与图片读取限定在应用管理目录内，拒绝越界路径访问

### 重构

- 数据库层按业务域拆分为七个模块、快捷键层按窗口域拆分，命令注册与行为不变
- 普通/终端粘贴、视频封面帧等重复实现合并为单一执行路径
- 分组条滚轮横滚、拖拽排序与弹层 Esc 收敛为共享 hooks，各页交互一致

### 工程

- 发布链路补全：新增一键 release 脚本与 CHANGELOG，停用 asset 协议收紧 CSP，ctl 脚本随安装包分发
- CI 补 TypeScript 类型检查、Windows 编译检查，发布构建前置质量门禁
- 移除未使用依赖，pnpm 锁定为唯一包管理器

### 文档

- 修正 README 失实内容，补英文指南与 LICENSE
- 「快捷短语」命名统一为「快捷输入」

## [0.3.1] - 2026-08-29

### 修复

- 资源库变更事件丢失时列表 10 秒内自愈，补库修订号心跳对账
- 径向菜单扩展预览条带补齐窗口边界阴影
- 资源文件覆盖保存后预览不再停留旧图，媒体缓存按文件版本失效
- 资源库不再收录浏览器/系统临时文件，启动时清退历史误入库记录
- 主窗口切区/恢复显示后列表恒空，视图状态按页拆分根治

## [0.3.0] - 2026-08

### 修复

- 径向菜单 Linux 改常驻映射+屏幕外停泊，根除弹出/回收偏心动效
- 快捷键二次按压无法收起径向菜单（grab 抢焦点竞态）
- 焦点归还最后一道防线 + 全覆盖审查加固
- 常驻模型三处回归——弹窗可见判定、拖拽内容滞留、停泊竞态
- 主窗口切区/重开后的空列表，补自愈式刷新路径

### 重构

- 径向条带方向判定提取为纯函数并补 Rust 单测

## [0.2.0] - 2026-08

### 修复

- 外部删除/移入资源文件实时同步清理与去重（归一化路径键，兼容 Windows 大小写）
- 径向菜单剪切板条目的次数徽标与时间收进同一行
- 内容列表排序说明行补上缺失的弱化样式

### 测试

- 跨功能用户会话模拟与死命令清理
