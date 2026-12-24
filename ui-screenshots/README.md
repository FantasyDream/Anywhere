# Anywhere UI 全量截图集

供其他模型分析、对比与优化 UI。**请优先读取 [`manifest.json`](./manifest.json) 获取结构化元数据，再按需加载对应 PNG。**

## 快照信息

- 应用：Anywhere `0.15.1` build `5`，macOS arm64，深色主题，简体中文
- 可执行文件 SHA-256：`7722e4db6b7e2faeb36bc227b1c71cb8efc8a3fa81b619336bad9709155de64d`
- 采集日期：2026-12-24；Retina 2x 输出
- 截图总数：**86 张**，实际 PNG 文件均位于本目录
- 采集方式：`computer-use`（CUA）34 张；`cli-accessibility`（AX + ScreenCaptureKit）51 张；`cli-screen-crop`（隐私裁剪）1 张
- 隔离环境：独立 `HOME`、`data`、`plugins` 目录，全部使用合成项目、剪贴板、浏览器个人资料和文件搜索夹具；未使用个人真实剪贴板、浏览历史或文档作为截图数据。

## 读取与使用建议

- 每个条目包含 `file`、`screen`、`title`、`state`、`description`、`pixel_size`、`capture_method`、`window`、`notes`。
- 同类页面可用 `screen` 过滤；状态对比可用 `state` / `description` 检索。
- 菜单/弹层类截图为桌面区域捕获，画面可能包含窗口外少量桌面边缘；完整 UI 弹层均在画面内。
- `26-settings-search-open-panel.png` 为保护隐私裁去了 macOS 原生打开面板的侧栏与无关列，只保留合成目录树、面包屑与取消/打开按钮。
- 所有 `*.png` 均为真实 PNG 文件，颜色空间与像素尺寸见 `manifest.json`。

## 分类截图清单

### Launcher（6 张）

全局搜索、根导航、应用结果、当前应用作用域。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`01-launcher-empty.png`](./01-launcher-empty.png) | Launcher 空态<br>`empty` | 全局搜索主界面，初始无查询的空白状态。 |
| [`02-launcher-results.png`](./02-launcher-results.png) | Launcher 搜索结果<br>`query=JSON Workspace` | 搜索 JSON Workspace 后的结果列表。 |
| [`03-launcher-no-results.png`](./03-launcher-no-results.png) | Launcher 无结果<br>`query=no match` | 查询无匹配项时的零结果状态。 |
| [`04-launcher-root-navigation.png`](./04-launcher-root-navigation.png) | Launcher Root Navigation<br>`root navigation` | ⌘Enter 打开的根级导航（全局搜索 / 当前应用选择）。 |
| [`05-launcher-app-result.png`](./05-launcher-app-result.png) | Launcher 应用结果<br>`query=Safari` | 搜索已安装应用 Safari 的结果行，包含应用图标、名称、安装路径与打开动作。 |
| [`06-launcher-current-app.png`](./06-launcher-current-app.png) | Launcher · 当前应用（Finder 项目目录）<br>`Current App + Finder Directory` | ⌃⌥Space 打开的当前应用作用域：访达位于合成 Node 项目 orbit-dashboard 时展示访达、Git、Node 等分组动作。 |

### Status Menu（1 张）

macOS 菜单栏状态菜单。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`07-status-menu.png`](./07-status-menu.png) | 状态栏菜单<br>`open` | macOS 菜单栏 Anywhere 状态菜单：当前应用、全局搜索、运行中的任务、设置与退出。 |

### Settings（29 张）

