# 架构

Anywhere 是 macOS 15+ 与 Windows 11 x64 共用的 GPUI 桌面程序。Rust Core 决定 Context、候选匹配与排序、授权、执行和持久化语义。GPUI 持有页面、焦点、窗口和输入状态，消费不可变快照并提交用户意图。

文档入口见 [docs/README.md](README.md)，语言与生成物规范见 [code-style.md](code-style.md)。构建、生成和检查入口位于 `scripts/`。

## 依赖与边界

```mermaid
flowchart TD
    Desktop["anywhere-gpui · 页面、宿主桥与窗口"] --> Core["anywhere-core · 用例、领域与持久化"]
    Desktop --> Platform["anywhere-platform · 能力接口与系统适配"]
    Desktop --> Protocol["anywhere-protocol · 可序列化边界类型"]
    Core --> Protocol
    Core --> Search["anywhere-search · 匹配、拼音与评分"]
    Core --> Plugin["anywhere-plugin · 清单与归档校验"]
    Core --> Platform
    Search --> Protocol
    Plugin --> Protocol
    SDK["plugins/plugin-sdk"] -. 打包 .-> Plugin
```

| 层 | 当前职责 | 依赖约束 |
| --- | --- | --- |
| `anywhere-protocol` | Context、Candidate、Launcher、执行、Web 与原生插件的传输模型 | 不依赖 UI 或 OS |
| `anywhere-search` | 查询归一化、拼音、匹配等级与数值评分 | 仅依赖协议，可独立编译 |
| `anywhere-plugin` | Web 与原生插件清单、归档、路径和资源校验 | 只验证包，不执行插件 |
| `anywhere-platform` | 目录、应用、菜单、剪贴板、文件搜索、浏览器、进程等窄能力接口及双平台适配 | OS 差异留在适配器 |
| `anywhere-core/core` | Context、Action、候选组合、排序、SessionFacts、执行会话与同步原语 | 生产模块不依赖 Application、Feature 或 Persistence |
| `anywhere-core/application` | 激活、查询、快照、执行、目录发布、插件和进程级装配 | 协调领域对象，不决定窗口与像素 |
| `anywhere-core/features` | 第一方领域的静态注册、Provider、Action 与服务协议 | 不依赖 Application 或具体 Persistence |
| `anywhere-core/persistence` | SQLite、配置文件和插件包存储 | 不回调 Application |
| `anywhere-gpui` | 桌面壳、GPUI 页面、宿主请求、窗口与系统桥 | 消费 Core 语义，不复制业务策略 |
| `plugins/plugin-sdk` | Web 与原生插件 TypeScript 接口、构建模板和类型 | 运行权限由 Rust 宿主授予 |

根 `Cargo.toml` 的六个产品成员均位于 `crates/<name>/`。`crates/vendor/` 只存放补丁依赖。`scripts/check-architecture.py` 检查实际 Cargo 依赖和模块导入，共享锁的中毒处理通过 `core/sync.rs` 统一处理。

## 进程、窗口与所有权

`crates/anywhere-core/src/application/frontend_runtime/` 提供与具体前端解耦的进程装配。`ApplicationRuntime::open` 选择本机 Platform，`open_with_platform` 接收注入实现。运行时持有共享的 Application、设置、剪贴板、应用历史、浏览器和插件包服务。每个窗口拥有自己的 Application 会话，独立工具窗口从主窗口复制共享服务并建立独立会话范围。

`crates/anywhere-gpui/src/main.rs` 进入 `app.rs`。`app.rs` 创建主窗口与 `ProductShell`，`app/startup.rs` 完成后台运行时交接，`app/events.rs` 路由热键、状态栏和平台事件，`app/windows.rs` 定义主窗与独立窗口选项。界面的 Launch 主窗口、工具页和设置共用主窗，Clipboard Shelf 与 Running Tasks 使用独立窗口。`host/runtime/mod.rs` 的 `LiveLauncher` 在 blocking runtime 上调用 Core，并通过 `HostRequest` 返回结果。Launcher 快照使用 `watch` 发布最新不可变状态。

`launcher/view/live_state.rs` 持有当前 Session、revision 和请求代次，`launcher/snapshot_gate.rs` 丢弃过期快照。主窗隐藏最多按 `LAUNCHER_RETENTION_MS` 保留输入，同时立即撤销执行资格。工具窗口关闭时释放自身会话、预览、宿主列表和插件工作区。

