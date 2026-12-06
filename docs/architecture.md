# 架构与代码地图

当前源码提供 macOS 15+ 与 Windows 11 x64 的 GPUI 开发预览。Rust Core 决定业务语义，GPUI 呈现并处理输入，macOS 和 Windows 通过平台适配层连接系统能力。

产品入口是 `crates/anywhere-gpui/src/app.rs`。当前范围与证据见
[GPUI 交付范围与验收状态](mvp-gpui.md)，窗口、焦点和输入契约见
[Launcher 交互](launcher-interaction.md)与[界面设计](ui-design.md)。

## 分层

```mermaid
flowchart TD
    GPUI[GPUI pages / input / windows] --> Runtime[ApplicationRuntime]
    Runtime --> Application[Application use cases]
    Application --> Core[Core models and algorithms]
    Application --> Features[First-party features]
    Features --> Core
    Core --> Search[anywhere-search]
    Search --> Protocol[anywhere-protocol]
    Application --> Persistence[SQLite / preferences]
    Application --> Platform[Platform capabilities]
    GPUI --> Native[macOS AppKit / WebKit 或 Windows Win32 / WebView2]
    Web[WebView + TypeScript SDK] --> Broker[Rust capability broker]
    Background[On-demand QuickJS] --> Broker
    Broker --> Runtime
```

| 层 | 职责 | 约束 |
| --- | --- | --- |
| `anywhere-protocol` | Context、Action、Candidate、Launcher、执行和 Web 协议模型 | 传输模型；不保存 OS 对象 |
| `anywhere-search` | Query、SearchFields、拼音、匹配等级与数值评分 | 输入字段、Usage 数值和时间由调用方提供，可单独编译测试 |
| `anywhere-core/core` | Context Graph、候选汇总与排序、Usage 读取契约、SessionFacts、ExecutionSession | 可使用 Platform 能力或身份类型，禁止反向依赖 Application、Feature 与 Persistence |
| `anywhere-core/application` | 激活、Context 采集、查询、快照、取消、执行和装配 | 协调用例；不决定像素或窗口外观 |
| `frontend_runtime` | Application、设置、Usage、剪贴板与 Web document 的共同所有权 | 不拥有窗口、IME 或页面导航 |
| `features` | 应用、文件、文本、URL、Git、Developer、剪贴板、应用历史与浏览器工作台 | 静态注册；通过贡献与窄端口接入统一目录，不直接依赖持久化实现 |
| `persistence` | Usage、设置、历史、剪贴板、模块存储、浏览器历史只读查询与 Web 包 | 有界读写、WAL 一致只读事务与损坏恢复 |
| `anywhere-platform` | 系统目录、前台应用、Context、文件搜索、剪贴板、资源、菜单、Git 与 Chrome/Edge 适配 | 窄能力接口；OS 差异与自动化权限留在适配器 |
| `crates/anywhere-gpui` | 页面、选择、焦点、设置、窗口、状态栏、热键与 Web 文档 | 消费 Core 排序与资格；不复制业务策略 |
| `plugins/plugin-sdk` | Web UI、按需后台任务和权限受限 API | 不直接取得文件或进程权限 |

外观和能力由同一进程表达：`resources/design-tokens.json` 生成 Rust 主题投影与
Web CSS；`crates/anywhere-gpui/src/platform/material/` 读取 macOS 明暗、Reduce
Transparency、Increase Contrast 和 Reduce Motion，安装
`NSVisualEffectView` 或系统窗口色。GPUI 只绘制透明内容层和语义色，
Windows 适配在 `platform/material/windows.rs` 和 `platform/windows/backdrop.rs`，按系统透明效果和窗口类型选用原生合成或不透明主题。详见[界面设计](ui-design.md)。

