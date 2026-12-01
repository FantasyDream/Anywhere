# Anywhere 产品路线图

2026-11-30 更新。当前已发布开发预览为 [`v0.15.0`](https://github.com/FantasyDream/Anywhere/releases/tag/v0.15.0)（基线 `main@8e23745c`，含 macOS 15+ Apple Silicon / Intel、Windows 11 x64 与 API 2 插件 SDK）；当前工作树在此基线上完成了 **V0.15.1-pre** 的四项近期增强（见下节）。以下路线图规划后续阶段至 V1.0 正式发布及 Post-1.0 演进；产品功能在双平台共用源码同步推进，正式分发就绪按平台各自门槛独立验收。[当前交付范围](mvp-gpui.md)

## 当前基线与实机状态

| 维度 | 当前状态 | 说明与核对入口 |
| --- | --- | --- |
| **共享工程与工作树** | `V0.15.0` 已发布；工作树包含 `V0.15.1-pre` 四项增量（未发布） | 已覆盖关键词搜文件入口、Finder/Explorer 同名目录标识、应用历史同名区分与 JSON Workspace 0.7.4 无损格式化。[GPUI 交付范围](mvp-gpui.md) |
| **macOS 15+ 实机桌验** | 目标构建完整桌验仍为 **Pending** | 自动化门禁与本地包签名正常，但真实热键、物理中文 IME、Quick Look、VoiceOver、WebKit 与新增量仍待实机矩阵记录。[macOS 桌面验收](test-acceptance-macos.md) |
| **Windows 11 x64 实机桌验** | 实机基线停留在 `0f18732`（r15/r16） | 早于 Web 插件 Phase 1（`c466894b`）、UI 统一重构（`6e67b025`）及本轮工作树增量；需按同一提交刷新。[Windows 功能进度](windows-progress.md) · [Windows 桌面验收](test-acceptance-windows.md) |
| **Web 插件（Phase 1）** | 11 项任务源码与隔离检查已实现，双平台桌验 **Pending** | API 2 / protocol 2、Node 22 CLI、双 Mock、三通道交互与四入口安装尚缺实机 WebKit / WebView2 记录。[Phase 1 实现交接](web-plugin-phase-1.md#实现交接) |
| **整 App 性能基线** | 尚无已发布的 GPUI 整 App 基线 | 需在同一 Release 构建采集冷/暖 `hotkey_to_visible_ms`、查询 p50/p95 及 1s / 16s / 再唤醒主进程与 helper footprint。[性能指南](performance.md) |

## 产品定位参照与取舍

| 产品 | 用户可以怎样完成任务 | Anywhere 的取舍 |
| --- | --- | --- |
| Spotlight | 在搜索过程中可直接切到文件类别，再定位或预览结果。[Apple 搜索分类](https://support.apple.com/en-euro/guide/mac-help/mchl4d69efd3/mac) · [Apple 搜索结果操作](https://support.apple.com/zh-cn/guide/mac-help/mchlp1008/mac) | 已接入从全局搜索显式转入文件页的入口，沿用 Anywhere 文件页、数字键执行与 Esc 返回链路；不改变默认普通 Enter 行为。 |
| Raycast | 文件可以直接出现在 Root Search，也能进入独立文件页，两处都提供针对所选文件的动作。[Raycast File Search](https://manual.raycast.com/file-search) | 先通过显式切入文件页验证跨端收益；首页直接出少量文件作为后续受控预研项，须先解决时延、授权复核与迟到结果抢占选择问题。 |
| uTools | 超级面板依据选中的文本、文件或窗口匹配处理方式，无需先记住工具名。[uTools 超级面板](https://www.u-tools.cn/plugins/topic/44/index.html) | 把「手上已有对象」交给 Current App；以复制路径、恢复工作区和处理选中 JSON 三条主线检验动作可发现性与目标准确性。 |

## Stage 0：V0.15.1-pre 已接入增量（待收口与提交）

工作树已完成以下四项改动的代码与自动化回归，具体桌面验证夹具与步骤归档在两端验收清单中，本页不再重复测试步骤：

| 增量 | 源码落地状态 | 设计契约与验收用例 |
| --- | --- | --- |
| **全局关键词直接搜文件** | 源码与单测已接入（支持搜索框旁「文件」按钮、`Shift+Enter` 统一覆盖有结果与零结果，返回恢复原查询与选中项） | [文件搜索入口](file-search.md#入口与界面) · `FILE-025` / `W-FILE-06`（Pending） |
| **Finder / Explorer 同名目录动作辨识** | 源码与单测已接入（区分「当前目录」与「所选目录」，长路径优先保留尾部并绑定原始执行路径） | [Launcher 对象操作](launcher-interaction.md#推荐搜索浏览与对象操作) · `CTX-016` / `W-CTX-05`（Pending） |
| **应用历史同名工作区区分与旧行失效** | 源码与单测已接入（同缩写路径展开区分目录片段，查询刷新期间拦截旧行操作与迟到点击） | [应用历史](application-history.md) · `HIST-021` / `W-HIST-02`（Pending） |
| **JSON Workspace 0.7.4 无损格式化** | 源码与单测已接入（空公式时保持 token 级原样格式化，保留重复键、大整数、超大指数与转义） | [JSON Workspace 用法](usage.md#4-web-工具与-json-workspace预览) · `JSON-017` / `W-WEB-05`（Pending） |

## 后续实现路线（V0.15.1 → V1.0.0）

| 阶段 | 目标版本 | 核心目标 | 退出门槛（Done 标准） |
| --- | --- | --- | --- |
| **Stage 1** | `V0.15.1` | 冻结新功能，清零双平台实机验债与首个 Release 性能基线 | 双端无未修 P0 缺陷；M1/M2 与插件 Phase 1 桌验完成；性能样本落盘 |
| **Stage 2** | `V0.16.0` | 小范围双平台试用、日常高频缺口补齐、B0 与首页文件预研 | 达成试用复用信号与外部作者建包闭环；B0 与首页文件出 Go/No-Go 结论 |
| **Stage 3** | `V0.17.0` | 核心能力纵深扩展（浏览器 / 首页文件主线 + Web 插件 Phase 2） | 新能力遵守稳定契约 1–8；多 Profile/多窗口夹具与试点插件双端通过 |
| **Stage 4** | `V0.18.0 / V1.0-rc` | 正式分发基建、无障碍矩阵与长稳可靠性收尾（两平台独立达标） | 对应平台签名/公证/安装器/升级回退与辅助技术矩阵全过 |
| **Stage 5** | `V1.0.0` | 正式版发布，切换 GitHub `latest` 并冻结 API 2 SDK | 首个非 pre-release 发行上线，公开文档与支持边界同步到位 |

---

### Stage 1 · V0.15.1：双平台物理验债与性能基线

在连续叠加 Web 插件 Phase 1（`c466894b`）、UI 统一重构（`6e67b025`）和本轮增量后，先暂停引入新功能，用同一个提交切出双端候选包清零实机债务：

1. **macOS 15+ 完整桌验**：按 [macOS 桌面验收](test-acceptance-macos.md) 执行 P0/P1 核心矩阵，重点覆盖 `FILE-025`、`CTX-016`、`HIST-021`、`JSON-017`、物理中文 IME、Quick Look、Clipboard Shelf、登录项，以及 [Web 插件 Phase 1 验收矩阵](web-plugin-phase-1.md#逐项验收矩阵) 中的四个试点包与系统双击安装。
2. **Windows 11 x64 基线刷新**：基于最新源码刷新 `0f18732`（r15/r16）后的实机记录，补齐 UI 统一重构影响面、`W-FILE-04` 五引擎（Combined / Everything / Windows Search / Ripgrep / 直接遍历）矩阵、`W-CTX-05` Explorer 多标签、`W-WEB-02/05` WebView2 遮挡确认卡与四入口安装、默认数据目录单实例、托盘退出与 QuickLook 窗口关闭。
3. **首个 Release 性能与资源基线**：按 [性能指南](performance.md) 在固定测试数据下采集冷/暖唤醒 `hotkey_to_visible_ms`、普通搜索与文件搜索 p50/p95、隐藏 1s / 16s / 再唤醒的主进程及 WebView helper footprint 趋势，作为后续变更的对照基线。
4. **退出门槛**：双端无未解决的错对象执行、越权、卡焦点、丢首键或主流程崩溃；[UI 优化方案](ui-optimization-plan.md) 涉及的主题与无障碍对比度抽检完成。

---

### Stage 2 · V0.16.0：双平台小范围试用、高频缺口补齐与前置预研

在稳定基线上展开真实工作流验证，同时补齐已有专题文档明确列出的高频功能缺口，并为下一阶段做低成本技术预研：

1. **低摩擦内测交付与 5 人试用**：
   - 在正式公证与签名安装器完成前，随试用包提供明确的双平台首次启动指引（macOS 自签允许与 Windows 依赖自检），避免安装摩擦掩盖产品问题。
   - 组织约 5 名开发者进行一周双平台日常试用（方法参考 [产品发展调研](research/product-direction-2026-11-18.md)，仅沿用其任务对比与观测口径，范围已扩展至双平台），并邀请至少 1 名外部作者使用 API 2 SDK 与 Node 22 CLI 完成「建包 → Mock → 打包 → 安装 → 更新 → 回滚」。
   - **信号门槛**：至少 4/5 试用者独立完成路径复制、工作区恢复、JSON 处理或关键词搜文件等核心任务，且至少 3/5 在不同天主动复用；发现同名错选、拼音别名缺失或排序摩擦优先修复。
2. **补齐既有高频工作流缺口**：
   - **应用历史多实例与 Windows 18 来源核验**：已完成同一应用**多安装实例选择器**的源码实现与 Core/GPUI 单元回归（设置页按真实检测路径列出多安装候选、未选/失效仍拒绝猜测，尚待双端桌面实测与 Windows 18 个内置来源默认路径检测及原应用打开实测；独立 Profile 多配置文件聚合不在此项范围）。[应用历史来源指南](application-history-sources.md)
   - **编辑器工作区目录采集**：已完成基于本地私有会话桥接的 **Editor Context Bridge** 与 [Anywhere Editor Companion](../packages/editor-companion/README.md)（支持 VS Code / Insiders / Cursor / Windsurf / VSCodium，含进程归属校验、焦点过渡保护、多根目录歧义拦截与远端剔除）以及 Windows IDEA 窗口标题识别源码接入，并已通过平台层、Node 扩展及 Core MVP 集成测试；尚待在 macOS / Windows 实机侧加载 VS Code / Cursor 扩展完成桌面验收，独立 `Cursor Agents` 聊天窗及 ChatGPT / Codex 仍未接入。[开发动作](developer-actions.md)
3. **两项非阻塞并行预研（已完成工程决策文档与原型落地）**：
   - **首页受控文件命中**：已完成设计评估并按 opt-in 开关落地到 Stage 3 主线 A（默认关闭，仅快批命中的授权文件以 `[620.0, 940.0]` 分段排在应用与动作下方）。
   - **浏览器工作台 B0 可行性**：已产出 Chrome / Edge 跨 macOS 与 Windows 的能力、安全与降级矩阵。[B0 可行性矩阵](research/browser-workbench-b0.md)

---

### Stage 3 · V0.17.0：核心能力纵深扩展（两条并行主线）

两条主线的源码级能力与核心回归已逐步完成；真机桌面交互与跨平台安装包验收仍统一纳入 Stage 1 / Stage 4 桌验矩阵执行：

1. **主线 A · 搜索纵深与浏览器工作台（源码及自动化回归已完成，桌验 Pending）**：
   - **首页受控文件命中**：在 Settings -> Search 中提供默认关闭的 `home_search_files` 开关；开启后仅通过快批索引在当前空白 Scope 返回最多 5 个常规文件命中，严格低于匹配的应用和动作（`[620.0, 940.0]` 对比 `>= 1000.0`），保持迟到结果不抢占选择，执行前二次校验路径与授权范围。[文件搜索](file-search.md)
   - **浏览器工作台 B0–B3**：按[独立浏览器规划](browser-feature.md)交付独立第一方 Feature 与共用 GPUI 页面 `Screen::BrowserWorkbench`（覆盖 Chrome / Edge；真实多 Profile 与自动化权限仍需实机桌验）：
     - **B1 实时 Tab 管理**：macOS 通过 PID 绑定的静态 AppleScript 子程序读取并校验 `(pid, instance_id, window_id, tab_id)` 完成切换与需确认的单项关闭（保留同 URL 多标签）；Windows 因无安全多标签接口按 `UnsupportedPlatform` 明示降级。
     - **B2 书签**：读取 `Local State` + 多 Profile `Bookmarks` JSON 与嵌套文件夹路径，保留同 URL 跨 Profile / 文件夹独立条目，仅放行 `http`/`https` 并经 `--profile-directory` 打开来源浏览器。
     - **B3 历史记录**：按需在 SQLite 只读事务中查询各 Profile 的 `History`，支持 WebKit 微秒时间、拼音、长尾筛选与取消。锁库时提示重新查询。
2. **主线 B · Web 插件 Phase 2（按[插件演进定案](web-plugin-evolution.md)完成，定域 HTTP 仅完成评估）**：
   - **命令内原生列表**：已扩展 `PluginRuntime::List`、`HostView::WebList`、`defineListCommand` SDK 门面、GPUI `Screen::WebList` 与 `dev.example.quick-snippets` 试点包（query 阶段强制只读 broker）。
   - **File Search `⌘K` 单文件句柄**：已扩展 `authorize_single_file` 与上下文投影，使文件搜索选中常规文件可经 `⌘K` 向授权 Web 命令开放 `resources.stat` / `resources.readText` / `preview.open`。
   - **缩窄目录发布撤销粒度**：已按 `(package_id, digest, manifest/source)` 精确撤销并恢复未变更包的运行中 Web / List 会话。
   - **定域 HTTP 与系统凭据评估**：已完成架构、传输与盲代换系统凭据安全边界评估；实际运行时能力仍严格延后，等待外部插件试用明确需求后再行立项。[定域 HTTP 与凭据评估](research/web-plugin-http-credentials.md)

---

### Stage 4 · V0.18.0 / V1.0-rc：分发基建、无障碍与可靠性达标

共享功能继续从同一源码提交打包；**macOS 15+ 与 Windows 11 x64 按各自桌面矩阵和正式分发门槛独立判定 V1.0 就绪**，一方达到即可推进发布，不互相阻塞。[发布检查](releasing.md)

2026-12-01：正式候选包工程已接入 macOS Developer ID、公证和票据装订，以及 Windows Authenticode / WiX MSI。发布凭据、实际候选包构建与干净机器验收待完成。[候选包流程](releasing.md#正式候选包)

| 平台 | 桌面体验与无障碍门槛 | 正式分发、安装与升级门槛 |
| --- | --- | --- |
| **macOS 15+** | 在真实应用中完成热键、物理中文 IME、Accessibility 与 **VoiceOver**（`UI-011`）、多显示器/Space、Quick Look、WebKit、登录项与性能基线。 | Apple Silicon（arm64）与 Intel（x86_64）核对身份、签名和摘要；CI 接入 **Developer ID 签名 + Apple 公证**；在干净机器验证首次安装、保留数据跨版本升级、失败回退与卸载。[macOS 桌验](test-acceptance-macos.md) · [发布检查](releasing.md) |
| **Windows 11 x64** | 完成默认数据目录单实例、托盘退出与 Explorer 重启恢复、登录启动、物理中文 IME、混合 DPI 双屏、**讲述人**（`W-UI-01`）及外部 QuickLook 已启动/缺失矩阵。 | 提供 **Authenticode 签名正式安装包**（如 MSIX / WiX / Inno，保留便携 ZIP 选项）；在干净 Windows 11 VM 验证 VC++ 运行库与 WebView2 缺失提示/引导恢复，实测首次安装、保留配置升级、回退与卸载。[Windows 进度](windows-progress.md) · [Windows 桌验](test-acceptance-windows.md) |

两端共同收敛以下可靠性与安全底线：
- **有界降级与存储恢复**：部分授权或慢来源下搜索与其他动作不阻塞；文件搜索、剪贴板、应用历史与 Usage 的容量上限、取消与磁盘写失败恢复全通过。
- **长稳资源与安全边界**：8 小时/百轮开关回归下主进程与 WebKit / WebView2 helper 无未解释持续增长；插件撤销与卸载彻底清理绑定及私有 KV；启用仓库分支保护与 [SECURITY.md](../SECURITY.md) 私密漏洞提交通道。

---

### Stage 5 · V1.0.0：正式发布

- 正式版草稿的 Actions 资产暂存已接入工作树。支持按已通过验收的平台校验候选包和 SDK，并核对上传后的附件。[正式版草稿与资产](releasing.md#正式版草稿与资产)
- 对已通过 Stage 4 全部门槛的平台发布首个正式版（非 pre-release），正式将 GitHub Releases 的 `latest` 标签从历史 `V0.3`（2026-09-18）切换至 `V1.0.0`。[发布检查](releasing.md)
- 发布冻结稳定契约的 API 2（或向后兼容 2.x）插件 SDK、开发者文档与支持边界说明。

---

## Post-1.0 演进池与启动条件（不阻塞 V1.0）

| 候选方向 | 启动条件与边界约束 |
| --- | --- |
| **浏览器 B4 与更多浏览器** | B1–B3 稳定后按需求增加 Tab 固定/移动窗口/静音/批量整理及 Safari / Firefox 支持，继续禁止猜测索引或合并多 Profile。 |
| **自定义快捷动作与参数化工作流** | 试用中出现高频重复动作组合后，以固定对象或保存命令启动，沿用执行前版本与权限复验。[架构](architecture.md) |
| **应用历史扩展** | 增加 Obsidian 最近笔记、更多读取器格式时，保持单 Vault 授权绑定与有界只读。[应用历史来源](application-history-sources.md) |
| **插件生态升级（解包 HMR / 进程隔离 / 插件市场）** | 有持续第三方作者群体且调试、分发、资源隔离痛点明确后再推进；市场需先具备发布者签名、审核、撤销与更新回滚体系。[插件演进](web-plugin-evolution.md) |
| **交互式 PTY / 选中对象 AI / OCR / 翻译** | 先以定域 HTTP 插件或现有任务输出验证高频场景，再单独评估交互流控、权限与进程成本，不膨胀 Core 表面。 |
| **自动更新与 Linux GPUI 桌面** | 自动更新须建立在签名升级与失败回退已成熟之后；Linux 桌面须有稳定维护者持续执行其原生桌面矩阵后再立项。 |

## 稳定契约

1. 采集种子与 Provider 派生分开；冻结来源应用身份。
2. `BusinessActionId`、`CandidateId`、Session / revision 和 ExecutionSession 身份分工明确。
3. Context 正文、文件路径和剪贴板内容不进入命令 Usage。
4. 查询发布和执行分别复验版本、资源和权限；成功副作用照常记录 Usage。
5. Context、搜索、进程、输出和缓存分别限额；取消不提前释放仍在运行的 I/O。
6. Launcher 短暂显示；Running Tasks、Shelf、Quick Look 和 Web 文档有各自寿命。
7. 不可用菜单隐藏；缺少 Accessibility 权限不阻断其他动作。
8. 文件、目录、工作区文件和远端 URI 不混为可猜测的字符串。

Menu 重扫和旧绑定安全见 [Current App 菜单](current-app-actions.md)。

## 历史

已完成阶段的逐构建证据保留在 [归档](archive/README.md)。历史构建、框架、性能数字和远程发布包不能作为当前 GPUI 的实现或验收证明。