设置窗口：7 个分类与下拉菜单、弹窗、编辑器。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`10-settings-general.png`](./10-settings-general.png) | Settings · 通用<br>`category=general` | 设置页「通用」：外观、语言、阅读字号、登录时启动。 |
| [`11-settings-shortcuts.png`](./11-settings-shortcuts.png) | Settings · 快捷键<br>`category=shortcuts` | 设置页「快捷键」，展示当前应用、全局搜索快捷键与动作/上下文快捷键入口。 |
| [`12-settings-context.png`](./12-settings-context.png) | Settings · 上下文<br>`category=context` | 设置页「上下文」，展示访达选中项、选中文本、浏览器当前页面三个上下文来源及采集状态。 |
| [`13-settings-search.png`](./13-settings-search.png) | Settings · 搜索<br>`category=search (top)` | 设置页「搜索」顶部：文件搜索、全局快速文件、搜索引擎、隐藏文件、目录访问权限。 |
| [`14-settings-clipboard-enabled.png`](./14-settings-clipboard-enabled.png) | Settings · 剪贴板（已开启记录）<br>`category=clipboard; recording=true` | 剪贴板设置：已开启记录剪贴板历史，显示历史存储管理、暂停采集和剪贴板文本选项。 |
| [`14-settings-clipboard.png`](./14-settings-clipboard.png) | Settings · 剪贴板<br>`category=clipboard (recording off)` | 设置页「剪贴板」默认状态：历史记录关闭、剪贴板文本捕获开启、历史记录存储为空。 |
| [`15-settings-app-history.png`](./15-settings-app-history.png) | Settings · 应用历史<br>`category=app-history (top)` | 设置页「应用历史」顶部：来源筛选、全部来源/已启用过滤、自定义适配与各应用历史来源卡片。 |
| [`16-settings-features.png`](./16-settings-features.png) | Settings · 功能<br>`category=features (top)` | 设置页「功能」顶部的内置功能开关（Git、URL、Rust、Maven、Gradle、Node 等）。 |
| [`17-settings-features-plugins.png`](./17-settings-features-plugins.png) | Settings · 功能（插件管理入口）<br>`category=features (bottom)` | 功能页下半部分：App History、Browser Workbench、Chrome/Edge 工作台开关，以及 Web 工具、原生插件的管理入口。 |
| [`18-settings-general-theme-menu.png`](./18-settings-general-theme-menu.png) | Settings · 外观下拉<br>`category=general; menu=open` | 通用设置的外观下拉菜单，提供跟随系统、浅色、深色。 |
| [`19-settings-general-language-menu.png`](./19-settings-general-language-menu.png) | Settings · 语言下拉<br>`category=general; menu=open` | 语言下拉菜单，提供跟随系统、English、简体中文。 |
| [`20-settings-general-reading-menu.png`](./20-settings-general-reading-menu.png) | Settings · 阅读字号下拉<br>`category=general; menu=open` | 阅读字号下拉菜单，提供跟随系统、至少 125%、至少 150%。 |
| [`21-settings-shortcuts-action-picker.png`](./21-settings-shortcuts-action-picker.png) | Settings · 动作快捷键选择器<br>`category=shortcuts; modal=action picker` | 点击「添加动作快捷键」后弹出的动作选择器。 |
| [`22-settings-shortcuts-action-detail.png`](./22-settings-shortcuts-action-detail.png) | Settings · 动作快捷键详情<br>`category=shortcuts; modal=action detail` | 动作选择器中选择「Chrome 书签」后的快捷键录制与保存界面。 |
| [`23-settings-shortcuts-recording.png`](./23-settings-shortcuts-recording.png) | Settings · 快捷键录制中<br>`category=shortcuts; modal=recording` | 动作快捷键详情处于录制状态，提示按下新的按键组合，Esc 取消。 |
| [`24-settings-shortcuts-context-builder.png`](./24-settings-shortcuts-context-builder.png) | Settings · 上下文快捷键构建器<br>`category=shortcuts; context shortcut builder` | 点击「添加上下文快捷键」后展开的上下文规则与快捷键构建界面。 |
| [`25-settings-search-engine-menu.png`](./25-settings-search-engine-menu.png) | Settings · 搜索引擎下拉<br>`category=search; menu=open` | 搜索引擎下拉菜单：系统索引、直接扫描等可选引擎。 |
| [`26-settings-search-open-panel.png`](./26-settings-search-open-panel.png) | Settings · 搜索目录授权面板（隐私裁剪）<br>`原生 NSOpenPanel，默认定位合成 fixtures/files` | 点击「授权搜索目录」后打开的原生目录选择面板，目录树定位到隔离的合成夹具目录 fixtures/files；为保护个人隐私裁掉了 macOS 侧栏及无关列。 |
| [`27-settings-search-authorized.png`](./27-settings-search-authorized.png) | Settings · 搜索（已授权目录）<br>`category=search; authorized root` | 授权合成夹具目录后的搜索设置，显示已授权目录条目与批量文本编辑入口。 |
| [`28-settings-search-authorized-list.png`](./28-settings-search-authorized-list.png) | Settings · 搜索（已授权目录与排除项）<br>`category=search; authorized root` | 搜索设置下半部分：已授权目录条目、批量文本编辑、排除目录名与排除应用。 |
| [`29-settings-search-enabled.png`](./29-settings-search-enabled.png) | Settings · 搜索（文件搜索已启用）<br>`category=search; fileSearchEnabled=true` | 开启文件搜索并完成目录授权后的搜索设置页。 |
| [`30-settings-app-history-custom.png`](./30-settings-app-history-custom.png) | Settings · 应用历史（自定义来源路径）<br>`category=app-history; source=Cursor custom` | 将 Cursor 来源模式切到自定义后，展开的来源路径编辑区与自动检测/保存操作。 |
| [`30-settings-search-bulk-editor.png`](./30-settings-search-bulk-editor.png) | Settings · 搜索（批量文本编辑）<br>`category=search; bulk editor open` | 展开「批量文本编辑」后显示的多行路径编辑区。 |
| [`31-settings-app-history-mode-menu.png`](./31-settings-app-history-mode-menu.png) | Settings · 应用历史来源模式菜单<br>`category=app-history; menu=open` | 应用历史来源的模式下拉菜单：自动、自定义、停用。 |
| [`31-settings-clipboard-storage-menu.png`](./31-settings-clipboard-storage-menu.png) | Settings · 剪贴板存储菜单<br>`category=clipboard; storage menu open` | 剪贴板历史存储菜单，包含保留期限与清空历史入口。 |
| [`32-settings-clipboard-clear-confirm.png`](./32-settings-clipboard-clear-confirm.png) | Settings · 清空剪贴板历史确认<br>`category=clipboard; clear confirmation` | 点击「清空历史」后的危险操作确认弹窗。 |
| [`33-settings-app-history-bottom.png`](./33-settings-app-history-bottom.png) | Settings · 应用历史（底部）<br>`category=app-history (bottom)` | 应用历史页下半部分：历史来源列表尾部、应用安装实例与自定义适配目录。 |
| [`33-settings-clipboard-pause-menu.png`](./33-settings-clipboard-pause-menu.png) | Settings · 暂停剪贴板采集菜单<br>`category=clipboard; pause menu open` | 暂停剪贴板历史采集的时间选项菜单。 |
| [`36-settings-save-error.png`](./36-settings-save-error.png) | Settings · 设置保存失败提示<br>`error banner` | 保存失败时的错误提示横幅（含热键保存失败信息）。 |

