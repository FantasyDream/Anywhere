# macOS 平台与验收工具的 Rust 迁移

产品入口为 `src/macos/mod.rs`。平台层直接调用系统框架，不再编译自有 Objective-C 桥、执行 AppleScript 或通过 C 字符串跨语言传值。系统权限、AppKit 主线程约束和 Apple Event 目标进程校验仍然有效。第三方库和系统框架不属于本次源码迁移范围。

| 原实现和对应测试 | Rust 入口 | 核对重点 |
| --- | --- | --- |
| macos_process.h、macos_identity_test | identity.rs | 内核启动时间、PID 复用、Finder 及工作线程 |
| macos.m、macos_application_names.h、macos_application_names_test、macos_application_launch_test | application/、icons.rs | 本地化名称与别名、指定应用副本、复用实例、超时、PNG 与预乘 BGRA |
| macos_clipboard_test | clipboard/pasteboard.rs | 权限变化、延迟读取、分配上限、空内容 |
| macos_resources.m、macos_resources_test | shell/workspace.rs | 文件与 URL、指定应用、浏览器配置、取消过期的 Finder 定位 |
| macos_menu.m、macos_menu_test | ax.rs、ax/ | 辅助功能授权、菜单遍历与按下前复查、选中文本、编辑器窗口 |
| macos_automation.m、macos_automation_test、Finder 与浏览器脚本 | automation.rs、automation/、finder.rs、browser.rs | 直接发送 Apple Event，校验进程身份、超时、容量、权限错误、标签页与窗口 ID |
| MacDesktop.swift、UICapture.swift、generate-icon.swift | scripts/macos-tools/src/bin/ | 保留桌面验收 JSON 行协议、窗口截图命令和图标生成 |

## 验证

在仓库根目录运行 `scripts/check-macos-menu.sh`，检查平台测试与独立 Rust 工具工作区。macOS CI 通过 `scripts/check.sh` 执行同一入口。测试使用真实 Finder 进程检查身份，需能访问 GUI 会话。自动化传输测试使用合成描述符，不读取个人标签页。

桌面验收仍需分别确认辅助功能授权与拒绝、前台应用切换、真实菜单执行、Finder 虚拟目录及多选、浏览器隐私窗口、标签页重排与关闭、输入法和截图权限。验收使用独立测试应用和临时浏览器配置，避免操作日常窗口。