图标缓存、文件结果窗口和 Web document 分别限额；当前没有跨语言的
`memory-pressure` 协议或 `ANYWHERE_PROFILE_UI` 开关。性能诊断使用
`performance.md` 中的 Rust/GPUI 入口和显式环境变量，不以已删除的 Flutter
ImageCache / engine 指标推断当前资源行为。

## 仓库结构

根 `Cargo.toml` 声明六个工作区成员。每个成员在 `crates/<包名>/` 内维护自己的
`Cargo.toml`、`src/` 和需要的 `tests/` 或 `examples/`。根 `Cargo.lock` 与
`rust-toolchain.toml` 统一解析依赖和工具链。

```text
crates/
├── anywhere-gpui/     桌面程序，含 macOS 和 Windows 打包元数据
├── anywhere-core/     产品用例、领域功能与持久化
├── anywhere-platform/ OS 能力与双平台实现
├── anywhere-plugin/   插件包验证、清单与资源读取
├── anywhere-protocol/ 跨边界值、标识和协议
├── anywhere-search/   文字匹配、拼音和评分
└── vendor/           Cargo [patch.crates-io] 使用的上游补丁
docs/                 当前契约、开发说明、验收和归档
plugins/              plugin-sdk、examples、editor-companion
resources/            图标、字体、协议与跨语言生成源
scripts/              构建、检查、生成器与 code-style/ 工具配置
```

Cargo 产物写入 `target/`，打包和验证材料写入 `build/`。工作区构建
`cargo build -p anywhere-gpui --locked`、本机启动与签名脚本使用同一个桌面 crate。
插件作者从 `plugins/plugin-sdk/` 构建 SDK，发布归档仍可独立解包使用。
上游补丁通过根清单的 `[patch.crates-io]` 接入，工作区门禁核对每个产品成员的路径。
[Cargo 清单](../Cargo.toml) · [依赖检查](../scripts/check-architecture.py) · [开发与构建](development.md)

## 源码模块

### Core 用例和状态

- `application/session/` 拥有激活、Context 采集、查询修订号、来源取消和快照发布。耗时工作准备结果，提交者核对会话与目录版本后更新 watch。
- `application/execution/` 从已提交候选冻结请求，提交副作用前复验授权。普通动作和对象动作从这里定位，后台进程生命周期由执行服务维护。
- `application/catalog/` 组织内置贡献装配、Feature 目录发布、应用索引、菜单和快捷键。`application/files/` 负责文件工作区、分页发布与预览资格。
- `application/frontend_runtime/` 装配持久化和平台实现。设置、剪贴板、历史、浏览器和 Web 包是进程服务。窗口各自持有 Application 会话和当前 Web 文档。
- `application/web_plugins/` 负责包授权、文档绑定、WebView 请求与 QuickJS 调度。`application/application_history/` 负责来源发现、适配与安装绑定。领域规则与端口位于 `features/<能力>/`，磁盘实现位于 `persistence/`。

先从 `Application` 现有接口定位用例。执行资格的内部对象在 Core 内流转，页面只提交当前候选和修订号。纯匹配和数值评分由 `anywhere-search` 提供，Core 负责候选组合、稳定顺序、空查询 Usage 顺序与执行资格。文件扫描继续拥有自己的归一化和分页。
[Application 入口](../crates/anywhere-core/src/application/mod.rs) · [快照提交](../crates/anywhere-core/src/application/session/resolver/publication.rs) · [执行工作线程](../crates/anywhere-core/src/application/execution/request/worker.rs)

### GPUI 页面和窗口

- `main.rs` / `app.rs` 装配桌面程序。`app/startup.rs` 用一次性回复交接后台启动，
  `app/events.rs` 处理热键、状态项和平台事件，`app/windows.rs` 管理主窗选项及 Shelf、Tasks 窗口的句柄与视图。
  `host/runtime/` 连接 UI 与后台请求，`platform/` 持有系统窗口和 WebView 桥接。