### File Search（5 张）

文件搜索页面、筛选、无结果、对象操作面板。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`40-file-search-empty.png`](./40-file-search-empty.png) | 文件搜索 · 空态<br>`无查询` | 文件搜索页面初始状态：搜索框、类型筛选与引擎入口，等待输入查询。 |
| [`41-file-search-results.png`](./41-file-search-results.png) | 文件搜索 · 查询结果<br>`query=ftqaz` | 搜索合成夹具目录中 ftqaz 关键字的结果列表，覆盖文档、PDF、图片、音频、视频、压缩包、代码与文件夹。 |
| [`42-file-search-no-results.png`](./42-file-search-no-results.png) | 文件搜索 · 无结果<br>`query=zzzz-no-match` | 无匹配文件时的空状态与提示。 |
| [`43-file-search-filter-menu.png`](./43-file-search-filter-menu.png) | 文件搜索 · 类型筛选菜单<br>`类型菜单展开` | 文件类型筛选下拉菜单：所有类型、文件、文件夹、文档、PDF、图片、音频、视频、压缩文件、代码。 |
| [`44-file-search-actions.png`](./44-file-search-actions.png) | 文件搜索 · 对象操作面板<br>`选中结果后 ⌘K` | 文件搜索结果对象操作面板：打开、在访达中显示、快速查看、复制路径等。 |

### Application History（5 张）