## 业务主链路

1. `application/session/activate.rs` 为一次激活冻结前台应用身份，建立 `SessionId`，并启动受策略约束的 Context 捕获。
2. `features/<domain>` 注册 Provider、Action 和候选来源。`core/context` 求值 Provider 图，`core/action` 判断适用性与可用性，`anywhere-search` 提供匹配与评分。
3. `application/session/resolver.rs` 在锁外准备结果，在锁内核对 Session、`Revision`、`SnapshotSeq` 与目录或执行代次。`resolver/publication.rs` 发布 `Arc<LauncherState>`。
4. `application/execution/request.rs` 在入队前冻结候选、目标、来源、功能策略和授权版本。`request/worker.rs` 执行阻塞工作、Web 或进程交接并记录 Usage。
5. 宿主按 `ActionResult` 更新页面、打开目标、显示任务或发起延迟隐藏。已启动的进程由 `core/execution` 的会话管理器持有。

排序由 Rust 决定。空动作列表比较 Usage、最近使用、相关性和稳定 ID。关键词搜索、文件结果和应用历史使用各自的结果契约。GPUI 只按当前 Scope 过滤可见项并限制渲染行数。

## 模块职责

| 模块 | 当前所有权 |
| --- | --- |
| `anywhere-core/src/core/` | Context 注册与 Provider 图、Action 描述与匹配、搜索组合、Usage 排序、SessionFacts、执行会话和共享同步 |
| `application/session/` | 激活、来源捕获、查询修订、来源取消、快照组装与发布、独立工具窗口 |
| `application/execution/` | 冻结执行请求、工作线程、文件、对象与历史对象动作、结果映射 |
| `application/catalog/` | 编译期功能目录、贡献选择、应用索引、菜单动作、快捷键和启动装配 |
| `application/files/` | 文件工作区、查询持久化和预览资格 |
| `features/filesystem/` | 扫描寿命、范围检查、记录格式、遍历、字节预算、进度、分页和连续外部排序 |
| `features/` | 应用、文本、文件、URL、Git、开发动作、Current App 动作、剪贴板、应用历史和浏览器等领域 |
| `persistence/` | Usage、设置、剪贴板、应用历史、浏览器历史、模块 KV、Web 与原生插件包的有界存储 |
| `application/frontend_runtime/` | 进程级共享服务、设置、包存储、每窗口 Application 与 `WebList` 路由 |
| `application/application_history/` | 应用历史来源目录、定义校验、受限转换脚本和对象动作编排 |
| `features/app_actions/` | 当前应用菜单的发现、目录和动作转换 |

第一方功能是 `features/module.rs` 与 `features/contribution.rs` 描述的编译模块。`features/catalog.rs` 汇总静态贡献，`application/catalog/features.rs` 负责进程内选择与发布。目录、授权或定义变化会推进执行代次并撤销旧执行资格。

## GPUI 页面与宿主桥

`launcher/view/mod.rs` 是页面路由和跨页状态入口。当前页面包括 Launcher、File Search、Clipboard、Clipboard Shelf、Application History、Browser Workbench、Tasks、Web Packages、Web List、Plugin Workspace、Text Pad、Unsupported Tool 和 Settings。每个工具在独立子目录中并置模型、控制器、交互与渲染。`page_state.rs` 提供共享搜索状态，`state.rs` 提供内置预览、图标、滚动和窗口驻留状态，`preview.rs` 与 `preview_content.rs` 提供双平台统一的纯 Rust / GPUI 内置文件与剪贴板预览，`settings/` 保存草稿、确认、保存与关闭决策。启动器的执行中进度与告警反馈通过列表底部的轻量化状态栏呈现，避免挤动候选结果。

`launcher/model.rs` 与 `presentation.rs` 负责快照到行的投影，`components/` 提供共享控件。工具栏、快捷键、焦点和 IME 路由分别位于 `actions.rs`、`keyboard.rs`、`editor.rs` 与 `input.rs`。新第一方工具通过静态注册和 `HostView::NativeTool` 进入页面。

