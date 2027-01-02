# Anywhere for Windows

Windows x64 版本使用 GPUI。安装 MSI 后启动 Anywhere，或解压测试 ZIP 并运行 Anywhere.exe。保留解压目录结构，以便使用随包工具。

| 默认快捷键 | 功能 |
| --- | --- |
| Ctrl+Alt+Space | 显示当前应用可用的动作 |
| Ctrl+Alt+K | 打开全局搜索 |
| ↑ / ↓ 和 Enter | 选择并执行 |
| Esc | 清空查询、返回或隐藏 |

可通过通知区域重新打开窗口并在设置中更换快捷键。当前应用模式优先读取标准 Win32 菜单栏，对 Electron、WinUI 3、WPF 等现代应用自动回退到 UI Automation 菜单发现。文件搜索使用 Lightfind 与 Ripgrep，并支持在授权目录内由 Core 直接遍历；文件与剪贴板预览由内置纯 GPUI 面板完成，支持图片、文本/代码复制、目录和多文件列表，无需额外安装第三方 QuickLook。打开目录终端时优先使用 Windows Terminal（`wt.exe`），否则依次回退至 PowerShell 7（`pwsh.exe`）与 `cmd.exe`。

浏览器工作台可读取 Chrome 和 Edge 的书签与历史，并通过 UI Automation 列出、切换与关闭实时标签页。内置 **文本草稿**（Text Pad）与原生工作台完全在本地 GPUI 渲染；应用不依赖也不链接 WebView2，后台任务、解析器与原生列表运行在轻量 QuickJS 中。剪贴板历史默认关闭，开启后在本机保存内容。应用历史可读取内置来源，但将 Obsidian 仓库投递到指定 Obsidian 安装的能力暂不支持。
