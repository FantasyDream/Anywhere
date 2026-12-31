# Anywhere

Anywhere 是一个桌面启动器。按快捷键查看当前应用可用的操作，或搜索应用、文件和工具。选中文本、文件或 URL 后唤醒启动器，可以直接对选中内容执行操作。

## 项目状态

[Cargo 工作区](Cargo.toml)包含六个 Rust 包。macOS 和 Windows 共用 GPUI 界面，系统菜单、快捷键、文件预览和浏览器集成由各平台适配。当前代码支持 Web 插件和原生插件，内置 JSON Workspace 使用原生工作台。

| 默认快捷键 | macOS | Windows |
| --- | --- | --- |
| 当前应用 | ⌃⌥Space | Ctrl+Alt+Space |
| 全局搜索 | ⌥Space | Ctrl+Alt+K |

在全局搜索中输入「文件搜索」或「JSON Workspace」，用方向键选择并按 Enter 打开。使用当前应用模式可查看可用菜单和与上下文匹配的动作。菜单不可用时仍可搜索其他动作。

[当前实现](docs/current-implementation.md) · [使用指南](docs/usage.md) · [Windows](docs/windows.md) · [开发与构建](docs/development.md) · [文档目录](docs/README.md)

## 参与项目

阅读[贡献指南](CONTRIBUTING.md)了解开发约定。使用问题见[帮助](SUPPORT.md)，敏感问题按[安全报告](SECURITY.md)私下反馈。项目采用 [MIT 许可](LICENSE)。