- `launcher/view/` 负责跨页面协调。启动装配在 `startup.rs`，键位路由在 `keyboard.rs`，编辑器焦点在 `editor.rs`，窗口外观在 `appearance.rs`，宿主请求和动作路由在 `dispatch.rs`，首页与外层渲染在 `home.rs` 和 `render.rs`。
- 每个工具按功能导航。浏览器、剪贴板与 Shelf、应用历史、文件搜索、任务、Web List 与 Web 文档都有各自的目录，页面模型、交互与渲染从同一个目录进入。设置使用 `launcher/view/settings/`，每类设置在同一位置找到页面和保存逻辑。

页面发请求时记录对应查询或操作版本，接收回复时检查页面归属。新的第一方工具通过已有注册和 `HostView::NativeTool` 接入。第三方 Context 使用 `plugin.<package-id>.*`，原生文件资格由 Rust 所有者签发。
[Launcher 模块入口](../crates/anywhere-gpui/src/launcher/view/mod.rs) · [浏览器页面](../crates/anywhere-gpui/src/launcher/view/browser/mod.rs) · [Windows 进度](windows-progress.md)

### 目录迁移验收

本地运行两套工程门禁并检查 Windows x64 测试目标。两端分别用本次构建核对启动、唤醒和快捷键，依次进入文件搜索、剪贴板及 Shelf、应用历史、Tasks、浏览器工作台、Web List、Web 工具和设置。每页测试查询、切页、Esc 和焦点恢复。连续查询后立即离开，核对旧回复没有污染当前页面。分离 Web 工具窗后关闭子窗，核对主窗仍可操作。用系统中文输入法检查组合期间的 Tab、Enter 和 Esc。保留版本、系统与用例结果，实机与性能样本独立记录。
[macOS 验收](test-acceptance-macos.md) · [Windows 验收](test-acceptance-windows.md) · [性能测量](performance.md)

## 启动与依赖

`crates/anywhere-gpui/src/main.rs` 检查宿主环境后启动 GPUI application。
`app.rs` 先创建 Starting 窗口和状态栏壳，随后由独立启动线程打开共享
runtime；Ready 后才注入缓存设置、偏好和热键。Starting / Failed 状态不能预留
Session 或执行动作。`app.rs` 最终创建：

- `LiveLauncher` 与 `ApplicationRuntime`；
- 主 GPUI 窗口；
- macOS `NSStatusBar` 状态项或 Windows 托盘图标；
- 全局热键控制器；
- 按需打开的独立 Clipboard Shelf 与 Running Tasks 窗口；
- 窗口关闭、清理和状态栏恢复路径。

`LiveLauncher` facade 位于 `crates/anywhere-gpui/src/host/runtime/mod.rs`，在 blocking
runtime 上执行 Core 服务；同目录按 Launcher、Actions、Settings、Clipboard、
Application History、Browser、Tasks 和 Web 拆分请求方法。单次回复通过
`HostRequest<T, E>` 传回领域结果或显示所需的投影。Launcher 快照和任务列表
订阅使用 `watch`，需要逐条交付的 WebView 消息使用有界队列。
`host/runtime_support.rs` 负责启动偏好应用、目录恢复和 GPUI 投影。同步设置或
系统操作由 Tokio 后台线程执行。产品路径由
`crates/anywhere-gpui/src/host/mod.rs` 构造，默认数据目录是
`~/Library/Application Support/Anywhere`（macOS）或 `%LOCALAPPDATA%\Anywhere`（Windows）。

`ApplicationRuntime::open` 选择原生平台，`open_with_platform` 复用同一装配流程并接收
注入的 `Platform`。Browser、应用历史和剪贴板服务启动后由运行时持有，独立工具窗
共享服务句柄。设置、插件包和 Web 文档各自持有可变状态，宿主通过具体操作访问它们。