Cursor / IntelliJ IDEA 最近项目与文件、来源菜单、操作面板。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`45-application-history-cursor.png`](./45-application-history-cursor.png) | 应用历史 · Cursor 最近项目与文件<br>`来源=应用历史` | Cursor 最近项目与文件页面：展示合成工作区中的项目、SSH 远程和最近文件，并提供打开与操作入口。 |
| [`46-application-history-search.png`](./46-application-history-search.png) | 应用历史 · 搜索过滤<br>`query=atlas` | 在 Cursor 最近项目与文件中搜索 atlas，仅保留匹配条目。 |
| [`47-application-history-source-menu.png`](./47-application-history-source-menu.png) | 应用历史 · 来源菜单<br>`来源菜单展开` | 应用历史来源下拉菜单，用于切换 Cursor、IDEA 等历史来源。 |
| [`48-application-history-actions.png`](./48-application-history-actions.png) | 应用历史 · 条目操作面板<br>`⌘K 操作面板` | 最近项目条目的操作面板：打开、在访达中显示、复制路径等。 |
| [`49-application-history-idea.png`](./49-application-history-idea.png) | 应用历史 · IDEA 最近项目<br>`来源=IDEA` | IntelliJ IDEA 最近项目页面，展示合成工程列表。 |

### Browser Workbench（8 张）

Chrome / Edge 书签、历史、标签页与来源菜单。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`50-browser-chrome-bookmarks.png`](./50-browser-chrome-bookmarks.png) | 浏览器工作台 · Chrome 书签<br>`来源=Google Chrome，标签=书签` | 浏览器工作台书签视图：读取隔离 HOME 中合成的 Chrome 个人资料书签并按目录展示。 |
| [`51-browser-chrome-history.png`](./51-browser-chrome-history.png) | 浏览器工作台 · Chrome 历史记录<br>`来源=Google Chrome，标签=历史记录` | 浏览器工作台历史记录视图：按时间展示合成 Chrome 个人资料中的访问记录。 |
| [`52-browser-chrome-tabs.png`](./52-browser-chrome-tabs.png) | 浏览器工作台 · Chrome 标签页<br>`来源=Google Chrome，标签=标签页` | 浏览器工作台标签页视图；Chrome 未运行时显示空态/提示，不读取其他真实浏览器标签页。 |
| [`53-browser-source-menu.png`](./53-browser-source-menu.png) | 浏览器工作台 · 来源与个人资料菜单<br>`来源菜单展开` | 浏览器来源切换菜单，可在 Chrome、Edge 与不同个人资料之间切换。 |
| [`54-browser-object-actions.png`](./54-browser-object-actions.png) | 浏览器工作台 · 条目操作菜单<br>`操作菜单展开` | 书签条目的操作菜单：在来源个人资料中打开、在默认浏览器中打开、复制网址等。 |
| [`55-browser-edge-bookmarks.png`](./55-browser-edge-bookmarks.png) | 浏览器工作台 · Edge 书签<br>`来源=Microsoft Edge，标签=书签` | 切换到 Microsoft Edge 来源后的书签视图，读取隔离 HOME 中合成的 Edge 个人资料。 |
| [`56-browser-edge-history.png`](./56-browser-edge-history.png) | 浏览器工作台 · Edge 历史记录<br>`来源=Microsoft Edge，标签=历史记录` | Microsoft Edge 来源的历史记录视图。 |
| [`57-browser-edge-tabs.png`](./57-browser-edge-tabs.png) | 浏览器工作台 · Edge 标签页<br>`来源=Microsoft Edge，标签=标签页` | Microsoft Edge 标签页视图；来源未运行时显示提示空态。 |

### Clipboard History（8 张）

