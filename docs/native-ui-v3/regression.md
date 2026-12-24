# 旧版 86 个状态与第三版回归对照

配合[实施计划](../native-ui-v3-implementation-plan.md)使用。来源为 0.15.1 build 5 的合成夹具截图清单。完整 ID 后加 `.png` 即原文件名。每行提供同一场景的共享浅、深两张参考图。两端都使用这对图，文件名中的 `-mac-` 仅标记来源。统一尺寸、颜色与系统差异按[组件与窗口](../native-ui-v3-implementation-plan.md#3-组件与窗口)执行，弹层和异常态须按该行单独复现。两端按[统一的 GPUI `Blurred` 规则](../native-ui-v3-implementation-plan.md#34-gpui-内置窗口材质)逐窗核对，附[切页保持背景与实色回退实测](../native-ui-v3-implementation-plan.md#103-桌面验收与证据)。静态参考图仅用于核对布局和共享样式。这里没有已通过结果。

复制本表到每次验收报告，分别填写通过、失败、阻塞或不适用，并在证据栏附截图路径或问题单。无法验证的项目保留阻塞原因。Windows 不提供实时标签页，52 和 57 验证无入口。04 从“更多”进入，18 验证三态单选。84 与 85 验证原生草稿和工具选项，传统网页插件另用兼容版回归。

> **当前自动化与实机边界说明**（详见 [实施进度表](../native-ui-v3-progress.md)）：
> - 已通过（macOS 本机自动化）：`scripts/check-gpui.sh`、`scripts/check.sh`（全工作区单元与集成测试、style/px 令牌预算/生成器/架构边界、`clippy -D warnings` + `too_many_lines`、Web/Native SDK 示例与 `legacy-webview` 兼容构建）、双端 `cargo tree` 默认 WebView 零传递依赖校验与发行版性能/内存探针对比。
> - 未执行 / 待验：macOS 真实桌面物理窗口交互（真实 IME 组字、跨页毛玻璃保持、`NSOpenPanel` / Quick Look 预览实拍）与 Windows 11 x64 编译及实机视觉回归（当前环境无 Windows 硬件及 MSVC C 交叉工具链），下表各行 `macOS 实测` 与 `Windows 实测` 保持 `待测`，不作越权勾选。

| 原图 ID | 旧状态 | 共享场景与参考图 | macOS 实测 | Windows 实测 | 证据 |
| --- | --- | --- | --- | --- | --- |
| `01-launcher-empty` | Launcher 空态 | home [浅](home-mac-light.png) · [深](home-mac-dark.png) | 待测 | 待测 | — |
| `02-launcher-results` | Launcher 搜索结果 | home [浅](home-mac-light.png) · [深](home-mac-dark.png) | 待测 | 待测 | — |
| `03-launcher-no-results` | Launcher 无结果 | home [浅](home-mac-light.png) · [深](home-mac-dark.png) | 待测 | 待测 | — |
| `04-launcher-root-navigation` | Launcher Root Navigation | home [浅](home-mac-light.png) · [深](home-mac-dark.png) | 待测 | 待测 | — |
| `05-launcher-app-result` | Launcher 应用结果 | home [浅](home-mac-light.png) · [深](home-mac-dark.png) | 待测 | 待测 | — |
| `06-launcher-current-app` | Launcher · 当前应用（Finder 项目目录） | current [浅](current-mac-light.png) · [深](current-mac-dark.png) | 待测 | 待测 | — |
| `07-status-menu` | 状态栏菜单 | status [浅](status-mac-light.png) · [深](status-mac-dark.png) | 待测 | 待测 | — |
| `10-settings-general` | Settings · 通用 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `11-settings-shortcuts` | Settings · 快捷键 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `12-settings-context` | Settings · 上下文 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `13-settings-search` | Settings · 搜索 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `14-settings-clipboard-enabled` | Settings · 剪贴板（已开启记录） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `14-settings-clipboard` | Settings · 剪贴板 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `15-settings-app-history` | Settings · 应用历史 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `16-settings-features` | Settings · 功能 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `17-settings-features-plugins` | Settings · 功能（插件管理入口） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `18-settings-general-theme-menu` | Settings · 外观下拉 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `19-settings-general-language-menu` | Settings · 语言下拉 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `20-settings-general-reading-menu` | Settings · 阅读字号下拉 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `21-settings-shortcuts-action-picker` | Settings · 动作快捷键选择器 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `22-settings-shortcuts-action-detail` | Settings · 动作快捷键详情 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `23-settings-shortcuts-recording` | Settings · 快捷键录制中 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `24-settings-shortcuts-context-builder` | Settings · 上下文快捷键构建器 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `25-settings-search-engine-menu` | Settings · 搜索引擎下拉 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `26-settings-search-open-panel` | Settings · 搜索目录授权面板（隐私裁剪） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `27-settings-search-authorized` | Settings · 搜索（已授权目录） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `28-settings-search-authorized-list` | Settings · 搜索（已授权目录与排除项） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `29-settings-search-enabled` | Settings · 搜索（文件搜索已启用） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `30-settings-app-history-custom` | Settings · 应用历史（自定义来源路径） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `30-settings-search-bulk-editor` | Settings · 搜索（批量文本编辑） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `31-settings-app-history-mode-menu` | Settings · 应用历史来源模式菜单 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `31-settings-clipboard-storage-menu` | Settings · 剪贴板存储菜单 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `32-settings-clipboard-clear-confirm` | Settings · 清空剪贴板历史确认 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `33-settings-app-history-bottom` | Settings · 应用历史（底部） | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `33-settings-clipboard-pause-menu` | Settings · 暂停剪贴板采集菜单 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `36-settings-save-error` | Settings · 设置保存失败提示 | settings [浅](settings-mac-light.png) · [深](settings-mac-dark.png) | 待测 | 待测 | — |
| `40-file-search-empty` | 文件搜索 · 空态 | files [浅](files-mac-light.png) · [深](files-mac-dark.png) | 待测 | 待测 | — |
| `41-file-search-results` | 文件搜索 · 查询结果 | files [浅](files-mac-light.png) · [深](files-mac-dark.png) | 待测 | 待测 | — |
| `42-file-search-no-results` | 文件搜索 · 无结果 | files [浅](files-mac-light.png) · [深](files-mac-dark.png) | 待测 | 待测 | — |
| `43-file-search-filter-menu` | 文件搜索 · 类型筛选菜单 | files [浅](files-mac-light.png) · [深](files-mac-dark.png) | 待测 | 待测 | — |
| `44-file-search-actions` | 文件搜索 · 对象操作面板 | files [浅](files-mac-light.png) · [深](files-mac-dark.png) | 待测 | 待测 | — |
| `45-application-history-cursor` | 应用历史 · Cursor 最近项目与文件 | history [浅](history-mac-light.png) · [深](history-mac-dark.png) | 待测 | 待测 | — |
| `46-application-history-search` | 应用历史 · 搜索过滤 | history [浅](history-mac-light.png) · [深](history-mac-dark.png) | 待测 | 待测 | — |
| `47-application-history-source-menu` | 应用历史 · 来源菜单 | history [浅](history-mac-light.png) · [深](history-mac-dark.png) | 待测 | 待测 | — |
| `48-application-history-actions` | 应用历史 · 条目操作面板 | history [浅](history-mac-light.png) · [深](history-mac-dark.png) | 待测 | 待测 | — |
| `49-application-history-idea` | 应用历史 · IDEA 最近项目 | history [浅](history-mac-light.png) · [深](history-mac-dark.png) | 待测 | 待测 | — |
| `50-browser-chrome-bookmarks` | 浏览器工作台 · Chrome 书签 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `51-browser-chrome-history` | 浏览器工作台 · Chrome 历史记录 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `52-browser-chrome-tabs` | 浏览器工作台 · Chrome 标签页 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `53-browser-source-menu` | 浏览器工作台 · 来源与个人资料菜单 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `54-browser-object-actions` | 浏览器工作台 · 条目操作菜单 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `55-browser-edge-bookmarks` | 浏览器工作台 · Edge 书签 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `56-browser-edge-history` | 浏览器工作台 · Edge 历史记录 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `57-browser-edge-tabs` | 浏览器工作台 · Edge 标签页 | browser [浅](browser-mac-light.png) · [深](browser-mac-dark.png) | 待测 | 待测 | — |
| `60-clipboard-history-list` | 剪贴板历史 · 列表与图片预览 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `61-clipboard-history-color-inspector` | 剪贴板历史 · 颜色值检查器 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `62-clipboard-history-search` | 剪贴板历史 · 搜索过滤 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `63-clipboard-history-no-results` | 剪贴板历史 · 无匹配结果 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `64-clipboard-history-filter-menu` | 剪贴板历史 · 类型筛选菜单 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `65-clipboard-history-json-inspector` | 剪贴板历史 · JSON 文本检查器 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `66-clipboard-history-actions` | 剪贴板历史 · 条目操作面板 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `67-clipboard-history-delete-confirm` | 剪贴板历史 · 删除确认 | clip [浅](clip-mac-light.png) · [深](clip-mac-dark.png) | 待测 | 待测 | — |
| `68-clipboard-shelf` | 剪贴板悬浮窗 · 记录列表 | shelf [浅](shelf-mac-light.png) · [深](shelf-mac-dark.png) | 待测 | 待测 | — |
| `69-clipboard-shelf-actions` | 剪贴板悬浮窗 · 条目操作面板 | shelf [浅](shelf-mac-light.png) · [深](shelf-mac-dark.png) | 待测 | 待测 | — |
| `70-native-plugins-list` | 原生插件 · 管理列表 | packages [浅](packages-mac-light.png) · [深](packages-mac-dark.png) | 待测 | 待测 | — |
| `71-native-plugin-review` | 原生插件 · 导入审查 | packages [浅](packages-mac-light.png) · [深](packages-mac-dark.png) | 待测 | 待测 | — |
| `72-native-plugins-installed` | 原生插件 · 已安装列表 | packages [浅](packages-mac-light.png) · [深](packages-mac-dark.png) | 待测 | 待测 | — |
| `80-web-tools-empty` | Web 工具 · 空列表 | packages [浅](packages-mac-light.png) · [深](packages-mac-dark.png) | 待测 | 待测 | — |
| `81-web-plugin-review` | Web 工具 · 导入审查 | packages [浅](packages-mac-light.png) · [深](packages-mac-dark.png) | 待测 | 待测 | — |
| `82-web-tools-installed` | Web 工具 · 已安装列表 | packages [浅](packages-mac-light.png) · [深](packages-mac-dark.png) | 待测 | 待测 | — |
| `84-web-tool-text-pad` | Web 工具 · Text Pad | text [浅](text-mac-light.png) · [深](text-mac-dark.png) | 待测 | 待测 | — |
| `85-web-tool-options-menu` | Web 工具 · 工具选项菜单 | text [浅](text-mac-light.png) · [深](text-mac-dark.png) | 待测 | 待测 | — |
| `86-json-workspace-empty` | JSON Workspace · 空态 | json [浅](json-mac-light.png) · [深](json-mac-dark.png) | 待测 | 待测 | — |
| `87-json-workspace-formatted` | JSON Workspace · 格式化输入 | json [浅](json-mac-light.png) · [深](json-mac-dark.png) | 待测 | 待测 | — |
| `88-json-workspace-jsonpath` | JSON Workspace · JSONPath 查询 | json [浅](json-mac-light.png) · [深](json-mac-dark.png) | 待测 | 待测 | — |
| `89-json-workspace-actions-menu` | JSON Workspace · 操作菜单 | json [浅](json-mac-light.png) · [深](json-mac-dark.png) | 待测 | 待测 | — |
| `89-json-workspace-standalone` | JSON Workspace · 独立工具窗口 | json [浅](json-mac-light.png) · [深](json-mac-dark.png) | 待测 | 待测 | — |
| `90-tasks-empty` | 运行中的任务 · 空态 | tasks [浅](tasks-mac-light.png) · [深](tasks-mac-dark.png) | 待测 | 待测 | — |
| `91-tasks-running` | 运行中的任务 · 构建进行中 | tasks [浅](tasks-mac-light.png) · [深](tasks-mac-dark.png) | 待测 | 待测 | — |
| `92-tasks-completed` | 运行中的任务 · 构建完成 | tasks [浅](tasks-mac-light.png) · [深](tasks-mac-dark.png) | 待测 | 待测 | — |
| `93-tasks-failed` | 运行中的任务 · 执行失败 | tasks [浅](tasks-mac-light.png) · [深](tasks-mac-dark.png) | 待测 | 待测 | — |
| `95-web-list-quick-snippets` | WebList · Quick Snippets | snips [浅](snips-mac-light.png) · [深](snips-mac-dark.png) | 待测 | 待测 | — |
| `96-web-list-quick-snippets-filter` | WebList · Quick Snippets 无匹配筛选 | snips [浅](snips-mac-light.png) · [深](snips-mac-dark.png) | 待测 | 待测 | — |
| `97-web-list-quick-snippets-actions` | WebList · 条目操作面板 | snips [浅](snips-mac-light.png) · [深](snips-mac-dark.png) | 待测 | 待测 | — |
| `98-native-text-transform-empty` | Text Transform · 空态 | transform [浅](transform-mac-light.png) · [深](transform-mac-dark.png) | 待测 | 待测 | — |
| `99-native-text-transform-result` | Text Transform · 大写转换结果 | transform [浅](transform-mac-light.png) · [深](transform-mac-dark.png) | 待测 | 待测 | — |