GPUI 的 Session、revision、快照门禁与取消由 `launcher/view/live_state.rs` 持有。
Browser、Clipboard、Application History、Tasks 和 Web List 的页面模型、输入订阅、
选择与滚动由各页面对象持有，共享输入和列表控件在 `launcher/view/page_state.rs`。
文件分页复用 Launcher 快照门禁。WebView、文档和回复状态由 `launcher/view/web/surface.rs` 持有。
只有主窗创建设置和快捷键编辑器。独立 Shelf 与 Tasks 窗口各自创建自己的查询编辑器。
跨页复用的预览、窗口滞留与图标状态位于 `launcher/view/state.rs`。
固定命令由 `launcher/view/actions.rs` 通过 GPUI `actions!` 与 `key_context` 注册派发，
其余按键与 IME 优先级拦截位于 `view/keyboard.rs`，按键解析位于 `view/input.rs`；根视图负责路由和跨页意图，
activation / retention 位于 `view/navigation.rs` 与 `view/screen_routes.rs`，
通用列表行组件位于 `launcher/components/list_row.rs`，Settings 草稿 / 保存 / 关闭控制器
位于 `view/settings/controller.rs`。原生通道采用有界 admission；激活、恢复、分页和后续 follow
统一把完整 Launcher 快照表达为 `Arc<LauncherState>`，单次回复只投递一个结果。

### 从 Flutter 桥接到进程内共享

Flutter 阶段由 Dart controller 接收生成的桥接 DTO，再投影出页面行。现在 GPUI 和
Application 可以直接借用同一批 Rust 数据。保留 Application 作为异步和授权边界有
实际用途：匹配、目录读取和动作解析可以离开渲染线程，发布和执行仍能检查 Session、
revision、目录授权与动作版本。窗口焦点、选择、语言和布局由 GPUI 单独持有。

| 路径 | 当前所有权 |
| --- | --- |
| Core 提交 → Session、watch、请求回复 | 会话、watch 通道与激活、查询、分页、对象动作的回复共享同一个 `Arc<LauncherState>`。只有会话需要继续修改草稿时才写时复制。排序候选、Context 候选与对象动作各自共享不可变数组。文件搜索复用 `file_candidate_indices` 与增量 `displayed_file_paths`，不再在执行表重复保存整批文件 `Candidate`。Usage 查找通过 `UsageKey` + `Borrow<dyn UsageKeyRef>` 零拷贝查询，消除每次按键重建临时借用哈希表。执行表始终接收本次复验后的目标和守卫，即使展示完全一致也会更新。 |
| 快照订阅 → GPUI 视图 | `LiveLauncher::subscribe_snapshots` 直接暴露 `watch::Receiver<Option<Arc<LauncherState>>>`，`LauncherView` 在 GPUI executor 上直接监听 `changed().await`，取消额外的 Tokio 中继任务与 `mpsc` 通道；Blocking 线程池限制 `max_blocking_threads(16)` 与 15 秒回收。 |
| 原生图标 → Metal 纹理 | macOS `launcher_application_icon_bgra` / `launcher_file_icon_bgra` 通过 `CGBitmapContext` 直接光栅化预乘 BGRA8 像素，经 `oneshot` 返回并封装为 `Arc<RenderImage>`，消除 PNG 编解码往返；LRU（96 项，隐藏收缩至 32 项）在淘汰与 idle 清理时调用 `window.drop_image(...)` 立即回收 GPU 纹理。 |
| 剪贴板持久化与文件排序 | 剪贴板 SQLite 启用 WAL、2 MiB 页缓存与 FTS5 `trigram` 虚拟表（v4 迁移自动重建索引），中英文长词查询走索引交集，短词回退 `instr` 保证精确子串语义；删除/清理后执行 `wal_checkpoint(TRUNCATE)`。文件搜索外部排序在非测试构建提升至 4 MiB / 4096 条每 run，减少临时文件落盘与归并轮次。 |
| 快照 → 文件结果行 | 文件页保留共享候选和去重后的下标。方向键、分页恢复只读 ID 和可用性，虚拟列表（包括主 Launcher 列表在内的全部列表统一使用 `uniform_list`）按视口投影文字。普通搜索、菜单和混合结果沿用各自的展示规则。 |
| 选中对象 → 对象动作 | 文件和历史对象在入队前由 Core 记录选择顺序。较早的选择即使晚开始也不能覆盖已受理的新选择。文件动作在后台解析，GPUI 接收该请求复验过的快照，并在回包时核对页面、父对象与快照游标。 |
| 第三方 Web 工具 → Rust | 文档 handle、IPC、授权和资源预算仍由 broker 管理。这里跨越插件信任边界，页面无法直接借用原生执行对象。 |
| Launcher 页面 → 独立普通窗口 | 文件搜索、剪贴板历史、应用历史和 Web 工具从当前快照复制出独立 Session。主 Launcher 立即回到自己的搜索会话，窗口关闭只撤销自己的 Session。插件目录、来源授权或捕获策略变更会使所有旧工具窗口的执行资格立即失效，窗口保留并显示重新打开提示。 |