剪贴板历史列表、检查器、筛选、搜索、操作与删除确认。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`60-clipboard-history-list.png`](./60-clipboard-history-list.png) | 剪贴板历史 · 列表与图片预览<br>`6 条合成记录，选中 Image` | 剪贴板历史双栏布局：左侧六条合成记录，右侧为图片预览与元数据。 |
| [`61-clipboard-history-color-inspector.png`](./61-clipboard-history-color-inspector.png) | 剪贴板历史 · 颜色值检查器<br>`选中 #3B82F6` | 选中十六进制颜色文本后，检查器展示色块、HEX 与 RGB 值。 |
| [`62-clipboard-history-search.png`](./62-clipboard-history-search.png) | 剪贴板历史 · 搜索过滤<br>`query=atlas` | 搜索剪贴板历史，列表仅保留匹配 atlas 的记录。 |
| [`63-clipboard-history-no-results.png`](./63-clipboard-history-no-results.png) | 剪贴板历史 · 无匹配结果<br>`query=无匹配` | 搜索无匹配时的空结果提示。 |
| [`64-clipboard-history-filter-menu.png`](./64-clipboard-history-filter-menu.png) | 剪贴板历史 · 类型筛选菜单<br>`类型菜单展开` | 类型筛选下拉菜单，可切换全部、文本、图片、链接等类型。 |
| [`65-clipboard-history-json-inspector.png`](./65-clipboard-history-json-inspector.png) | 剪贴板历史 · JSON 文本检查器<br>`选中 atlas-api JSON` | 选中 JSON 文本后，右侧等宽字体展示格式化内容。 |
| [`66-clipboard-history-actions.png`](./66-clipboard-history-actions.png) | 剪贴板历史 · 条目操作面板<br>`Cmd+K 操作面板` | 选中条目后按 ⌘K 打开操作面板：复制、预览、删除此记录、刷新。 |
| [`67-clipboard-history-delete-confirm.png`](./67-clipboard-history-delete-confirm.png) | 剪贴板历史 · 删除确认<br>`删除确认弹窗` | 删除单条剪贴板历史前的确认弹窗，显示被删除记录摘要。 |

### Clipboard Shelf（2 张）

独立悬浮剪贴板窗口与操作面板。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`68-clipboard-shelf.png`](./68-clipboard-shelf.png) | 剪贴板悬浮窗 · 记录列表<br>`6 条合成记录` | 独立的悬浮剪贴板窗口，可快速搜索并复制历史记录。 |
| [`69-clipboard-shelf-actions.png`](./69-clipboard-shelf-actions.png) | 剪贴板悬浮窗 · 条目操作面板<br>`条目操作菜单` | 悬浮剪贴板内选中条目后按 ⌘K 的操作菜单，支持复制并返回原应用、预览、删除与搜索。 |

### Tasks（4 张）

运行中的任务窗口：空态、运行中、成功、失败。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`90-tasks-empty.png`](./90-tasks-empty.png) | 运行中的任务 · 空态<br>`没有运行或历史任务` | 独立的任务窗口初始空态。 |
| [`91-tasks-running.png`](./91-tasks-running.png) | 运行中的任务 · 构建进行中<br>`npm Build 正在运行` | 由 Finder 项目上下文触发的 npm Build 任务正在执行，任务窗口显示状态、项目与实时输出。 |
| [`92-tasks-completed.png`](./92-tasks-completed.png) | 运行中的任务 · 构建完成<br>`npm Build 执行成功` | npm Build 完成后的任务窗口，显示成功状态与命令输出。 |
| [`93-tasks-failed.png`](./93-tasks-failed.png) | 运行中的任务 · 执行失败<br>`npm Test 失败` | npm Test 返回非零退出码时的失败状态与错误输出。 |

### WebPackages（6 张）

原生插件与 Web 工具管理：空态、审查、已安装列表。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`70-native-plugins-list.png`](./70-native-plugins-list.png) | 原生插件 · 管理列表<br>`内置 JSON Workspace` | 设置 → 功能 → 原生插件管理：展示内置 JSON Workspace 及导入、立即打开、停用等入口。 |
| [`71-native-plugin-review.png`](./71-native-plugin-review.png) | 原生插件 · 导入审查<br>`审查 Text Transform 包` | 导入第三方原生插件前的审查页面：展示包标识、版本、权限与批准并安装 / 取消操作。 |
| [`72-native-plugins-installed.png`](./72-native-plugins-installed.png) | 原生插件 · 已安装列表<br>`JSON Workspace + Text Transform` | 批准安装后列表显示两个原生插件，支持立即打开、停用及管理操作。 |
| [`80-web-tools-empty.png`](./80-web-tools-empty.png) | Web 工具 · 空列表<br>`未安装 Web 工具` | 设置 → 功能 → Web 工具管理初始状态：尚无已安装 Web 插件，提供导入入口。 |
| [`81-web-plugin-review.png`](./81-web-plugin-review.png) | Web 工具 · 导入审查<br>`审查 Text Pad 包` | 导入 Text Pad Web 插件前的审查页面，展示包标识、权限与批准并安装 / 取消。 |
| [`82-web-tools-installed.png`](./82-web-tools-installed.png) | Web 工具 · 已安装列表<br>`5 个 Web 工具` | 已安装 Text Pad、Quick Snippets、Issue Link、JSON Summary、Selected CSV 后的 Web 工具管理列表。 |

