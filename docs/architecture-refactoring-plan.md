# Anywhere 架构重构实施方案

**状态：六项源码重构及评审问题修复已落地，桌面实机验收待执行。** 源码核对基线为 `main@ce26f2a8`。方案覆盖 macOS 15+ 和 Windows 11 x64，按六个候选项记录改造边界、顺序和验收；当前工作区同时包含并行的 UI 优化在途改动（见 [UI 优化方案](ui-optimization-plan.md)）。现行行为以各专题契约为准。 [2026-12-01 架构评审](http://127.0.0.1:3425/a/yw6e2p63stwxalbfbvesqerycm/) · [当前架构](architecture.md) · [产品路线图](roadmap.md)

## 实施顺序

**先做候选项 1。** WebView 和 QuickJS 已共用能力权限模型，却仍共用 WebView 的回复传输流程。先建立带类型的内部调用边界，再迁移 GPUI 宿主接口，能把插件行为回归和页面拆分放在不同的改动中验证。

1. **候选项 1 · Web 插件代理。** 依次补契约测试、收拢文档状态与鉴权、切换 QuickJS 回复路径。以 SDK 和宿主兼容性作为迁移门槛。
2. **候选项 2 · GPUI 宿主接口。** 先用 Browser 和 Web List 验证单次返回类型，再按功能迁移。Web 文档相关调用在候选项 1 的内部接口稳定后迁移。
3. **候选项 3 · 平台文件搜索。** 可独立推进。先统一预搜索端口与双平台调度，再迁移 Core 验证路径和测试替身。
4. **候选项 4 · Launcher 工具页面。** 候选项 2 对应接口稳定后，按页面迁移。先 Browser，再 Clipboard／Shelf、Tasks、应用历史、Web List，最后处理 Web 文档窗口。
5. **候选项 5、6 · 运行时装配与执行时效。** 作为独立探索项。可注入的启动入口可按测试需求提前落地。执行时效先验证各提交边界，广泛收拢策略存储与 Usage 的工作放在候选项 1 和 3 的相关边界稳定后。若时序测试确认旧请求仍产生副作用，单独修复并先合入。

每个切片按「锁定可观察行为 → 迁移一条调用链 → 移除失去调用方的接口 → 验证」交付。改造期间沿用 API 2 / protocol 2、`.awplugin` 包内容和安装授权、本地配置和持久化格式，以及 Launcher 各页面的现行交互契约。 [插件开发](plugin-development.md) · [Launcher 交互](launcher-interaction.md) · [代码规范](code-style.md)

## 1 深化 Web 插件代理

**基线。** `admit_web_request` 和 `rpc` 在同一次持锁的准入过程中重复确认文档，方法规划中的若干 helper 也会重复取同一调用身份。宿主读取和后台执行各自从绑定构造 `WebMessageSource`，其来源语义与真实 WebView 来帧不同。QuickJS 的请求已经是 `WebCall`，回复却仍经过 Web IPC 序列化，超出单帧时还在进程内发 `text.read` 重新组装。 [RPC 调度](../crates/anywhere-core/src/application/web_plugins/rpc_dispatch.rs) · [能力规划](../crates/anywhere-core/src/application/web_plugins/broker.rs) · [QuickJS 调用](../crates/anywhere-core/src/application/web_plugins/background_action.rs)

**实现结果。** WebView 用原生消息来源验证文档，QuickJS 与宿主调用使用代理签发的绑定。每个持锁阶段复用已验证的调用和权限，工作与宿主等待在锁外执行。QuickJS Action 与 List 直接消费结构化结果，保留编码预算，WebView 边界负责 protocol 2 帧和传输票据。目录替换、暂停与撤销通过代理方法提交。

```mermaid
flowchart LR
    WebView[WebView IPC] --> Codec[帧校验与回复编码]
    Codec --> Broker[Web 插件代理]
    QuickJS[QuickJS Action 与 List] --> Broker
    Runtime[ApplicationRuntime 文档生命周期] --> Broker
    Broker --> State[私有调用状态与请求票据]
    Broker --> Work[受限工作线程和宿主交互]
```

**目标边界。** 代理拥有文档绑定校验、调用角色、安装授权、请求票据和取消。WebView 入口接收原生适配器提供的来源信息，Rust 内部调用使用代理签发的文档或当前回合句柄。若同一持锁阶段需多次读取身份或授权信息，复用一次检查的结果。排队后、宿主提交副作用前和结果发布前，仍按各阶段的生命周期语义检查票据。清理只由状态所有者发起，状态锁在等待宿主确认或阻塞 I/O 前释放。 [调用生命周期](../crates/anywhere-core/src/application/web_plugins/invocation.rs) · [宿主交互](../crates/anywhere-core/src/application/web_plugins/interaction.rs) · [前端运行时](../crates/anywhere-core/src/application/frontend_runtime/mod.rs)

**实施。** 先把 `broker_tests` 和 `background_tests` 中的常用场景迁到可观察的代理入口，内部测试继续验证状态机。然后把执行结果、可选宿主意图和 WebView 回复编码拆开。QuickJS 的 Action 和 List 直接取得带类型的结果，沿用 VM 预算、方法和返回值额度、请求截止时间与角色限制。WebView 仍负责现行分帧、分块票据和错误映射。自动 resolver 保持单独的只读约束。最后迁移目录发布、暂停和销毁调用，收回外部对代理内部锁的直接访问。 [Web 插件设计](web-plugin-design.md) · [Phase 1 契约](web-plugin-phase-1.md)

**退出标准。** QuickJS Action 与 List 不再消费 WebView 回复帧。等价权限拒绝、超限、超时和取消结果有接口回归。可控时序用例覆盖排队期间撤销、切换文档后的迟到回复与关闭回调、确认取消和预览资源释放。WebKit 与 WebView2 各走一次现有插件启动、返回、外链确认与预览流程，记录实机结果。

## 2 将 GPUI 宿主请求改为强类型接口

**原基线。** `LiveEvent` 有 36 个变体，多条单次请求通过容量为 1 的 `mpsc` 返回，调用方按变体解包。`dto.rs` 声明了 17 个结构体，其中既有与 Core 值重复的镜像，也有承载显示语义的模型。Launcher 后续快照已经直接订阅 `watch`，Browser 和 Web List 已传递领域数据，但回复仍由 `LiveEvent` 包装。 [宿主调度](../crates/anywhere-gpui/src/host/runtime/mod.rs) · [数据投影](../crates/anywhere-gpui/src/host/runtime_support.rs) · [Launcher 订阅](../crates/anywhere-gpui/src/host/runtime/launcher.rs)

**实施。** 单次请求通过可等待的带类型结果交付，调用方显式处理成功、无结果和错误。耗时 Core／系统操作继续由宿主的 Tokio 运行时调度。控制器保留请求标识、取消和发布前复核，Launcher 保留 `SnapshotGate` 对首个回复与后续更新的区分。只有最新值有意义的持续状态订阅使用 `watch`，逐条交付的交互仍使用有界消息或单次响应。Tasks 迁移时保留首次读取、合并刷新和停止订阅的行为。 [快照门禁](../crates/anywhere-gpui/src/launcher/snapshot_gate.rs) · [任务订阅](../crates/anywhere-gpui/src/host/runtime/tasks.rs)

**实现结果。** 单次宿主请求统一使用 `HostRequest<Reply>`（`oneshot::Receiver<Result<Reply, String>>`），火发后不管的清理操作（关闭文档、保留/释放预览、关闭 Web 列表）直接提交后台运行时并记录告警。去除了 `LiveEvent` 和测试用快照中继，保留 Launcher 快照门禁、Tasks 的 `watch` 订阅、设置失败时的恢复快照和 WebView 有界队列。快捷键目录及同名值类型（`PreviewFile`、`ActivationInput`、`AppHistoryInstallation`）直接复用 Core 类型，保留带呈现语义的投影 DTO；控制器统一处理 `RecvError` 通道关闭与跨界面归属校验，避免状态锁死或污染当前界面。

**迁移顺序。** 先改 Browser 与 Web List 查询和动作，再改剪贴板、应用历史、Tasks、设置与 Web 文档，最后收口 Launcher 激活、输入、执行与辅助响应。按调用方删除重复 DTO，保留本地化错误、设置草稿、显示摘要与输出文本等具有实际呈现职责的投影。 `LiveEvent` 仅在剩余调用方和测试全部迁移后退役。 [宿主 DTO](../crates/anywhere-gpui/src/host/dto.rs) · [控制器事件消费](../crates/anywhere-gpui/src/launcher/view/streams.rs)

**退出标准。** 每类单次操作能在签名上区分返回值，控制器无需用通配分支吞掉不匹配的宿主结果。测试覆盖快照去重、晚到成功和错误、切页取消、设置失败后恢复以及任务首次更新与终止。

## 3 收窄平台文件搜索接口

**现状。** Core 的首页候选与文件页快批均调用 `search_provisional`。macOS 当前走 trait 默认实现，再委派给 `search_files_with_options`。Windows 直接覆盖 `search_provisional`。两端已经共用 `merge`，仍各自安排 Combined 的后端与预算。旧接口还在平台诊断示例与测试中出现，删除前需要迁移这些调用方。 [平台端口](../crates/anywhere-platform/src/traits.rs) · [macOS 适配](../crates/anywhere-platform/src/macos/file_search.rs) · [Windows 适配](../crates/anywhere-platform/src/windows/file_search.rs) · [诊断示例](../crates/anywhere-platform/examples/platform.rs)

**实施。** 平台端口保留预搜索能力与引擎元数据。将 Spotlight、Everything、Windows Search、Ripgrep 放入现有后端模型，共用参数校验、取消检查、批次归并与限额，保留各平台默认引擎、可用性和超时。Windows Combined 保留 Everything 优先及回退行为，macOS Combined 保留 Spotlight 与 Ripgrep 的组合。Core 的 `ScanScope` 负责为当前查询准备根目录和验证快批命中，路径身份与授权仍在执行前复核。直接遍历仍由 Core 完成。完成示例和测试迁移后收口 `FileSearchIndex`、`file_search_index`、`search_files`、`search_files_with_options` 及对应重导出。 [快批入口](../crates/anywhere-core/src/features/filesystem/scan/index.rs) · [扫描范围](../crates/anywhere-core/src/features/filesystem/scan/scope.rs) · [文件搜索契约](file-search.md)

**实现结果。** 平台只暴露 `search_provisional` 和引擎信息。两个适配器共用 `provisional_query` 参数校验与后端组合逻辑，保留 Windows 1 字符、macOS 2 字符的最短查询阈值差异，且 Spotlight 与 Ripgrep 共用 `normalize_roots` 校验并规范化搜索根目录。Core 复核冻结的范围、文件类型、排除规则和授权代次。示例和测试使用同一端口。

**退出标准。** 测试用一个预搜索端口替身覆盖错误、空结果、取消、部分结果、重复命中与越界拒绝。现行匹配排序、分页游标、稳定选中和权威遍历各有回归验证。真机按平台复验引擎可用、索引不可用和搜索目录授权变化三个场景。

## 4 将工具页面状态移出 LauncherView

**现状。** 基线的 `LauncherView` 有 58 个字段，`Screen` 有 12 个变体，窗口构造有 4 种 `ViewKind`。独立 Shelf 和 Tasks 窗口沿用根视图构造，仍建立设置和快捷键编辑器对象。部分工具已拥有独立模型和渲染文件，但输入、订阅、清理和焦点依然分散在根视图及控制器中。 [视图构造](../crates/anywhere-gpui/src/launcher/view/mod.rs) · [页面外壳](../crates/anywhere-gpui/src/launcher/view/page_shell.rs) · [独立窗口](../crates/anywhere-gpui/src/launcher/tool_windows.rs)

**实施。** 以 Browser 做首个完整页面切片，将页面状态、编辑器和订阅、选择与滚动、异步代次和离页释放交给同一页面所有者。根壳负责路由、共享窗口呈现、全局键盘策略和跨页焦点恢复。Shelf 和 Tasks 的独立窗口各自构造实际需要的页面状态，复用对应工具的操作逻辑。Web 文档窗口最后迁移，把关闭顺序、预览资源回收和焦点归还与候选项 1 的句柄契约配套验证。共享 GPUI 组件、主题 token 与本地化继续服务两端。 [Launcher 交互](launcher-interaction.md) · [界面设计](ui-design.md) · [系统预览](native-preview.md)

**实现结果。** `SearchTool` 持有工具页的查询模型、可选输入编辑器、订阅、选择、滚动及查询状态，并提供内聚的编辑器控制与清理接口；Browser、Application History 和 Web List 仅在 `Main` 构造输入编辑器，Clipboard 仅在 `Main`／`ClipboardShelf` 构造，Tasks 仅在 `Main`／`Tasks` 构造，`LauncherView.input` 亦仅在 `Main` 构造，独立窗口不再分配或复用无关编辑器。页面离页与进入设置共用 `retire_active_tool_screen` 回收流程，并在隐藏状态拦截 Browser 与 Web List 的迟到查询结果。

**退出标准。** 迁移后的页面可通过自身接口验证输入、选择、切换与清理。独立 Shelf／Tasks 不构造无关设置编辑器。根视图测试验证跨页返回和窗口路由，工具回归移入各页面。每个切片在 macOS 和 Windows 复验输入焦点、Esc、主窗隐藏与恢复、独立窗关闭，以及受影响的原生预览或 WebView 行为。视觉和交互方案的改动由其专题单独排期。 [UI 优化方案](ui-optimization-plan.md)

## 5 深化 ApplicationRuntime 装配

**现状。** `LauncherApplication` 在仓内只有 `Application` 一个实现，GPUI、集成测试和 SDK conformance 示例也有调用。`Application` 构造已接受平台适配器，`ApplicationRuntime::open` 仍直接选择原生平台。读取 Browser、应用历史等已装配的服务句柄目前要经过设置锁。 [Launcher 服务](../crates/anywhere-core/src/application/launcher_service.rs) · [前端运行时](../crates/anywhere-core/src/application/frontend_runtime/mod.rs) · [功能绑定](../crates/anywhere-core/src/features/services.rs)

**实施。** 先把运行时装配拆为产品默认入口和可注入 `Platform` 的构造路径，在临时数据目录用测试替身跑完整启动。再核对 trait 的公共导出与所有调用方，确认兼容范围后迁到 `Application` 固有方法。启动后身份固定的句柄可独立持有，可变配置、包存储和文档状态仍由对应所有者同步。逐个收窄返回 `MutexGuard` 的接口，并在宿主入口映射既有稳定错误码。 [设置服务](../crates/anywhere-core/src/application/settings_service.rs) · [插件包存储](../crates/anywhere-core/src/application/web_plugins/packages.rs)

**实现结果。** `ApplicationRuntime::open_with_platform` 走完整装配并接受平台替身。仓内调用迁至 `Application` 固有方法。运行时独立持有 Browser、历史与剪贴板句柄，工具窗共享服务。宿主通过具体操作读取设置、管理插件包或关闭 Web 文档。

**回归范围。** 测试替身能通过同一装配路径验证启动、设置发布、可选 Web 支持、错误降级以及工具窗共享服务与独立会话。每次删除转发方法前，先确认它承担的服务可见性、错误合同和兼容责任。

## 6 统一执行时效与文件搜索策略

**原基线核对。** 评审指出了时效校验漂移。当前执行请求已经检查会话、执行代次、目录版本及 Feature 策略快照身份，文件候选执行还检查范围和文件搜索策略代次。预览也检查文件搜索策略是否启用及其代次。两者的差异主要在于预览采用独立校验闭包，进程交接前也手写了一组较窄的检查。哪些策略对相应操作具有约束力，需要通过可控时序回归确认。 [请求冻结](../crates/anywhere-core/src/application/execution/request.rs) · [执行 worker](../crates/anywhere-core/src/application/execution/request/worker.rs) · [文件预览](../crates/anywhere-core/src/application/files/preview.rs)

**实施。** 基于现有 `ExecutionContext` 和 `ExecutionRequest` 收拢会话、执行代次、目录和 Feature 策略的共同校验。由各入口附加其实际所需的文件策略、菜单目标、选中对象或查询身份。文件搜索策略存储负责配置快照、代次及发布所需的短临界区，调用方使用操作接口。执行、预览、对象操作、首页快批与文件分页保留各自检查时点。已完成副作用的动作沿用成功结果与 Usage 记录语义。将普通执行、后台 Action、Web `ready`、List Action 的 Usage 落盘调用收口，保留各自记录触发点、幂等性和失败反馈。 [文件工作区](../crates/anywhere-core/src/application/files/workspace.rs) · [对象操作](../crates/anywhere-core/src/application/execution/objects.rs) · [首页异步候选](../crates/anywhere-core/src/application/session/sources.rs) · [执行结果](../crates/anywhere-core/src/application/execution/execute.rs)

**实现结果。** 执行、进程交接、预览和对象动作共用 `ExecutionValidity`。文件策略由 `FileSearchPolicies` 管理，并在同一临界区撤销旧扫描与已提交文件结果。首页候选和文件分页提交时复核代次。取消或过期的预览请求释放未交付的资源。各执行入口共用 Usage 写入方法。

**回归范围。** 用屏障或显式门闩固定「准备 → 策略变化 → 执行／发布」的顺序，逐项断言过期任务无副作用或无晚到发布，正常任务仍可完成。覆盖相同候选 ID 更换目标、隐藏后重新唤醒、文件目录权限变更、预览租约回收和 Usage 恰好一次。若只需局部修补即可收敛校验，则将文件组织调整留给后续切片。

## 验证与交付

**本轮自动化结果。** 以下结果为架构重构与 UI 优化合并后的最终执行记录：

- `scripts/check-gpui.sh` 通过，GPUI 366 项测试全部通过；`scripts/check.sh` 通过全部代码规范、生成物、本地化、文档、Rust 测试、Clippy、Web SDK／示例、插件包与架构检查。
- 文档检查覆盖 134 个 Markdown 文件和 1343 个本地链接；JSON 混合插件、后台 SDK、插件起始模板及完整 MiB 文本通道均通过对应 conformance。
- `git diff --check` 通过。Windows x64 交叉编译与 GitHub 托管检查由 PR 流水线给出结果；macOS／Windows 实机桌面验收当前仍为 `Pending`。

桌面验收按同一构建记录系统版本、引擎、输入设备与用户操作。macOS 和 Windows 的原生焦点、物理 IME、WebView、系统预览与索引故障恢复均为 `Pending`。启动与搜索耗时、内存和资源占用等性能对比为 `Pending`。

1. **每个 PR** 从相关模块测试开始。Web 代理和时效看 `anywhere-core`，搜索端口看 `anywhere-platform` 与 Core 文件搜索集成测试，宿主和页面看 `anywhere-gpui`。用 `rg` 核对旧符号的生产、测试、示例和公共导出后再删除。
2. **合入前** 跑 `scripts/check-gpui.sh`、`scripts/check.sh`。跨平台接口改动补 Windows x64 编译记录。配置默认值、Web 对外协议和交互由现有测试与受测平台回归验证。 [开发与构建](development.md) · [Windows 构建](windows.md)
3. **桌面验收** 记录相同提交的 macOS、Windows 受测构建、夹具、操作和结果。插件、文件搜索和页面切片的实机状态在执行前均记 `Pending`。涉及启动或搜索调度的切片，按同一 Release 配置和数据比较唤醒、首批搜索结果与资源占用。 [macOS 验收](test-acceptance-macos.md) · [Windows 验收](test-acceptance-windows.md) · [性能测量](performance.md)
4. **回滚与文档** 每个合并切片应可独立回退。出现错对象执行、撤销后仍有副作用、迟到回调改写当前页面或跨端主流程退化时，暂停后续迁移并回退相关切片。实现合入后更新架构入口及对应专题，交接中记录剩余调用方、验证命令和桌面证据。

### 桌面验收步骤

使用专用用户或测试机。按平台手册设置独立的 `ANYWHERE_DATA_DIR`，从待测包启动。记录 OS、架构、包内可执行文件的 SHA-256、IME 及 Web 运行时版本。准备两个可授权的目录和一个未授权目录，放入同名文本、PDF、PNG、隐藏文件和足量同前缀文件。准备测试剪贴板内容、浏览器测试标签页和一个有记录的应用历史来源。 [macOS 启动与夹具](test-acceptance-macos.md) · [Windows 启动与夹具](test-acceptance-windows.md)

1. **Web 代理。** 用真实键盘打开 JSON Workspace，输入含重复键、大整数和指数的 JSON，分别使用页面与后台命令复制结果。打开 Web List 并快速连输两组查询。用现有插件打开外链确认卡，分别按 Esc 和确认键。打开插件预览后关闭或替换文档。核对结果属于当前调用，关闭后返回焦点，旧文档的确认和预览资源已回收。macOS 检查 WebKit，Windows 检查 WebView2。
2. **请求与流。** Launcher 连续输入两个查询，等待第二个查询再执行选中项。切到设置，保存一个功能开关并模拟保存失败后重试。运行一个生成日志的测试任务，在 Tasks 中检查首次列表、最新输出、停止和移除。核对晚到回复不覆盖当前查询、设置错误和任务详情。
3. **文件搜索。** 在 macOS 依次选择 Spotlight、Combined 和直接遍历，在 Windows 依次选择 Everything、Combined 和直接遍历。对同一查询检查首批、遍历补齐与分页。停用相应索引或在索引缺失的环境重复操作。搜索进行中撤销目录 A，保留 B，再验证旧行、预览和执行资格均已撤销。
4. **工具页面。** 逐个打开 Browser、Clipboard、Application History、Tasks 和 Web List，输入查询、移动选择、打开操作面板，再用 Esc 返回，核对原输入焦点。另从状态项或托盘打开 Shelf 和 Tasks，单独关闭后继续使用主窗。分别在隐藏后 5 秒内和 16 秒后恢复主窗，核对查询保留及清理。用系统中文 IME 实测组合态输入和 Esc。
5. **运行时装配。** 用空数据目录验证启动和可用功能，保存设置后重启。在隔离目录中模拟 Usage 数据库不可读，核对启动可用且诊断可定位。Windows 在无 WebView2 Runtime 的夹具执行 Web 工具降级，再安装 Runtime 复验。Web 工具分窗后关闭其中一窗，检查另一窗会话和共享设置。
6. **执行时效。** 选中文件，变更授权、隐藏恢复或改动查询，再尝试旧候选动作。核对无旧目标被打开、复制或预览。执行一个有效动作并立即隐藏窗口，按 [Launcher 交互契约](launcher-interaction.md) 核对 Usage 只记录一次。
7. **性能。** 用相同 Release 配置、夹具、机器及操作序列对比基线与重构构建。分别记录唤醒、首批结果的 p50 和 p95，以及空闲、运行中、关闭工具后资源占用，同时记录样本数和取消或错误次数。 [性能测量流程](performance.md)

两平台逐项记录 `Pass`、`Fail` 或 `Pending`，并附实际步骤、结果与证据。