## 激活与 Context

1. UI 在展示任何窗口前预留 Session。
2. Rust 冻结当前前台应用身份，启动 Context、应用目录与历史读取。
3. InputMode 决定初始种子：Environment、Content、Search 或 FileSearch。
4. Provider 派生 Context；来源读取在 blocking worker 中完成。
5. 首份快照提交后显示或更新窗口；迟到 Context 以新的
   `SnapshotSeq` 继续发布。
6. 查询变化推进 `Revision`，旧结果在发布前按 Session / revision / snapshot
   游标复验。

当前应用读取按 Session 单飞。Launcher 或其他已取得焦点的应用不会成为新的
“来源应用”。缺失某项权限时只移除对应来源，其他动作继续运行。

已安装应用目录由 `application/catalog/applications.rs` 独立刷新。最多进行一次扫描并保留
一个待执行请求。扫描中的连续激活合并为最新请求，已有目录仍可供当前查询使用。

## 快照、取消与执行

| 身份 / 版本 | 区分什么 |
| --- | --- |
| `SessionId` | 一次激活 |
| `Revision` | 同一会话的输入或查询模式变化 |
| `SnapshotSeq` | 同一 revision 的迟到补充 |
| `BusinessActionId` | Usage 与持久配置中的动作 |
| `ExecutionCandidateId` | 已提交候选及具体目标 |
| Catalog version / execution epoch | 定义、开关或权限变化后的执行资格 |
| Host / preview generation | 窗口、Quick Look 或 Web 文档替换 |

快照流程采用“锁内复制不可变事实 → 锁外匹配 / 排序 → 锁内复验并发布”。
GPUI 的顺序门禁在 `crates/anywhere-gpui/src/launcher/snapshot_gate.rs`。

执行请求在排队前冻结候选、来源应用、Session、revision、执行代次、功能策略
与目标 token。执行、进程交接、预览和对象动作复用同一份时效校验，并补充各自的
目标和文件策略检查。目录授权更新会推进策略代次、取消扫描并撤销旧结果。
已完成的副作用沿用成功和 Usage 语义，已启动的进程由 ExecutionSession 持有。

空动作列表由 Rust 比较 Usage、最近使用、相关性和稳定 ID。关键词、文件和历史
结果保持各自契约；GPUI 只过滤当前 Scope 并限制可见行。

## 文件与预览

`features/filesystem/scan.rs` 持有查询寿命，子模块分别负责查询、范围、记录、
遍历、写入预算（`storage.rs`）、进度和分页；`result_store.rs` 维护连续外部排序。已显示前缀必须稳定，
查询切换后旧结果不能追加。