### Web Tool（2 张）

Text Pad WKWebView 工具页面与工具选项菜单。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`84-web-tool-text-pad.png`](./84-web-tool-text-pad.png) | Web 工具 · Text Pad<br>`Text Pad 首屏` | Text Pad Web 插件工作台：由 Rust 绑定的 WKWebView 页面，提供多标签文本编辑与工具选项。 |
| [`85-web-tool-options-menu.png`](./85-web-tool-options-menu.png) | Web 工具 · 工具选项菜单<br>`Text Pad 工具选项展开` | Text Pad 右上角工具选项菜单，包含重新加载、在新窗口打开等工具级操作。 |

### WebList（3 张）

Quick Snippets 列表、筛选无匹配、条目操作面板。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`95-web-list-quick-snippets.png`](./95-web-list-quick-snippets.png) | WebList · Quick Snippets<br>`Web 插件列表视图` | Quick Snippets Web 插件的 runtime=list 列表页面：搜索筛选、条目列表与操作入口。 |
| [`96-web-list-quick-snippets-filter.png`](./96-web-list-quick-snippets-filter.png) | WebList · Quick Snippets 无匹配筛选<br>`query=docker，无匹配条目` | Quick Snippets 列表页按关键字 docker 筛选后显示无匹配提示及建议关键字。 |
| [`97-web-list-quick-snippets-actions.png`](./97-web-list-quick-snippets-actions.png) | WebList · 条目操作面板<br>`操作面板展开` | Quick Snippets 当前条目的操作面板。 |

### PluginWorkspace（7 张）

原生插件工作台：JSON 工作台、Text Transform、独立窗口与操作菜单。

| 文件 | 标题 / 状态 | 说明 |
| --- | --- | --- |
| [`86-json-workspace-empty.png`](./86-json-workspace-empty.png) | JSON Workspace · 空态<br>`无输入` | 内置原生插件 JSON Workspace 初始页面：输入区、JSONPath 查询与操作入口。 |
| [`87-json-workspace-formatted.png`](./87-json-workspace-formatted.png) | JSON Workspace · 格式化输入<br>`合成 JSON 已输入` | 输入合成 JSON 后自动格式化的展示与状态。 |
| [`88-json-workspace-jsonpath.png`](./88-json-workspace-jsonpath.png) | JSON Workspace · JSONPath 查询<br>`JSONPath=.users[1].name` | 对合成 JSON 执行 JSONPath `.users[1].name`，输出结果“林”。 |
| [`89-json-workspace-actions-menu.png`](./89-json-workspace-actions-menu.png) | JSON Workspace · 操作菜单<br>`操作菜单展开` | JSON Workspace 操作菜单：复制格式化、压缩、转义、复制结果等文本处理动作。 |
| [`89-json-workspace-standalone.png`](./89-json-workspace-standalone.png) | JSON Workspace · 独立工具窗口<br>`独立窗口` | JSON Workspace 在独立工具窗口中打开，保留同一查询状态并可并行使用。 |
| [`98-native-text-transform-empty.png`](./98-native-text-transform-empty.png) | Text Transform · 空态<br>`清空输入与输出` | 第三方原生插件 Text Transform 的首屏空态：输入区与 JSON 参数为空，提供大写/小写转换按钮。 |
| [`99-native-text-transform-result.png`](./99-native-text-transform-result.png) | Text Transform · 大写转换结果<br>`输入 Anywhere 测试，模式=大写` | Text Transform 对合成输入 Anywhere 测试 执行大写转换后的输入与输出。 |

## 覆盖矩阵