`host/runtime/` 按能力拆分 Launcher、Actions、Settings、Clipboard、Application History、Browser、Tasks、Web、Native 与 Plugin Workspace 请求。`host/native_window.rs`、`preferences.rs`、`hotkeys.rs`、`login_item.rs` 和 `directory_access.rs` 处理系统效果，`runtime_support.rs` 负责领域值到 GPUI 状态的投影。

主窗口、剪贴板浮窗、任务窗口与独立工具在创建和外观变化时调用 `platform::sync_product_backdrop`。macOS 26 及以上通过运行时查找 `NSGlassEffectView`，把一个可随窗口缩放的玻璃视图放在 GPUI 后方。挂载成功后 GPUI 使用 `Transparent`，保留根视图的可读性底色。旧版系统、挂载失败和 Windows 沿用 `Blurred`。减少透明度或增强对比度时移除玻璃并使用 `Opaque`。切换材质不更换内容视图或输入响应者。

macOS 与 Windows 的平台适配与桌面验收工具均由 Rust 实现，不再包含自有 Objective-C、Swift 或 WebView 桥接。

`platform/` 仅保留最小的系统集成边界：macOS AppKit 窗口、状态栏、材质、登录项，以及 Windows 托盘、窗口、材质、登录项与单实例交接。所有页面、弹窗、状态提示和文件/剪贴板预览均由纯 GPUI 渲染。`launcher/view/web/` 持有包管理审批状态，不再挂载 WebView。

设计值来自 `resources/design-tokens.json`，文件类型来自 `resources/file-types.json`，文案来自 `resources/localization/`。Rust 投影、SDK 样式令牌与目录产物由生成器维护，手写源码不直接修改生成结果。

## 插件运行时

`anywhere-plugin/src/archive.rs` 统一校验 ZIP 结构、路径冲突、资源大小和内容摘要。`manifest.rs` 提供通用字段校验，`native/` 和 `web/` 分别定义清单结构校验、入口限制、资源类型和摘要前缀。

原生插件使用 API 1 清单。`application/native_plugins/packages.rs` 管理审批、启停、回滚和目录发布，`catalog.rs` 注册类型化 Context、命令与解析器。`service.rs` 为每次调用持有授权、会话和包摘要。`buffers.rs` 保存按 session、page 与 generation 隔离的有界文本，`workspace.rs` 用纯 Rust 管理草稿、公式、请求令牌和复制资格。`runtime.rs` 在单事件 QuickJS VM 中执行处理器，文本只通过宿主回调与不透明 `TextHandle` 流转。`launcher/view/plugin_workspace/` 提供通用原生工作台与编辑器适配，不创建 WebView。

API 2 插件由 `application/web_plugins/` 管理包授权、Context 投影、Rust capability broker、一次性 QuickJS 后台命令和 `WebList`，`launcher/view/web_list/` 渲染宿主列表。`legacy-webview` 已完全移除，历史 `runtime: "webview"` 命令会被拒绝执行。`Screen::WebPackages` 的 All、Web 与 Native 三个页签共用列表与卸载确认。刷新列表时按包 ID 保留选中项，安装来源标识或摘要变化会取消待确认的卸载操作。

两条路径都经过摘要校验、安装授权、执行代次和显式能力代理。第三方 Context 类型使用 `plugin.<package-id>.*`。脚本输出不会获得原生文件资格。Web 文档通过 Rust 签发的调用句柄访问，原生文本通过宿主 buffer scope 访问。包停用、更新、卸载、窗口换代或会话过期后，旧回复、旧句柄和旧动作令牌都不能影响当前状态。

## 稳定契约

- Scope 只过滤动作，Context 决定适用性。缺失某项系统权限时移除对应来源或菜单，其余能力继续可用。
- 每个异步结果在发布前核对 Session、revision、snapshot 游标和目录版本。每个动作在执行前核对授权、候选、来源与目标版本。
- 文件、目录、工作区文件和远程 URI 保持不同对象类型。歧义应用或多个工作区根不能被静默猜测。
- Launcher Usage、应用历史和剪贴板历史是三份独立数据，不合并为全局活动日志。
- 窗口关闭动作先清理内置预览、宿主列表或插件工作区，再隐藏窗口。迟到回调不能操作已替换的页面或会话。
- 所有不可信边界数据先进入 Rust 验证。插件权限、路径范围和资源预算由宿主所有者签发并复验。