系统索引提供早期结果，完整目录遍历补充其余命中。磁盘授权在读取前复验；
文件、目录、工作区文件和远程 URI 保持不同类型。Quick Look 通过
`crates/anywhere-gpui/src/platform/preview.rs` 管理 generation；关闭回调只作用于当前预览，
完成后恢复当前页面输入焦点。详见[文件搜索](file-search.md)和
[系统预览](native-preview.md)。

## 剪贴板与应用历史

剪贴板采集默认关闭。启用后，文本、图片、文件列表与可读取格式存入 SQLite；
查询、去重、配额和原始数据读取由持久化层负责。Clipboard History 是主窗口工具，
Clipboard Shelf 是独立的置顶 GPUI 窗口，两者复用同一策略、结果模型与列表行实现。列表行
事件提交前核对所属页面和条目 ID，异步更新后的旧行事件会被丢弃。
`HistoryService` 将策略 / `epoch` / 缓存状态锁（`state`）与 SQLite 仓库锁（`repository`）
分离，严格遵守 `state -> repository` 加锁顺序，读写 SQLite 前释放 `state` 并以 `epoch`
校验并发失效，避免大图片写入或过期清理阻塞状态读取。

应用历史通过 `source.json` / `transform.js` 读取一个选定外部来源，运行有界纯
JS 转换并形成普通候选和对象动作。它与 Launcher Usage、剪贴板历史是三类独立
数据。来源执行前重新读取并核对目标；失效或歧义时拒绝打开。详见
[应用历史](application-history.md)和[来源指南](application-history-sources.md)。

## 设置与系统适配

设置草稿、已保存值和保存结果分开管理。每个操作在 blocking runtime 中执行，
成功后才更新已保存快照；失败保留可重试状态。

- 热键：`crates/anywhere-gpui/src/host/hotkeys.rs`，持有真实注册状态和最近错误，注册失败恢复旧绑定；菜单提示按实际注册投影，设置页保留诊断并允许重试。
- 原生启动配置与外观更新：`crates/anywhere-gpui/src/host/native_window.rs` 通过 AsyncApp 的可失败窗口更新探测借用边界，释放借用后再执行可能同步触发 resize 的 AppKit 操作，最后返回 GPUI 更新页面。嵌套事件循环中借用尚未释放时等待重试；窗口关闭或 owner 释放时取消。普通 GCD 异步入队不能作为 GPUI 借用已释放的保证。
- 目录：`crates/anywhere-gpui/src/host/directory_access.rs`，使用安全范围书签。
- 登录项：`crates/anywhere-gpui/src/host/login_item.rs` 对照系统状态应用保存值。系统操作失败可在通用设置独立重试，直接使用已保存的启动偏好。显式数据目录下跳过系统操作。
- 窗口、状态栏与输入适配经 `crates/anywhere-gpui/src/platform/`。页面共用布局和命令表，按能力呈现可用操作。AppKit 与 Win32 适配器负责原生窗口、材质和系统通知。
- Quick Look：`crates/anywhere-gpui/src/platform/preview.rs`。
- Web document：`crates/anywhere-gpui/src/web_tool.rs` 与 `launcher/view/`。