| Screen / 区域 | 覆盖情况 | 对应截图 |
| --- | --- | --- |
| Launcher | 已覆盖空态、结果、无结果、根导航、应用结果、当前应用 + Finder 目录/Node 分组 | 01–06 |
| Status Menu | 已覆盖完整菜单栏菜单 | 07 |
| Settings | 已覆盖全部 7 个分类（通用/快捷键/上下文/搜索/剪贴板/应用历史/功能） | 10–36 |
| FileSearch | 已覆盖空态、9 项结果、无结果、10 类类型筛选菜单、对象操作面板 | 40–44 |
| ApplicationHistory | 已覆盖 Cursor、IntelliJ IDEA、搜索过滤、来源菜单、条目操作面板 | 45–49 |
| BrowserWorkbench | 已覆盖 Chrome/Edge 书签与历史、标签页未运行空态、来源菜单、条目操作菜单 | 50–57 |
| Clipboard | 已覆盖列表、颜色/JSON 检查器、搜索、无结果、类型筛选、操作面板、删除确认 | 60–67 |
| ClipboardShelf | 已覆盖独立悬浮窗列表与条目操作面板 | 68–69 |
| Tasks | 已覆盖空态、npm Build 运行中/成功、npm Test 失败及输出 | 90–93 |
| WebPackages | 已覆盖原生插件空/已安装/审查、Web 工具空/5 个已安装/审查 | 70–72、80–82 |
| WebTool | 已覆盖 Text Pad WKWebView 首屏与工具选项菜单 | 84–85 |
| WebList | 已覆盖 Quick Snippets 列表、筛选无匹配、操作面板 | 95–97 |
| PluginWorkspace | 已覆盖 JSON 工作台空态/格式化/JSONPath/操作菜单/独立窗口、Text Transform 空态与大写结果 | 86–89、98–99 |
| UnsupportedTool | 未覆盖：正式构建无直接入口，本机未安装会触发该页的异常包；不将其冒充为已实机截取 | — |

### 弹层、确认框与独立窗口

- 下拉/菜单：20 个以上菜单态截图，含通用主题/语言/阅读字号、动作选择器、快捷键动作详情、快捷键录制、上下文构建器、搜索引擎、应用历史来源、剪贴板存储/暂停、文件类型筛选、剪贴板类型筛选、应用历史来源、浏览器来源、Web 工具选项、JSON 工作台操作、WebList 操作、剪贴板与剪贴板悬浮窗操作面板等。
- 确认/错误态：剪贴板清空确认、剪贴板单条删除确认、设置保存失败提示；原生目录打开面板（隐私裁剪）。
- 独立窗口：剪贴板悬浮窗（480×520）、运行中的任务（920×600）、JSON 工作台独立窗口（920×600）。
- 空/成功/失败态：搜索空态与无结果、剪贴板无结果、WebList 无匹配、Tasks 空/运行/成功/失败、Text Transform 空态与成功、JSON 格式化和查询结果。

## 已知未覆盖 / 边界（请勿视为已验证）

- `UnsupportedTool`：无正式 UI 入口，未截取。
- `ApplicationHistory` 的 Obsidian 页面：来源菜单中确认存在 Obsidian 选项，但未单独打开截图；已截取 Cursor 与 IntelliJ IDEA。
- Chrome/Edge 的**实时标签页**：隔离环境未启动对应浏览器，已截取“未运行”的标签页页；未使用个人正在运行的标签页，避免隐私泄漏。
- Issue Link、JSON Summary 是后台 resolver/动作型 Web 包，没有独立工具页面；已截取它们在 Web 工具管理中的安装列表。Selected CSV 依赖 CSV 选择上下文，未触发独立界面。
- 原生插件/Web 工具的“更多操作 → 移除确认”和 Tasks 的“更多操作”菜单、设置关闭时的未保存确认弹窗未单独截取。
- Launcher 裸页 `⌘K` 对象操作面板未对空/初始上下文触发；对象操作面板已在 Clipboard、FileSearch、ApplicationHistory、BrowserWorkbench、WebList 截取。
- 文件搜索 Quick Look 预览与浏览器实时个人资料列表未拍；现有截图不包含任何真实个人数据。

## 文件校验

- 86 个 PNG 均已验证 PNG 魔数、像素尺寸与非空体积；`manifest.json` 中每个 `file` 均存在。
- 截图目录只保留正式文件、`manifest.json` 与本 `README.md`；采集过程的临时图已移除。
