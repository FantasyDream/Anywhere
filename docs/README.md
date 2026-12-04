# 文档导航

当前源码为 **V0.15.0 GPUI 开发预览**。macOS 15+ 和 Windows 11 x64 共用 GPUI 界面；
Rust Core 负责 Context、匹配、排序、授权和执行。自动化、构建和物理桌面矩阵
分别记录，Development Preview 不等于正式发行。最后整理：2026-11-30。先从
[项目首页](../README.md)了解功能和平台状态。

## 使用与参与

| 文档 | 用途 |
|---|---|
| [V0.15.0 开发预览](https://github.com/FantasyDream/Anywhere/releases/tag/v0.15.0) | macOS Apple Silicon / Intel、Windows x64、插件 SDK 和校验文件 |
| [macOS 使用指南](usage.md) | 唤醒、权限、Scope、快捷键、搜索、剪贴板、项目工具和本地数据 |
| [开发与构建](development.md) | 环境、App / SDK 构建、测试、生成物和代码入口 |
| [Windows 开发预览](windows.md) | x64 运行、依赖、构建和打包 |
| [Windows 功能实现进度](windows-progress.md) | 已实现 / 未实现 / 待修复，附桌面证据范围与复验入口 |
| [macOS 桌面验收](test-acceptance-macos.md) | 代理操作步骤、346 条用例、26 个模块和 18 来源矩阵 |
| [Windows 桌面验收](test-acceptance-windows.md) | 代理操作步骤、51 条用例、Win32 / WebView2 场景、环境要求与证据模板 |
| [代码规范](code-style.md) | Google / 官方语言规范、隔离工具、自动检查与生成文件边界 |
| [桌面发布检查](releasing.md) | 开发包、版本、签名 / 归档、验收与 GitHub 发布边界 |
| [贡献指南](../CONTRIBUTING.md) | 改动约定、提交与 PR 验证 |
| [更新记录](../CHANGELOG.md) | 用户可感知的变化与工程里程碑 |
| [帮助](../SUPPORT.md) / [安全报告](../SECURITY.md) | 问题报告、敏感信息和维护边界 |

## 当前设计契约

| 文档 | 用途 |
|---|---|
| [仓库阅读入口](../AGENTS.md) | AI / 开发者的代码地图、稳定边界与验证入口 |
| [架构](architecture.md) | Rust Core / GPUI / macOS 与 Windows 系统适配的分工、静态模块、快照、取消与执行 |
| [GPUI 交付范围与验收状态](mvp-gpui.md) | 当前源码、已发布开发预览、工程证据与实机状态 |
| [Context 模型](context-model.md) | 类型、来源、Provider 图、等价与身份 |
| [默认输入](context-input-navigation.md) | 选中文本、15 秒剪贴板、InputMode 和 Esc |
| [Launcher 交互](launcher-interaction.md) | Scope、菜单、二级操作、快捷键和隐藏恢复 |
| [Current App 菜单](current-app-actions.md) | Hidden、定位、重扫、身份和安全降级 |
| [文件搜索](file-search.md) | 范围、权限、稳定连续结果、系统预览和临时存储 |
| [开发动作](developer-actions.md) | Git、项目识别、IDEA 来源和后台进程 |
| [系统预览](native-preview.md) | 按需窗口、空格输入边界、资源租约与跨平台接口 |
| [GPUI UI 设计](ui-design.md) | tokens、页面层级、材质、交互状态与可访问性 |
| [性能](performance.md) | 资源预算、Core 测量、`hotkey_to_visible_ms` 与历史样本边界 |
| [跨平台](platform-portability.md) | 平台能力、路径、快捷键和桌面宿主边界 |

## 插件与后续计划

| 文档 | 用途 |
|---|---|
| [第三方插件开发](plugin-development.md) | 独立模板、SDK、统一样式、权限、打包与更新 |
| [Web 插件架构](web-plugin-design.md) | 包身份、能力代理、Context 输入、生命周期和系统边界 |
| [第三方 Web 插件架构审查与 V0.15 定案](web-plugin-evolution.md) | 源码审查发现、三通道交互、单一 API 2 / protocol 2 契约与分阶段验收 |
| [第三方 Web 插件 Phase 1 实施手册](web-plugin-phase-1.md) | 开工契约、11 项实施任务、逐步检查、平台矩阵和交接格式 |
| [GPUI UI 优化方案](ui-optimization-plan.md) | 视觉美观度、键鼠便捷性、锚定操作浮层与全界面一致性演进方案及四阶段路线图 |
| [架构重构实施方案](architecture-refactoring-plan.md) | 六项评审候选的源码核对、迁移顺序与双平台验收门槛 |
| [路线图](roadmap.md) | 后续功能、依赖与 1.0 门槛 |
| [应用历史设计](application-history.md) | V0.14：IDE / 编辑器 / 笔记最近对象与原应用打开；当前已有 18 个配置化来源，支持多实例路径与 VS Code / Cursor 伴侣扩展目录 |
| [浏览器工作台](browser-feature.md) | Chrome / Edge 标签页、多 Profile 书签与 WAL 只读历史记录，含 [B0 能力矩阵](research/browser-workbench-b0.md) |
| [应用历史来源指南](application-history-sources.md) | 内置 / 用户配置、通用读取器、安装默认开关、自定义路径与当前限额 |

## 历史与研究

- [历史验收、迁移与 Review](archive/README.md)：旧 MVP、已完成迁移、实验和逐构建证据。
- [研究资料](research/README.md)：外部产品、开源选型、[第三方 Context 调研](research/third-party-context-providers.md)与未落地设计。

旧版本的通过数字、源码行号和本机构建材料只适用于当时环境，不覆盖当前状态。当前行为维护在专题文档；改变功能时同步其指南，避免复制一套版本号命名的使用说明。

阅读实现状态时，使用指南与专题契约说明当前行为，MVP 和 Windows 进度分别指向受测构建的证据，路线图描述后续范围。研究稿和设计中的“后续 / 验收要求”不能当成已实现接口；SDK 调用与额度还应核对生成的协议和开发指南。

`scripts/check-docs.py` 检查所有随仓库交付的 Markdown（包括根目录、GitHub 模板、SDK 与插件示例）、本地链接、标题、忽略路径和必要社区文件。移动文档时必须同步引用。构建包、日志与截图不属于随源码交付的文档资源。