这些适配器的自动化只证明输入输出与清理顺序。物理权限、IME、系统批准与 WebKit
helper 行为必须按[验收矩阵](mvp-gpui.md#物理桌验矩阵)单独记录。

## Web 插件

Rust 用 API 2 Manifest 审查身份、摘要、命令和权限。批准后的 WebView 通过协议 2
向统一 broker 发请求，有限后台 QuickJS 使用同一运行角色和授权检查。数据请求、
窗口意图和确认/预览交互分别交付；GPUI 挂载原生视图、显示确认卡并管理焦点。

文档换代、停用和安装目录更新会撤销旧调用。包损坏保留可管理的安装记录。单文件
读取校验原生文件身份，预览使用共享 PreviewStore 管理只读快照。详见
[Web 插件架构](web-plugin-design.md)。

## 扩展入口

- 新 Core Context：定义类型与值，注册 Provider，并通过贡献接入策略。
- 新 Action：定义 ActionSpec / Handler / Bundle，声明执行能力与绑定资格。
- 新候选来源：实现 CandidateSource / AsyncCandidateSource，复用 Ranking 与寿命。
- 新页面：使用 typed `HostView::NativeTool` 路由，在 GPUI 页面层映射已知类型；
  未知或歧义 ID 明确拒绝。
- 新系统能力：先增加窄 Platform 接口，再由各平台适配器实现。
- 新第三方能力：统一通过 `.awplugin` Web 包、TypeScript SDK、Manifest 与权限代理接入；旧声明式 TOML 插件已下线。

## 验证

```sh
scripts/check-gpui.sh
scripts/check.sh
git diff --check
```

`check-architecture.py` 验证 Cargo 依赖与 Core 反向导入。自动化通过不代替真实
键盘、权限、窗口、Quick Look、WebView、VoiceOver、资源趋势或跨平台桌面产物。

## 本轮组织与通信约定

GPUI 工具列表采用 `uniform_list`，仅投影可见行。设置的七类表单位于
`crates/anywhere-gpui/src/launcher/view/settings/`；设置决策在 controller 中，原生窗口延迟
变更经 `host/native_window.rs` 避免重入 GPUI 的窗口借用。macOS adapter 按
window、status_item、observers、activation 拆分，以原生 identifier 查找窗口。
Clipboard Shelf 与 Running Tasks 独立于主窗口，关闭会释放各自实体。

Core Launcher 状态只由 watch 发送最新不可变快照；已移除无生产消费者的旧
LauncherEvent 广播。动作结果与有限请求仍用有界通道，不缓存过期执行资格。
历史 Usage、单来源应用历史和剪贴板历史继续各自存储。

SessionCoordinator 封装 Session 锁与 execution epoch；Resolver 的准备 / 复验和
`application/session/resolver/publication.rs` 的快照组装分开。完整提交与文件进度快路径都在
同一组 Session / policy 锁内通过 `publish_state` 投递 watch。普通对象和应用历史
对象共用请求票据、借用 Usage 查询、动作匹配及发布复验；历史对象保留自己的
来源、路径和执行守卫。

Core 与 `host/` 中的共享锁按语义通过 `crates/anywhere-core/src/core/sync.rs`
统一处理中毒策略，并由 `scripts/architecture_rules.py` 的 `check_lock_usage`
门禁禁止生产代码直接 `.lock().unwrap()` / `.expect()`：

| 类别 | 锁不可用时 | 适用 |
|---|---|---|
| 授权 / 发布 | 拒绝（返回错误或不发布），记录 `error` | 能力检查、候选发布、RPC 准入 |
| 撤销 / 清理 | 恢复守卫并继续执行，记录 `error` | Web 失效、文档关闭、会话放弃、来源关闭 |
| 纯缓存 | 恢复守卫并重置为默认值 | 目录 memo、offer / 投影 / 快照缓存 |
| 服务状态 | 转为错误返回，不 panic | 应用历史、文件搜索、扫描队列 |

空查询 offers、Scopes 和快捷键目录使用有界单项缓存，键包含动作注册表、Context、
Facts、Usage 与排名时钟。动态工厂包含请求版本，静态 offers 在使用时绑定回当前
Context；缓存不能授权旧执行。开发者 Project 的字符串属性仍是现有捕获元数据契约，
没有在本轮增加 Core 对 Node / Cargo 类型的反向依赖。

Finder / 浏览器固定只读脚本在串行 OSA 组件内缓存编译，外部 Apple Event 绑定
捕获的 PID；每次发送与返回均复验进程启动身份，并设置事件和解释器执行期限。
首次 OSA 编译与系统授权仍需独立桌验。资源打开统一通过 NSWorkspace，保留
选定 JetBrains 安装的显式参数交接。
