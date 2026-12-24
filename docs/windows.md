# Anywhere for Windows

Windows x64 版本使用 GPUI。安装 MSI 后启动 Anywhere，或解压测试 ZIP 并运行 Anywhere.exe。保留解压目录结构，以便使用随包工具。

| 默认快捷键 | 功能 |
| --- | --- |
| Ctrl+Alt+Space | 显示当前应用可用的动作 |
| Ctrl+Alt+K | 打开全局搜索 |
| ↑ / ↓ 和 Enter | 选择并执行 |
| Esc | 清空查询、返回或隐藏 |

可通过通知区域重新打开窗口并在设置中更换快捷键。当前应用模式支持标准 Win32 菜单栏，自绘菜单可能无法读取。文件搜索可以使用 Everything、Windows Search 或 Ripgrep 加速，也支持直接遍历。文件预览可接入外部 QuickLook。

浏览器工作台可读取 Chrome 和 Edge 的书签与历史，Windows 端不提供实时标签页操作。内置 **文本草稿**（Text Pad）与原生工作台完全在本地 GPUI 渲染；默认发布版不依赖也不链接 WebView2，仅后台任务、解析器与原生列表运行在轻量 QuickJS 中。只有在启用可选 `--features legacy-webview` 兼容构建并安装传统网页插件页面时，才会使用 WebView2。剪贴板历史默认关闭，开启后在本机保存内容。
