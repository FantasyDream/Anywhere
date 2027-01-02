# Anywhere 当前实现

本文按当前工作区源码整理，是项目能力的总览；具体模块边界以[架构说明](architecture.md)为准，用户操作见[使用指南](usage.md)，开发命令见[开发与构建](development.md)。

## 产品与平台

Anywhere 是 macOS 15+ 与 Windows 11 x64 共用的 GPUI 桌面启动器。按全局快捷键可搜索应用、文件和工具；按当前应用快捷键可读取前台应用、选中文本、文件或 URL，并列出对当前对象可执行的动作。

六个 Rust 产品包位于 `crates/`：

| 包 | 职责 |
| --- | --- |
| `anywhere-protocol` | Context、Candidate、Launcher、执行与插件边界的可序列化类型 |
| `anywhere-search` | 查询归一化、拼音、匹配和数值评分 |
| `anywhere-plugin` | Web 与原生插件的清单、归档、路径和资源校验 |
| `anywhere-platform` | 平台能力 trait 与 macOS、Windows 的 Rust 实现 |
| `anywhere-core` | Context、Action、候选组合、排序、会话、执行、静态功能模块与持久化 |
| `anywhere-gpui` | 桌面壳、页面、输入与焦点、窗口、系统桥与原生插件工作台 |

`plugins/plugin-sdk/` 是 TypeScript 插件 SDK、模板与构建工具，`plugins/examples/` 提供示例插件，`plugins/editor-companion/` 提供编辑器工作区采集扩展。`resources/` 是共享设计令牌、文件类型、本地化和插件 schema 的输入，生成物通过 `scripts/` 中的生成器维护。

## 平台适配现状

第一方平台实现全部为 Rust，不再包含自有 Objective-C、Swift、C/C++ 桥或 AppleScript 源码。macOS 通过 `objc2` 直接调用 AppKit、Foundation、辅助功能与 Apple Event；Windows 通过 `windows` / `windows-sys` 调用 Win32、Shell、UI Automation 与注册表。桌面验收、截图和图标生成使用独立的 Rust 工具工作区 [scripts/macos-tools](../scripts/macos-tools/Cargo.toml)。

| 能力 | macOS | Windows |
| --- | --- | --- |
| 应用目录、启动、图标与版本 | 应用包扫描、复用运行实例、共享中英别名、PNG/BGRA 图标与版本读取 | 开始菜单/UWP/自定义路径扫描、启动、共享中英别名、PNG/BGRA 图标与 PE 文件版本读取 |
| 当前应用与上下文 | 前台应用、Accessibility 菜单、Finder 选中项、选中文本、编辑器目录、浏览器当前 URL | 前台窗口、标准 Win32 菜单 + UI Automation 菜单回退、Explorer 选中项、UIA 选中文本、编辑器目录、浏览器当前 URL |
| 文件搜索 | Lightfind（默认）与 Ripgrep，Core 校验范围并按预算遍历 | 同左 |
| 文件与剪贴板预览 | 跨平台纯 Rust / GPUI 内置预览（图片、文本/代码复制、目录、多文件与元数据） | 同左（无需安装第三方 QuickLook） |
| 剪贴板 | 文本、文件、通用系统格式、权限与变更代次、历史 | 文本、文件、HTML、RTF、PNG/BMP、变更代次、历史 |
| 浏览器工作台 | Chrome/Edge 书签、历史、Profile 打开；Apple Event 实时标签页列出、激活、关闭 | Chrome/Edge 书签、历史、Profile 打开；UI Automation 实时标签页列出、激活、关闭 |
| 终端打开 | 系统 Terminal | 优先 Windows Terminal（`wt.exe`），回退 PowerShell 7（`pwsh.exe`）与 `cmd.exe` |
| 应用历史 | 内置来源读取与打开；可把 Obsidian 仓库投递到选定的 Obsidian 安装 | 内置来源读取与打开；Obsidian 仓库的精确安装投递暂不支持 |
| 系统集成 | 状态栏菜单、登录项、全局快捷键、TCC 权限、安全作用域目录书签 | 托盘、注册表登录项、全局快捷键、任务/设置窗口样式、单实例与安装包交接 |
| 窗口材质 | macOS 26+ 尝试原生玻璃效果，失败或降低透明度时回退 GPUI `Blurred` / `Opaque` | 使用 GPUI 的窗口背景、DWM 圆角/深色标题栏与不透明回退 |

双平台已统一核心界面、内置预览、共享应用别名、浏览器实时标签页与现代应用菜单发现；Windows 剩余已知差距主要是 Obsidian 仓库精确安装投递，以及非活动标签页在无浏览器扩展时受 UIA 限制仅展示标题（活动标签页同步展示 URL）。

## 运行架构

Rust Core 决定 Context、候选匹配与排序、授权、执行和持久化；GPUI 持有页面、焦点、窗口和输入状态，只消费不可变快照并提交用户意图。

1. 激活会话冻结前台应用身份并启动受策略约束的上下文捕获。
2. 静态注册的第一方功能模块通过 Provider、Action 和贡献选择参与查询。
3. 结果在锁外准备，发布前核对 Session、revision、snapshot 游标与目录/执行代次。
4. 执行请求冻结候选、目标、来源、授权和版本后进入工作线程；Web 与进程交接由宿主完成。
5. 每个窗口拥有自己的 Application 会话和文档范围；主窗隐藏时保留短期输入但立即撤销执行资格。

详细所有权与调用链见[架构说明](architecture.md)和 [AGENTS.md](../AGENTS.md)。

## 功能范围

- **启动器与全局搜索**：空查询、最近项、常用、范围切换、当前应用动作、应用/动作/拼音匹配、键盘导航、底部轻量化执行状态栏、返回与窗口驻留。
- **当前应用**：菜单动作（macOS AX / Windows Win32 + UIA）、选中文本、选定文件或目录、编辑器项目目录、浏览器当前页 URL；缺少系统权限或菜单不可读时降级，其余动作继续可用。
- **文件搜索与预览**：授权根目录、文件类型筛选、分页、扫描预算、外部排序、可选隐藏文件与排除项；双平台统一的纯 GPUI 内置预览面板（图片、文本/代码、目录、多文件与元数据）。
- **剪贴板历史与浮窗**：默认关闭，显式启用后本地保存；支持文本、文件列表和平台格式；主窗搜索、内置预览、独立置顶浮窗连续复制与删除确认。
- **应用历史**：内置来源清单、自定义路径、来源转换脚本、对象动作和打开方式；覆盖应用历史来源目录中的 IDE、编辑器与 Obsidian 等来源。
- **浏览器工作台**：Chrome/Edge Profile、书签、历史与实时标签页切换/关闭（macOS Apple Event / Windows UI Automation）。
- **内置工具**：内置实时计算器与单位/进制/时间戳/颜色/UUID 换算（支持中英文单位与实时色块预览）、常用文本片段与模板变量展开、跨平台系统快捷指令、JSON Workspace（原生双栏工作台）、文本草稿（Text Pad）、原生插件工作台与插件管理。
- **运行中任务**：后台命令状态、输出与停止，任务窗口与主窗共享运行时。
- **设置**：快捷键、外观、文件搜索、剪贴板、应用历史、插件、权限与登录项等草稿、保存和回滚。
- **系统入口**：状态栏/托盘菜单、全局快捷键、单实例唤起、登录项与安装包注册。

## 插件运行时

第三方插件有两条路径，均经过 Rust 包审批、清单校验、授权记录、命名空间隔离和显式能力代理：

- **原生插件（API 1）**：首选路径。宿主提供 GPUI 工作台、声明式结果组件（`metrics`、`key_value`、`table`、`callout`、`badges`、`text`）、文本缓冲、`TextHandle`、有界本地存储以及受域名授权约束的并发 HTTPS 任务；处理事件在受限 QuickJS 中运行，脚本没有 DOM、原生文件或系统权限。
- **后台与列表插件（API 2）**：包管理、Context 投影、后台命令、自动解析器与 `WebList` 均运行于 QuickJS 和原生 GPUI 界面。旧版 `legacy-webview` 宿主已彻底移除，旧 `runtime: "webview"` 命令会被宿主直接禁用并拦截。

桌面端不依赖也不链接 WebKit / WebView2。插件开发接口和示例见[插件开发指南](plugin-development.md)与 [SDK README](../plugins/plugin-sdk/README.md)。

## 数据、窗口与安全边界

- Launcher Usage、应用历史和剪贴板历史是三份独立数据；SQLite 与配置文件写入都有大小和并发边界。
- Scope 只过滤动作，Context 决定适用性；多个候选目标、工作区根或应用副本不能被静默猜测。
- 每个异步结果与执行动作都要核对会话、revision、候选、目标、来源和授权版本；迟到回复和旧文档回调不能影响当前窗口。
- 内置预览、宿主列表、插件工作区在窗口关闭前清理；窗口隐藏超期后只保留会话快照并撤销执行资格。
- 所有外部包、协议输入与系统返回值先进入 Rust 校验；脚本不能直接获得任意路径、原生文件或 OS 权限。
- 窗口、页面、设计令牌和字体均共用 GPUI 与资源定义；不同平台只保留系统交互、窗口和真实能力差异，不维护平台皮肤或页面副本。

## 构建与检查

开发依赖与命令见[开发与构建](development.md)和[代码规范](code-style.md)。常用入口：

```sh
python3 scripts/generate-docs.py --check
python3 scripts/check-docs.py
cargo test -p anywhere-core --locked
scripts/check-gpui.sh
scripts/check.sh
```

完整检查在 macOS 执行；Windows 由 [跨平台工作流](../.github/workflows/portable.yml) 编译、运行平台与共享回归、构建默认无 WebView 依赖、执行打包脚本和自检。生成文件必须修改源配置并运行对应生成器，不手改生成结果。

## 验证边界

自动化检查覆盖工作区、Rust 单元/集成测试、平台测试、GPUI 测试、SDK 与打包脚本。macOS 桌面自动化入口为 [run.py](../scripts/desktop-acceptance/run.py)。Windows CI 还无法替代真实桌面的中文输入法、焦点切换、UIA 菜单与实时标签页覆盖、托盘、Acrylic、多屏与权限场景验证；这些实机结果需要单独记录，不能以编译或单元测试代替。

## 文档入口

- [使用指南](usage.md) · [Windows 指南](windows.md)
- [架构说明](architecture.md) · [源码索引](catalog.md)
- [开发与构建](development.md) · [代码规范](code-style.md)
- [插件开发指南](plugin-development.md) · [编辑器扩展说明](../plugins/editor-companion/README.md)
