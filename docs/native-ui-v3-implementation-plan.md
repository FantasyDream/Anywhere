# Anywhere 第三版跨平台统一 UI 实施计划

2026-12-24 · 目标平台 macOS 15+、Windows 11 x64 · 研究基于 Anywhere 0.15.1 工作树，HEAD 为 `690c66c0`，含未提交变更。本文给后续实现者使用，所有工单均待实施。产品现状以手头源码为准。

**macOS 和 Windows 共用一套 Anywhere UI。** 以第三版 macOS 原型为视觉基准，在现有页面上逐步替换。两端共用页面、组件、设计令牌、图标、键盘状态机和动效。每页只保留一份实现，不新增平台皮肤、旧版切换开关或平行的 V3 目录。平台差异限于系统交互、原生窗口和实际可用能力，边界见第 3 节。

**保留 Rust + gpui-kit 1.0.0 的 gpui-fast 后端。** 统一用 GPUI 绘制 15 个场景的应用内容。所有应用窗口在两端统一使用 [GPUI 内置 `Blurred`](#34-gpui-内置窗口材质)，仅在无障碍或效果不可用时回退 `Opaque`。删除 Anywhere 自行安装和刷新原生材质的代码。现有平台桥保留窗口行为、系统偏好读取、系统菜单、系统图标、权限、预览和输入法。先打通启动器、文件搜索和原生工作台，验证双端焦点、视觉和驻留成本，再批量迁移。无需先升级依赖或重写 Core。

**首个可交付切片**是打开启动器，Tab 选中常用工具，键盘进入文件搜索，空格预览并返回原项，全程可直接输入中文。第二条是从剪贴板打开 JSON 工作台、查询、复制、返回。两条都要求没有网页视图、没有错选、没有隐藏后补执行。

[技术判断](#1-技术判断) · [设计基准](#2-设计基准) · [组件与窗口](#3-组件与窗口) · [窗口材质](#34-gpui-内置窗口材质) · [首页数据与动作](#4-首页数据与动作) · [键盘](#5-键盘) · [逐页落地](#6-逐页落地) · [无网页渲染](#7-无网页渲染) · [性能](#8-性能) · [工单](#9-工单) · [验收](#10-验收) · [交接](#11-交接)

## 1 技术判断

### 已核实的实现基础

- 根工作区有六个产品 crate。先读[架构](architecture.md)、[代码规范](code-style.md)、[开发命令](development.md)和[Windows 能力](windows.md)。下文 `G/` 指 `crates/anywhere-gpui/src/`，`V/` 指其 `launcher/view/`，`C/` 指 `crates/anywhere-core/src/`。标注“新增”“建议”的符号均需实现，其他符号应先用 `rg` 重定位。
- [桌面清单](../crates/anywhere-gpui/Cargo.toml)使用 `default-features = false`，开启 `gpui-fast`、`component`、`assets` 等。两端 `cargo tree` 解析出 `gpui-fast 0.1.23`，macOS 有 `gpui-fast-macos`、`gpui-fast-apple`，Windows 有 `gpui-fast-windows`、`gpui-fast-d3d11`。锁文件另收录的 `gpui 0.3.0` 不能用来判断当前桌面后端。依赖名里的 `web-threads` 也不能用来判断是否使用浏览器。
- 当前桌面清单另有非可选的 `gpui-webview 1.0.0` 和 `wry 0.57.3`。两端依赖树确有 WebKit 或 WebView2 绑定。真正创建入口在 `V/web/controller.rs::ensure_web_view`。`Screen::WebPackages`、`WebList`、`PluginWorkspace` 都由宿主绘制，不能按名字整块删除。已用 `cargo tree -i objc2-web-kit` 和 `cargo tree -i webview2-com` 核实，两端在当前 normal 依赖图中均经 wry 引入，直接依赖与 gpui-webview 两条边都要处理。第 7 节把“页面没有 WebView”和“可执行文件不链接网页宿主”分别验收。
- [渲染分发](../crates/anywhere-gpui/src/launcher/view/render.rs)已有各页分支。[窗口管理](../crates/anywhere-gpui/src/app/windows.rs)已有主窗、浮窗、任务与单独工具窗。[共享页面](../crates/anywhere-gpui/src/launcher/view/page_shell.rs)已有标题栏、列表和弹层。[原生工作台](../crates/anywhere-gpui/src/launcher/view/plugin_workspace/)已有输入法、分栏和文本装饰。最大工程量集中在键盘焦点、常用入口授权、窗口切换与大结果集驻留。
- 本机完成了两个 release 合成探针，原始数据和范围见第 8 节。尚无 V3 成品端到端性能数据。现有[实机报告](test-acceptance-macos-report-20261223.md)的 PERF-001 至 PERF-004 均为 Blocked。

### 同一组判断标准

| 方案 | 能复用的代码 | 实现原型所需工作 | 性能与原生风险 | 结论 |
| --- | --- | --- | --- | --- |
| 现有 GPUI + 系统桥 | Rust 业务、页面、虚拟列表、输入、宿主与测试 | 改组件、焦点与数据投影，增加草稿页，隔离旧网页宿主 | GPU 常驻、文本缓存、无障碍树和原生焦点需测 | 首选，改动最局部 |
| AppKit + WinUI 3，各端独立前端 | Core 和平台能力 | 为 Rust 建立双端调用与生命周期边界，分别实现 15 页、IME、键盘和弹层，重建 UI 自动化 | 可直接使用系统控件，双端行为漂移与跨语言拷贝成本高，占用仍需测 | 单平台有明确阻塞时，先用一页验证 |
| Slint 桌面 + Rust | Core 和部分系统调用 | 重接事件循环、窗口句柄、输入、表格与可访问性，重写全部视图 | 有多种桌面渲染后端，无法据此推断本应用更省内存 | 只有框架性问题跨平台复现时才比较 |

原生观感靠控件尺寸、选中态、焦点、排版和窗口行为一起实现。GPUI 内容是 Rust 绘制的自定义控件，不能声称每一行都是 AppKit 或 WinUI 系统控件。桌面渲染、系统桥、QuickJS 纯计算、网页视图是四个独立问题。

**改选条件**。若双端切片中出现可稳定复现的中文丢字、无障碍无法操作、原生窗口无法正确激活，或性能超过第 8 节门槛，先用最小复现定位到业务、宿主或渲染框架。去掉图片和材质后重测。仅在问题仍归因框架且无法局部修好时，隔离比较另一技术栈。比较必须使用同一真实 Core、同等数据、同一台机器、同样四个操作与相同计时口径。四个操作为热键唤起、中文搜索、万行滚动、关闭再打开工作台。备选须消除阻塞、满足所有硬性行为及性能门槛，再另立迁移决定。禁止为了一处视觉偏差并存两套前端。

核对依据包括 [GPUI Kit 1.0.0](https://docs.rs/crate/gpui-kit/1.0.0)、[GPUI 渲染模型](https://gpui.rs/)、[Apple NSVisualEffectView](https://developer.apple.com/documentation/appkit/nsvisualeffectview)、[Windows DWM 背景枚举](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type)、[WinUI 3](https://learn.microsoft.com/en-us/windows/apps/winui)、[Slint 桌面后端](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_winit/)。具体 API 以本仓库锁定版本、现存调用和本机 Cargo 源码为准。框架宣传的帧时间不得作为本产品指标。

## 2 设计基准

两端都使用下表的 **15 个场景 × 浅色和深色，共 30 张共享参考图**。文件名中的 `-mac-` 仅标记原型来源。每个场景先读这两张图，再按第 3 节统一的尺寸与状态规则实现。原图约为 1.3 倍输出，勿把截图像素当作逻辑尺寸。系统菜单图只规定信息层级、命令顺序和可达性。

**依据顺序**为本计划明确规定的统一参数、表内共享参考图、原型的其他交互细节。特别注意两端自绘窗口外框统一为 12，原图外框的 16 不再沿用。旧 `*-win-light.png`、`*-win-dark.png` 与 `pin-focus-win.png` 保留作设计历史，不能作为 Windows 的实现依据或截图比对基准。不得将 Mac 的红黄绿、⌘ 符号或独有能力照搬到 Windows。

图中应用图标、文件、用户名、计数、版本与状态仅为演示。禁止把截图当控件背景、将本机应用图标提取成产品资源、照抄示例数据或加入原型外壳的壁纸、切换器、对照与场景导航。

| 场景 | 逻辑尺寸 | 共享浅色 | 共享深色 | 旧图编号 |
| --- | --- | --- | --- | --- |
| 启动器 `home` | 696×408 | [浅](native-ui-v3/home-mac-light.png) | [深](native-ui-v3/home-mac-dark.png) | 01–05 |
| 当前应用 `current` | 696×484 | [浅](native-ui-v3/current-mac-light.png) | [深](native-ui-v3/current-mac-dark.png) | 06 |
| 文件搜索 `files` | 874×606 | [浅](native-ui-v3/files-mac-light.png) | [深](native-ui-v3/files-mac-dark.png) | 40–44 |
| 应用历史 `history` | 820×570 | [浅](native-ui-v3/history-mac-light.png) | [深](native-ui-v3/history-mac-dark.png) | 45–49 |
| 浏览器 `browser` | 870×598 | [浅](native-ui-v3/browser-mac-light.png) | [深](native-ui-v3/browser-mac-dark.png) | 50–57 |
| 剪贴板历史 `clip` | 916×624 | [浅](native-ui-v3/clip-mac-light.png) | [深](native-ui-v3/clip-mac-dark.png) | 60–67 |
| 悬浮剪贴板 `shelf` | 458×540 | [浅](native-ui-v3/shelf-mac-light.png) | [深](native-ui-v3/shelf-mac-dark.png) | 68–69 |
| JSON 工作台 `json` | 1000×690 | [浅](native-ui-v3/json-mac-light.png) | [深](native-ui-v3/json-mac-dark.png) | 86–89 |
| 文本草稿 `text` | 1000×690 | [浅](native-ui-v3/text-mac-light.png) | [深](native-ui-v3/text-mac-dark.png) | 84–85 |
| 文本转换 `transform` | 1000×690 | [浅](native-ui-v3/transform-mac-light.png) | [深](native-ui-v3/transform-mac-dark.png) | 98–99 |
| 代码片段 `snips` | 808×558 | [浅](native-ui-v3/snips-mac-light.png) | [深](native-ui-v3/snips-mac-dark.png) | 95–97 |
| 任务 `tasks` | 1000×690 | [浅](native-ui-v3/tasks-mac-light.png) | [深](native-ui-v3/tasks-mac-dark.png) | 90–93 |
| 插件管理 `packages` | 922×646 | [浅](native-ui-v3/packages-mac-light.png) | [深](native-ui-v3/packages-mac-dark.png) | 70–72、80–82 |
| 设置 `settings` | 922×646 | [浅](native-ui-v3/settings-mac-light.png) | [深](native-ui-v3/settings-mac-dark.png) | 10–36 |
| 状态菜单 `status` | 292×314 | [浅](native-ui-v3/status-mac-light.png) | [深](native-ui-v3/status-mac-dark.png) | 07 |

[常用工具焦点](native-ui-v3/pin-focus-mac.png)是两端共用的 1 倍参考，进入工具栏后应只突出当前工具。[编辑与排序](native-ui-v3/pin-edit-win.png)仅补充双列结构、序号、固定数和键盘顺序，控件颜色、选中态和圆角遵循第 3 节。图标预览许可见 [Fluent](native-ui-v3/FLUENT-LICENSE.txt) 与 [Lucide](native-ui-v3/LUCIDE-LICENSE.txt)。本目录只供设计评审，禁止加入 App 资源复制或 SDK 打包。

[86 个旧状态逐项验收表](native-ui-v3/regression.md)已按原始完整 ID 对应到新场景。旧图来自工作树 `ui-screenshots/manifest.json` 的 86 个状态。该目录与 `build/ui-studio-03/` 可能不随克隆提供，本表与下文可独立使用。有原始图库时按完整文件名逐一建回归单，同号不同后缀不可合并，特别是 14、30、31、33、89。旧图负责功能覆盖，新图负责外观，产品真实能力和权限优先。若有本机原型，可查 `app.js` 的 dimensions 与 `keyboard.js` 补充交互细节。不要将原型样式中的系统选择器翻译为 Rust 平台分支。严禁把这些文件接入产品。

## 3 组件与窗口

### 3.1 样式来源与覆盖顺序

1. 先检查 [tokens](../resources/design-tokens.json)、`scripts/generate-design-tokens.py` 和 `scripts/tests/test_design_tokens.py`。现有生成器严格要求 `opaqueDark/glassDark/glassLight` 三组，字体只取第一族，`ui/theme.rs::palette_for` 浅色共用一组，`apply_native_surfaces` 还会覆写标签、输入和菜单颜色。直接加第四个 palette 或只改颜色常量无法完成目标。
2. 在源 JSON 用一份 `desktop` 定义应用语义色，按 `light/dark` 区分明暗，公共尺寸与字号使用 `metrics`。不按操作系统分组。让生成器校验浅深两组角色相同、ARGB 合法、尺寸有限且为正。旧三组投影继续支撑存量接口，公共角色复用同一来源，禁止复制出第二套桌面常量。测试缺角色、错误透明度、重跑无漂移与 SDK 输出兼容。不要手改 `G/ui/design_tokens.rs`、`G/l10n/generated.rs` 或生成清单。
3. 在 `G/ui/theme.rs` 统一解析主题。建议输入为 `appearance, contrast, transparency, reading_scale`，样式解析器不接收操作系统枚举。跟随系统只选择明暗。普通模式按共享值解析主副文字、输入框、强调色、选择背景、焦点与菜单，`apply_native_surfaces` 只处理必要的可读性与实色回退，窗口背景效果由第 3.4 节统一选择。检查并更新该函数现有覆盖行为及测试，避免系统强调色改变产品选中行。高对比模式最后使用系统可读前景和背景配对。切换主题按窗口更新一次，行渲染不查询系统 API。
4. 同步 `G/ui/component_theme.rs`、`G/ui/styles.rs`、`V/render.rs`、`V/appearance.rs` 和 `G/app/shell_tests.rs`。通过平台桥返回 UI 与等宽字体族，字号、行高、间距、字重和布局规则共用。macOS 走 `.SystemUIFont` 和中文系统回退，Windows 先验证 Segoe UI Variable Text，再回退 Segoe UI、系统中文字体。等宽用 Menlo 或 Consolas，现有 Noto Sans SC、Fira Mono 留作必要回退。验证字库存在性、缺字、中文标点和 emoji，避免启动时重复加载整套字体。修改所有直接引用 `fonts::FONT_UI/FONT_MONO` 的桌面入口，排除 SDK 兼容层。
5. 文案写到 `resources/localization/` 的中英源，同步生成与检测。文件类型用 `resources/file-types.json` 和 `G/launcher/file_icons.rs`。手写组件中不散落色值、快捷键字符串或双语分支。

常规对比度下使用以下共享色值，表内为 RGB，源文件采用 `#AARRGGBB`，例如不透明蓝 `#FF0069DC`。深色底保持中性灰。系统高对比、减少透明度和减少动态效果设置优先。

| 外观 | 窗底 / 侧栏 / 输入 | 主字 / 次字 | 品牌蓝 / 选中填充 | 选中前景 |
| --- | --- | --- | --- | --- |
| 浅色 | F6F6F6 / EDEDEE / FFFFFF | 202022 / 606064 | 0066CF / 0069DC | FFFFFF |
| 深色 | 242424 / 2B2B2B / 171718 | F6F6F7 / BFBFC3 | 64ABFF / 0962C8 | FFFFFF |

### 3.2 共用组件与度量

下表为默认阅读字号下的逻辑单位。所有产品控件使用同一组规则。窗口标题栏系统按钮、托盘菜单、原生文件面板与权限弹窗沿用操作系统行为。

| 部位 | 两端统一规格 | 交互和布局要求 |
| --- | --- | --- |
| 窗口与控件 | 自绘窗口外框圆角 12，列表行与普通控件 6，浮层 10 | 系统管理外轮廓时尊重系统裁切，不再画第二层边框 |
| 正文和按钮 | 正文 13，普通按钮、分段控件高 27 | 普通字重，标题和主动作适度加粗。分段选择用滑块，键盘左右移动 |
| 首页搜索 | 高 65，水平内边距 19，字号 21 | 无边框，无平台专属底线。范围按钮独立命中，焦点可见 |
| 常用区 | 标签 12.5，蓝色单线图标 22，标题区约 34 | 网格两侧 11、列距 4、项高 64、图文间距 4。默认六等分 |
| 结果列表 | 列表左右 9，行内左右 12，图标槽 25，间距 11，标题 14，副文 12–12.5 | 尾部右对齐。活动选中项整行蓝底，主副字和单色图标白色，真实应用图标保留原色 |
| 行与页脚 | 最近行高 40，搜索 42，当前应用 49 | 搜索行步进 43，当前应用步进 50。分类区 44，页脚 37，按钮以操作名和平台键名成组 |
| 工具页 | 工具头约 49，长窗标题区约 48，正文两侧 14–18，编辑双栏间距 10 | 自绘标题区扣除系统按钮占位。窄屏先收附加信息，主操作保留 |
| 焦点和动效 | 键盘聚焦按钮用 2 单位可见轮廓，活动选择用蓝底，焦点与选中分别建模 | 同一套悬停、按下、禁用和过渡规则。键盘移动立即更新，不等待动画。减少动态效果时关闭过渡 |

**实现边界**。继续使用 `G/ui/{theme,styles,component_theme}.rs`、`G/launcher/components/` 和 `V/`。不新增 `theme/macos.rs`、`theme/windows.rs`、平台专属行组件或页面副本。控件的颜色、尺寸、图标、动效和布局不按 `cfg` 或系统名分支。平台桥提供字体族、窗口安全区、缩放、系统偏好、按键显示和功能可用性。页面根据实际可用宽度和能力渲染，例如不提供实时标签页时，同一分段控件只展示书签和历史。

- 在 `G/launcher/components/{controls,list_row,action_popover,modal}.rs` 和 `V/page_shell.rs` 扩展现有组件。建议新增 `footer.rs`、`tool_strip.rs` 和 `tool_icon.rs`，在对应 `mod.rs` 注册。用 `RowKind` 决定固定行高，用 `RowVisualState` 表达 enabled、selected、activeRegion、hovered、keyboardFocus。右侧动作由页面生成一份带身份、可用性、标题、快捷键的描述，供底栏、菜单、工具提示、辅助功能和按键共同消费。组件只发意图，不执行 Core。
- 常用项被选中时，移除最近行的活动高亮，保留逻辑选择。菜单打开后底栏与锚点同一目标。鼠标静止时键盘滚动不能触发 hover 抢选。禁用项可读原因，警告、成功和运行状态必须带文本或图形。图标按钮有本地化名称、焦点轮廓和 tooltip。普通文字对比度目标 4.5∶1，控件边界与焦点目标 3∶1，在实际合成背景测。
- 扁平工具图标先按语义枚举映射到现成 `IconName`，缺项再引入许可清晰的单色矢量子集。两端共用一个图标映射表和同一份矢量路径，以第三版 macOS 的扁平线形风格为准。优先匹配 Lucide，缺项补齐时统一线宽、端点与光学大小。不得按平台切换图标库。文件夹、剪贴板、地球、花括号、历史时钟、四格分别表示默认六项。统一 20–24 设计网格，按逻辑尺寸和 DPR 缓存蒙版。无渐变底砖、拟物浮雕、悬停位移或 emoji。真实应用图标沿用 `V/icons.rs` 的异步缓存，站点图标缺失用本地图形，禁止为装饰发网络请求。新增资源需记来源、版本、许可并核对两端打包。
- `uniform_list` 的行外高必须和滚动索引、PageUp/Down、指针命中一致。按页面统一行高，放大字号时统一重算，不能只放大字体。长路径保留末端，裁掉的正文可用键盘打开详情。狭窄时依次隐藏次要尾列、把次操作收到“更多”、把检查器换成可返回的单栏。工具少于五项保持槽宽，零项仍有全部工具与编辑入口。宽度不足时按最小可读槽宽换行，方向键按实际列数移动。

### 3.3 窗口尺寸与原生边界

- 搜索 `LAUNCHER_WIDTH`、`SETTINGS_HEIGHT`、`TASKS_WINDOW_WIDTH`、`desired_window_size`、`effective_window_size`，覆盖 `G/ui/mod.rs`、`G/app/windows.rs`、`V/window.rs`、`V/tool_window.rs`、`G/host/native_window.rs`。现有首页宽 648，任务 920×600，工作台 900×640。建议抽一个纯函数 `layout_for(surface, state, scale, visible_bounds) -> LayoutSpec`，启动、切页、独立窗和测试共用。两端共用第 2 节的逻辑尺寸。标题栏已计入布局时不重复预留高度，系统额外装饰由平台桥换算。叠层不能反向写入用户窗口尺寸。
- 默认字号下，全局空查询 696×408，精简 696×66，↓ 展开。查到 n 项取 `min(408, 155 + max(2,n) × 43)`，无结果 310。当前应用无过滤高 484，有过滤取 `min(484, 158 + max(2,n) × 50)`，无结果 342。加载中保留稳定高度，禁止先闪空态。先量好行高、提示区和阅读缩放再约束到当前显示器的可用工作区。用户调整过的独立窗保留有效尺寸，不因输入重置。
- 同一显示器增减高度时保持搜索框顶部和水平中心，超出工作区才平移。macOS 检查 `platform/macos/window.rs::launcher_frame` 的坐标翻转，Windows 在最终 HWND 边界换算一次 DPI。跨屏重新取工作区。合并同帧 resize，跳过等尺寸，延迟回调检查窗口和展示代次。不能在 GPUI 更新期间同步重入原生窗口。
- macOS 沿用 `G/platform/macos/window.rs` 的面板层级、`restore_gpui_first_responder`、标准窗口按钮。设置与工作台正文不透明。切页恢复正确窗口策略，AppKit 已绘制的红黄绿不要在 GPUI 再画。浮窗与任务保持各自焦点、置顶及关闭语义。
- Windows 检查 `G/platform/windows/backdrop.rs` 的 `strip_window_frame` 和 `V/page_shell.rs::WindowTitlebar`。窗口边框与背景材质分开管理。保留拖动、双击、边缘缩放、系统菜单、Alt+F4 与最大化还原，只有可缩放窗才给最大化入口。系统按钮与自绘命中区不能重叠。勿在每一帧重新安装 subclass。
- 目标为 100%、125%、150%、200% 缩放、不同 DPI 双屏和所有现有阅读字号均可操作。最窄时标题与搜索优先，工具条溢出放进可键盘访问的菜单，列表让出次列，编辑器按现有 `PLUGIN_WORKSPACE_NARROW_WIDTH` 附近实测切换。保留系统文本大小，不整体缩放一张画布。

### 3.4 GPUI 内置窗口材质

**macOS 和 Windows 共用同一条背景规则。** 所有 Anywhere 创建的 GPUI 窗口默认使用 `gpui_kit::WindowBackgroundAppearance::Blurred`。仅在减少透明度、关闭透明效果、高对比或已知效果不可用时使用 `Opaque`。背景选择不接收操作系统、窗口角色、标题、路由或页面类型。切页只改变内容层样式。

锁定的 `gpui-fast 0.1.23` 在 macOS 通过 `NSVisualEffectView` 实现毛玻璃，在支持的 Windows 11 上使用 Desktop Acrylic。系统实现由 GPUI 负责。Anywhere 删除自己的原生材质实现，禁止直接调用 AppKit 或 DWM 设置背景，也不通过 GPUI 请求 Mica、Mica Alt 或纯透明窗口。无需 Liquid Glass、桌面采样、自研模糊或折射 Shader、Web 特效和持续重绘。

#### 各场景的绘制规则

| 场景 | 两端窗口背景 | GPUI 内容层 |
| --- | --- | --- |
| 启动器、搜索结果、当前应用 | `Blurred` | 整窗一层背景，搜索、常用区和列表连续，普通行无独立模糊 |
| 主窗内的设置、文件搜索、剪贴板历史和工作台等工具页 | `Blurred` | 标题区和侧栏可露出底材，正文、编辑器与预览阅读区用实色 |
| 独立工具窗、任务窗、剪贴板悬浮窗、独立 GPUI 弹窗 | `Blurred` | 复用共享主题，不为不同窗口增加材质分支 |
| 窗内动作菜单、确认框、弹层 | 沿用宿主 | 共享浮层色、圆角和阴影，开关弹层不切换背景 |
| 系统菜单、文件面板和系统预览 | 系统管理 | 保持原生行为，不为材质新建窗口 |
| 无障碍或效果不可用时的应用窗口 | `Opaque` | 优先于以上应用窗口规则，根层完整填充实色，高对比采用系统配色。限制解除后恢复 `Blurred` |

**共享绘制规则**。在第 3.1 节的同一份主题中复用六种语义角色。下列名称用于说明职责，可映射到现有令牌，无需另建组件库。

| 角色 | 用途与约束 |
| --- | --- |
| `Window` | 正常模式让底材透出，只按需加轻微着色和细边缘高光。系统已有边框或阴影时不重复绘制。实色回退使用第 3.1 节窗底色 |
| `Surface` | 正文、检查器和阅读区提供稳定底色，保证明暗壁纸上文字可读 |
| `Elevated` | 窗内菜单和对话框使用更实的底色与柔和阴影，避免透出下层文字 |
| `Inset` | 普通输入框和编辑区用轻微底色区分，首页搜索继续无边框 |
| `Selection` | 活动行保持整行蓝底、白字和白色单色图标，键盘焦点轮廓独立绘制 |
| `Interactive` | 按钮使用共享悬停、按下和禁用态，键盘操作即时反馈，减少动态效果时关闭过渡 |

#### T04 迁移顺序

1. 在 `G/app/shell_tests.rs`、`G/ui/theme.rs` 和 `G/platform/material.rs` 先写测试。注入普通偏好，直接断言主窗、工具窗、任务窗和悬浮窗都使用 `Blurred`。分别注入各项限制，断言 `Opaque` 和实色根层。最后一个限制解除才恢复 `Blurred`。替换旧的 macOS 透明窗口断言，避免只用生产函数计算期望值。
2. 简化 [product_window_background](../crates/anywhere-gpui/src/platform/mod.rs)，用同一份可测试的偏好与可用性判断返回 `Opaque` 或 `Blurred`，移除平台分支。[main_window_options 和 auxiliary_window_options](../crates/anywhere-gpui/src/app/windows.rs) 共用这个结果设置 `WindowOptions.window_background`。初始偏好尚未取得时先用实色，读取后按第 5 步同步。
3. 同次迁移中删除 Anywhere 的材质安装、刷新、清理和专用状态。macOS 从 `G/platform/macos/window.rs` 追到 `G/platform/material/macos.rs::install_window_material`，移除手动挂载的效果视图及透明背景写入。Windows 从 `G/platform/windows/backdrop.rs` 移除 `desired_backdrop`、`apply_material`、`DWMWA_SYSTEMBACKDROP_TYPE` 写入及仅为背景扩展整窗的逻辑。检查初始化、系统事件、重新显示与销毁路径，不能在清理时覆盖 GPUI 的背景。保留偏好读取、窗口边框、裁切、拖动、缩放、焦点和命中测试。用 `rg` 核对调用后删除失效代码，不保留旧实现开关。
4. 统一根层绘制。移除 `V/appearance.rs::uses_opaque_canvas` 中 macOS 恒为透明的特判，解除 Windows 对 `window_uses_opaque_background → has_window_backdrop → has_material` 旧状态链的依赖。`V/render.rs` 的 `opaque_canvas` 和 `G/ui/theme.rs::window_background` 共用第 2 步的判断。正常时根层允许 GPUI 的模糊透出，回退时完整填色。保留兼容版网页画布同步。GPUI 设置接口不返回合成成功标志，不能据此声称实机效果已通过。
5. 在 `V/appearance.rs` 和已有窗口更新路径中，仅当偏好或效果可用性导致背景枚举变化时，才对受影响的窗口调用 `window.set_background_appearance(...)` 并同步根层。偏好未变时，切页、返回、唤起、输入、滚动、明暗主题切换均不重设背景。禁止在绘制期间反复写入、重建窗口、重置输入法或移动焦点。

## 4 首页数据与动作

### 4.1 状态和持久化

当前 `V/home.rs::render_launcher` 顺序是搜索、范围、标题、提示和结果。`G/launcher/model.rs` 的 `MAX_HOME_ROWS` 为 5，原型空查询露出四行。第一版保留模型第五行和排序，列表视口显示四行，向下可滚动至第五行。只有全局空查询且没有模态、内容输入、当前应用范围或上级导航时显示常用区。`C/core/search/candidate.rs::compare_empty_query_candidates` 仍决定可见顺序。空榜尚未加载应用时不得造示例补齐。按真实 Usage 判定“最近使用”，若只有推荐项则标为“建议”，不把使用频次排序描述成时间倒序。严禁混入应用历史或剪贴板数据。

建议新增 `V/home_tools.rs` 与纯模型 `G/launcher/home_tools.rs`，在 `mod.rs` 挂载。以下为数据约定，字段名可按现有风格调整。

| 对象 | 最少字段与不变量 |
| --- | --- |
| `HomePreferences` | `toolIds: Vec<String>` 有序、唯一、最多五项，`compact: bool`。无配置用默认，显式空数组保留。仅存标识与模式 |
| `HomeTool` | 稳定 ID、本地化标题键、图标语义、入口种类、可用性和原因。运行时投影，不序列化授权或执行对象 |
| `HomeState` | 逻辑区域、当前工具 ID、返回锚点、弹层类型、最近一次保存成功值、待保存版本、待解析动作版本。每窗口各自拥有 |
| `ReturnAnchor` | 来源页面、查询、范围、稳定行 ID、滚动锚点、区域、工具 ID。只恢复展示，执行时重取当前候选 |
| `ToolIntent` | 宿主导航、解析命令、选择来源、打开全部、编辑。编辑与全部永远不占固定槽 |

1. 在 `G/host/preferences.rs::HostPreferences` 增加带默认值的独立 `home` 子对象。推荐默认 `{"toolIds":["files","clip","browser","json","history"],"compact":false}`。旧文件缺字段自动迁移。读取时局部处理错型、去重与上限，不让一条坏固定项破坏全局快捷键。固定的可选工具临时缺失时保留位置并显示原因，用户可移除。未知 ID 不可执行。恢复默认只重置工具顺序，保留精简模式。
2. `G/host/runtime/settings.rs::set_preferences` 会重配目录、应用索引和系统效果。新增窄写入 `set_home_preferences`，经同一 `preferences_write` 串行队列，在 blocking 线程读取最新有效配置，仅替换 `home`，调用 `HostPreferences::save` 原子私有写入，成功再更新 `preferences_cache`。普通设置保存同样在锁内按最新值合并 `home`，防止旧草稿覆盖新顺序。搜索所有 `HostPreferences {`、`from_presentation` 与设置重建路径。主窗持有写入队列，不能按键一次创建一个未受限任务。
3. 排序立即反馈，最多一个写入在途和一个可覆盖的最新意图。每次变更增加序号，旧确认只能推进已保存基线，不得覆盖较新界面。失败且无更新时回滚到最近成功顺序并提供重试。关闭编辑弹层不撤回已生效变更，退出前处理最后一次待写。禁止在 render 做存储、目录读取或热键注册。
4. F2 面板双列、按显示顺序导航，显示已固定数与位置。满五项后新增给出可读提示，不挤掉旧项。移除当前项后优先同槽下一项，再取前一项或“全部工具”。排序后焦点跟随 ID。全局搜索开始时关闭工具焦点并恢复搜索结果，清空后回到首页。

### 4.2 稳定入口怎样变成可执行候选

| 入口 ID | 查找依据 | 落地点 |
| --- | --- | --- |
| `files` | `C/features/filesystem/workspace.rs` 的 `core.files.search` | `HostView::FileSearch`，保留目录授权和搜索启用检查 |
| `clip`、`shelf` | `C/features/clipboard.rs` 的 `core.clipboard.history`、`core.clipboard.shelf` | 历史页与 `LauncherEvent::OpenClipboardShelf`。进入页面不得自动开启记录 |
| `browser` | `C/features/browser.rs` 注册的 `core.browser.<browser>.<mode>` | 按实际启用浏览器与平台模式选择，解析为 `browser.workbench` |
| `history` | `C/features/application_history.rs` 的 `core.application_history.<source>.open` | `application.history` 需要有效 `PageInput`，没有通用 `core.application_history.open` |
| `json` | `native:dev.anywhere.json-workspace:open` | `plugin.workspace`，用当前安装包签发的输入 |
| `transform`、`snips` | 按已启用包与命令查询目录，原生工作台和 `runtime=list` 分开 | 复用 `PluginWorkspace`、`WebList`，缺包给管理入口 |
| `text` | 第 7 节新增第一方命令，建议 `core.text_pad.open` | 新增 `NativeTool` 处理器，禁止映射到旧 HTML |
| `tasks`、`packages`、`settings` | 复用现有任务事件、`open_package_manager`、设置入口 | 保持各自窗口所有权及未保存决策 |

首页展示按逻辑 ID，打开时才解析当前有效的动作。浏览器或历史存在多个来源时优先使用仍有效的用户显式选择，无选择则弹可键盘操作的来源菜单。没有可用源要显示启用或授权入口。工具目录缓存按目录版本失效，不能依赖首页前五条推断工具是否安装。

按以下顺序实现，先写失败测试再接渲染。

1. 参照 `V/navigation.rs::start_action_shortcut_resolution` 和 `G/host/runtime/actions.rs::wait_action_shortcut`，抽出按命令 ID 等待的公共请求，复用 `C/application/catalog/shortcuts.rs::wait_action_binding`。传当前 session、revision，附带窗口 ID、页面代次、查询代次、本次意图序号。不得伪造快捷键、改全局绑定或重抓前台应用。
2. 先核对 `C/features/tools.rs::EntrySource::binding_offers` 和 `C/application/session/snapshot.rs`。宿主入口已能独立于可见榜单提供绑定，并会对更具体的上下文目标去重。`C/application/catalog/shortcuts.rs` 内的 `binding_offers` 只从本次 session 的执行候选和搜索候选取可用项，目录存在不保证有候选。空查询分页、非空搜索下 F3、当前应用缺上下文各写一例。若完整会话确无候选，先保存返回锚点，再走已有受控查询或专用绑定解析，等新快照授权完成再显示选择。禁止用固定字符串拼接 `HostView`、合成候选或直接调用 OS。
3. 沿用 `V/streams.rs::apply_shortcut_resolution` 及其 `resolve_generation`、`resolving_screen` 保护。收到 `BindingResolution { state, candidates, requires_choice }` 时核对窗口、页、查询、session 和请求仍匹配，用 `V/live_state.rs`、`G/launcher/snapshot_gate.rs` 处理版本。相同游标可复用已接受快照，旧游标必须丢弃。空结果或被禁用给出原因，多项或要求选择时显示目标选择器，一项且可执行才继续。改变搜索、关窗、换页、包替换或新意图均作废旧请求。
4. 复用 `V/dispatch.rs` 的选择执行及结果处理，传绑定结果的 revision 和候选 ID 给 `LiveLauncher::execute`。Core 在 `C/application/execution/request.rs` 入队前冻结目标、上下文、来源、授权，在 worker 复核并记录 Usage。由 `open_action_destination` 消费真实结果。失败不跳页、不记二次 Usage。主操作、菜单、鼠标和键盘必须走同一入口。
5. 在 `V/screen_routes.rs::open_screen/go_back/retire_active_tool_screen` 与 `capture_parent_workspace` 接入返回锚点。Esc 先离开子页，再恢复原选择和滚动位置。原项已消失时定位最近仍存在项，绝不自动执行替补项。窗口隐藏立即撤销执行，保留输入的 15 秒上限不变。恢复 UI 不复活插件句柄、旧动作或预览。

## 5 键盘

### 5.1 先统一路由，再添加快捷键

`P` 表示 macOS Command 或 Windows Ctrl，通过 `G/platform/keyboard.rs`、`primary_key_binding`、`primary_only()` 与平台标签格式化。Windows Win 键和 Ctrl 必须区分。全局唤起保持已有默认及用户配置，注册失败按 `G/host/hotkeys.rs` 回滚并显示真实可用组合。不要用全局热键实现 F2、F3、F6。

当前有三条入口，`V/keyboard.rs::intercept_window_keystroke`、`V/input.rs::handle_key_with_repeat`、`V/actions.rs::bind_keys`。建议增加纯函数 `route_key(context, event) -> PassToEditor | PassToWidget | Handle(intent) | ConsumeRepeat`。复用现有 `KeyInput/KeyFlow`，同一动作只在一处执行，只有已处理或明确屏蔽连发才调用 `prevent_default + stop_propagation`。鼠标和辅助功能走同一 intent。不要额外装第二个全局 interceptor。

按下面顺序处理，窗口内事件不能发给其他窗口。

1. 校验 window handle、presented、当前焦点、展示代次。系统菜单、原生文件面板和输入法候选窗拥有自己的事件。带 marked text 或处于组合阶段的编辑器优先处理方向、空格、回车、Tab、Esc，不触发默认动作或工作台计算。在当前 `InputMode::Content` 特殊分支、F6 和 `PluginWorkspace` 提前返回前也检查组字。
2. 快捷键录制、确认框、编辑弹层、PopupMenu、操作菜单、预览按最上层拥有者分派。模态锁住 Tab，Esc 仅退一层。录制已有取消组合保留。富文本和多行编辑器的选择、复制、撤销、重做、换行、光标移动优先。输入事件以编辑器 text input 为准，不从物理键名推断字符。
3. 处理本区域 F6、工作台专属命令、既有用户本地快捷键，再处理页面默认键和导航。保持现有本地快捷键可覆盖部分默认操作的约定，例如剪贴板 P+F。对新增默认键在录制界面提示冲突，已有用户配置不静默清空。底栏只展示当前实际生效的按键。
4. 对普通文本输入让 GPUI 输入系统接管。首页建议由查询编辑器保持输入法客户端，通过逻辑焦点切换常用区，或为工具区实现可转发文本输入的焦点代理。必须同时让辅助功能知道当前项。切到工具时不能仅靠 keydown 重放第一个英文字符。验证拼音、粘贴、死键、emoji、AltGr 均只提交一次。离开工具进入真实按钮或弹层后停止转发。
5. 仅方向键、翻页等移动允许连发。执行、固定、删除、显示菜单、开关预览与关闭忽略 repeat。焦点句柄由每窗口长期持有，行按 ID 定位，不在 render 反复创建。`G/app/events.rs` 有延迟回焦，检查展示 epoch 之外还要检查用户是否已经移动焦点。键盘切换到工具后不能被迟到的自动聚焦抢回。

### 5.2 键表与冲突决定

| 焦点或状态 | 操作与预期 |
| --- | --- |
| 全局空查询 | 初始输入框有光标，第一项可执行。Tab 或第一行 ↑ 到常用。↓ 移动结果。精简时 ↓ 展开，Tab 展开并进入常用，F2 编辑，F3 全部 |
| 常用工具 | 整条一个 Tab 站点。← → 移动，Home / End 到两端并包含“全部工具”。Enter 或 Space 打开，↓ 到最近第一项，↑、Shift+Tab、Esc 回输入。Tab 后可达编辑、范围和底栏。直接输入开始搜索 |
| 常用编辑与全部工具 | F2 编辑，方向导航，Space 切换固定，Shift+←/→ 在工具栏和编辑框都可排序。F3 全部，Enter 打开。Tab 与 Shift+Tab 可达关闭、恢复默认、完成。Esc 还焦原 ID。F 键被系统占用时所有操作可从菜单到达 |
| 非空搜索或当前应用 | ↑ ↓、PageUp/Down 按可见行数移动，Enter 执行。Tab 进入范围组，← → 切换，Tab 离开，Shift+Tab 反向。P+1…9 只执行可见且标号一致的行。滚动后同步标号和目标，禁用、隐藏、弹层遮挡或工具区活动时不得误发 |
| P+Enter | 仅启动器切换当前应用与全局。原 `ToggleRootNavigation` 移到“更多 → 导航”和范围菜单，保留原导航选项。浮窗 `CopyAndReturn` 与工作台运行键继续按页面生效。保留 Shift+Enter 文件搜索入口 |
| 操作菜单 | P+K 或 Shift+F10 或右键打开同一菜单，↑ ↓、Home/End、Enter、Esc。选中项变化、失效或列表换代时关闭旧菜单。Tab 可达按钮，危险确认初始聚焦取消，不把开启菜单的回车透传到确认 |
| 文件、剪贴板、浮窗 | 查询实际为空且有合法选项，Space 开关预览，P+Y 显式预览，P+L 关闭并还焦。含空格的非空查询按空格正常输入。不可预览时给出可读原因，缺外部 QuickLook 不阻塞文件操作 |
| 页面区域 | F6 / Shift+F6 正反向切换搜索、列表、检查器、编辑区或工具栏。Tab/Shift+Tab 遍历可交互控件，复合控件内部方向键导航。没有可用项就跳过，永远可回搜索 |
| JSON 工作台 | 正文 Tab 缩进，Shift+Tab 反缩进，F6 到公式，公式 Enter 立即运行，Shift+F6 回正文。输出只读可选中、复制。模式、缩进、示例、独立窗和更多按钮均需可达。无公式工具跳过公式 |
| 设置、任务、管理 | 设置 P+S 保存、F6 切换侧栏与表单，录制优先。任务 P+. 停止、P+L 返回启动器，保留详情切任务组合。管理页焦点可到导入、筛选、行开关、更多和确认框 |
| 返回 | Esc 依次交给 IME、顶层菜单或对话框、预览、工具区域、非空搜索、父页、主窗隐藏。每次只处理一层。设置脏草稿走现有关闭决策，独立窗走自身关闭流程，编辑正文不能被 Esc 清空 |

**需要主动消除的冲突**。`V/actions.rs` 的 Launcher 目前把 P+Enter 绑到 `ToggleRootNavigation`，操作菜单注册表未覆盖全部页面。`V/file_search/controller.rs` 的 Tab 在输入框直接换类型，`V/keyboard.rs` 的工具页分支可能直接吞掉 Tab，浏览器还会循环模式。将这些行为改为“Tab 聚焦组，方向键选择”，保留菜单等价入口并同步更新既有行为测试和使用指南。`V/input.rs::handle_launcher_quick_index_shortcut` 当前按模型下标取值，改为和行尾标签共用一份 `digit → stable row ID` 映射。`V/plugin_workspace/controller.rs::handle_plugin_workspace_shortcut` 有独立的 `effective_shortcut`，把新规则接到 `V/plugin_workspace/model.rs` 的该表，保留 Ctrl+Tab 切模式、P+L 聚焦公式、P+Shift+C 复制结果，避免另一个处理器重复执行。

## 6 逐页落地

每项均需深浅两色、双平台、鼠标与键盘、加载、空、失败、恢复、丢焦和返回。现有能力先做功能对照，原型中新出现而后端未提供的操作需补真实契约与测试，不能上架无反应按钮。以下目录均相对于第 1 节缩写。

### 6.1 启动器与当前应用

- `V/home.rs` 组装搜索头、常用或分类、结果、页脚。`V/candidate_row.rs` 和 `G/launcher/presentation.rs` 负责图标、标题、匹配高亮、作用目标和尾列。输入首字符即隐藏常用，不卸载查询编辑器。`V/object_panel.rs` 的主动作与菜单共享当前对象。启动器根导航、内容模式、设置入口和权限提示都要保留。
- 当前应用继续使用当前会话的 `InputMode` 和范围，不另造一份结果模型。上下文行放真实前台应用、可用路径层次和动态分类，行副文放命令或类别，尾列显示实际目标。Git 仓库根与 Node 项目目录分别显示。Scope 只过滤动作，Context 决定适用性。多个工作区根或同名应用必须选择。无辅助功能权限仅移除不可用菜单。Windows 自绘菜单不可假造。
- 验收覆盖空、无结果、恢复、精简、更多、绑定冲突、Scope、回车目标和快速换前台应用。模拟结果在指针静止或按下后换序，禁止对另一对象执行。

### 6.2 文件、应用历史与浏览器

- 文件页改 `V/file_search/{model,render,controller}.rs`、`V/preview.rs`。顶部目录与检查器按钮，独立搜索框、类型与排序、文件名和路径、可用时的大小与时间。先查 `C/application/files/{workspace,preview}.rs`、`C/features/filesystem/{scan,result_store}.rs` 与协议是否已有范围、排序和元数据。缺字段按可见页批量异步补，缺值留白。若支持最近修改排序，排序键必须进 Core 查询身份、排序合并、分页和取消逻辑，禁止只重排当前页。重查撤销旧预览、旧分页和待执行动作。保留文件、目录、工作区文件、远程 URI 分型。
- 历史页改 `V/application_history/{model,controller,render}.rs`。一个选定来源配搜索、行列表、来源菜单和对象动作。来源切换先废弃旧会话，结果按来源和请求版本校验，区分无历史、授权失败、来源损坏。保留自定义来源、打开方式和回退操作。关闭时检查 `release_workspace`。
- 浏览器改 `V/browser/{model,controller,render}.rs` 和 `G/host/runtime/browser.rs`。浏览器选择、资料、模式与查询一起构成请求身份，旧标签切换返回不得污染新书签列表。Mac 按实际能力显示标签页，Win 仅书签与历史。链接显示域名、所属资料，操作注明将使用哪个资料。切换源后选中第一条有效项。关闭时检查大 Vec 的容量是否仍保留。

### 6.3 剪贴板历史与悬浮窗

- `V/clipboard/{render,rows,interaction,requests,model}.rs` 负责搜索、类型分段、左侧列表与右侧检查器。默认左右近似等分，窄屏切换详情。检查器按选中 ID 懒加载文本、图片、色值、链接、JSON 与文件。快速移动时只让最后一项发布。图片遵守既有限额并按可见尺寸解码，列表不能持有每张原图。JSON 从真实对象动作进入工作台，不读一次当前系统剪贴板来代替选择。
- 关闭记录是默认值。未开启、暂停、无匹配、已清空、删除确认与容量错误分别呈现。删除检查当前记录身份，删除历史不清系统剪贴板。复制、纯文本复制、固定或移除、送入工具按后端提供的对象操作与权限显示。
- `V/clipboard/shelf.rs`、`G/app/windows.rs` 处理浮窗。显示单列、当前选中与主动作，保留原粘贴目标及窗口复用。P+Enter 执行复制并返回，P+Shift+Backspace 走删除确认。浮窗关闭不重置主窗查询。测试重复唤起、原应用退出、焦点被其他窗夺走和复制失败。

**剪贴板到 JSON 是需要新增的真实动作。** 当前 `V/clipboard/interaction.rs::execute_clipboard_action` 用数字区分复制、预览、删除、刷新等，历史与浮窗的序号还不一致。必须先消除索引歧义。

1. 新增 `ClipboardActionKind`，由相同的动作描述数组生成行、键盘移动、底栏与执行。先保持原操作集合与顺序，测试空列表只能刷新、窄屏详情、悬浮窗复制并返回，然后在历史页插入“在 JSON 工作台中打开”。不要依赖示例记录 ID、截断摘要或第二项固定位置。
2. 在 `G/host/runtime/clipboard.rs` 新增窄请求，携带当前历史记录 ID、记录版本、窗口、查询和动作代次。借用 `C/features/clipboard/service.rs::inspect_payload` 的读取前后 epoch 与保留期限校验，获取该条完整授权纯文本，拒绝图片、已删除、已过期或超限。若快照没有内容版本，补充不可逆的内部版本标识并在交接时复核。禁止读取或临时改写系统剪贴板来传数据。
3. 参照 `C/application/execution/objects.rs` 的选择票据、注册表、授权和版本检查，新增有界文本对象交接。由 Rust 只把用户指定的文本交给目标命令获准的 resolver，确认是该插件支持的 JSON 且具备 `context.read`，生成本次候选后走标准冻结执行。不得广播历史正文给其他插件、给脚本原始路径权限或修改全局采集设置。插件被禁用、替换、查询换代、旧记录删除或用户已返回时丢弃迟到结果。工作台用自己的 TextHandle，历史页只保留返回锚点。无法交接时留在原页并展示原因，不能退化成打开空工作台。

### 6.4 工作台、文本与片段

- JSON 与转换共用 `V/plugin_workspace/{model,render,controller,editor,adapter}.rs`。头部为模式、可选公式输入和运行，次行为状态与操作，正文两栏各自有标题、统计、滚动与焦点边框，底部为行列和缩进。菜单选择和焦点变化不能重建编辑器。输入变更立即标记旧输出过期，清除旧复制资格。沿用 `plugin_workspace_run_now`、自动计算和 IME 同步，手动运行取消同版本待调度任务。
- [JSON Workspace](../plugins/examples/json-workspace/README.md) 已是 API 1 原生工作台。模式、公式前缀、动作来自 manifest，不能在通用宿主按包名写 JSON 分支。保留 `this`、`$` 固定前缀、300 ms 防抖、2/4 空格、整段粘贴、原始数字精度、重复键、错误定位、UTF-16 选区、降级高亮与 1 MiB 输入输出限制。原型的格式化、压缩应区分“复制结果”和“替换正文”，沿用真实动作标题。若提供替换，需新增受控编辑事务与撤销，不能把复制暗改为覆盖。
- `plugins/examples/native-text-transform` 是可安装的原生示例，当前仅大写和小写。原型另外三种模式在插件源码扩展，先定义标题格式的单词边界、按字素簇反转、清除空白行并保留换行风格，覆盖中文、组合符、emoji、CRLF 与空输入。宿主按描述渲染，无公式时释放公式槽，不把模式硬编码给所有工作台。示例按钮若不存在数据契约，先实现有界、可本地化的插件示例载入动作，非空正文先确认，保留撤销。
- 文本草稿走第 7 节。代码片段改 `V/web_list/{model,render,controller}.rs`，复用 `open_web_list`、`schedule_web_list_query`、`run_web_list_primary_action`。命令等宽，说明和分类为次级，Enter 复制，禁止把示例 Shell 文本当执行指令。保留空、过滤、刷新、操作、权限失败与旧回复淘汰。

### 6.5 任务、插件管理、设置与菜单

- 任务用 `V/tasks/{model,controller,render}.rs`。左栏约 24% 宽，搜索与状态列表一起滚动管理，右侧显示选中任务的标题、工作目录、折叠命令、输出与诊断、停止或重试。`detail_is_current` 为假时不能显示旧详情或操作旧任务，复用行缓存和 `update_follow_output`。用户上滚时暂停跟随，回到底部再恢复。清理仅作用于已结束任务。重试先走现有资格校验，缺权限给出明确原因。关窗停止 UI 轮询，不能误杀后台进程。
- 插件管理改 `V/web/{packages,model,native_model,controller,interaction}.rs`。原生和 Web 两个来源仍分别请求，新增“全部”为只读合并投影，主键用包类型与包 ID，计数基于真实数据。分类只使用可靠元数据，无分类可用时不造假。搜索、开关、导入审查、权限、禁用、升级、回滚与卸载走所属服务。弹出确认时记录类型、ID、来源和摘要，任何变化使确认失效。导入文件选择与审批要可取消，刷新不得移走选中包。第 7 节严格版显示网页命令不可用原因。
- 设置 `V/settings/layout.rs` 负责宽窄切换。默认侧栏约 188，内容水平留白约 20。通用、快捷键、上下文、搜索、剪贴板、应用历史、功能逐一改对应子文件。通用页外观使用三个缩略示意与单选语义，跟随系统、浅、深。设置分组允许同组细分隔线，避免每行独立大卡片。保留登录项、录制冲突、动作与条件绑定、选择授权目录、目录批量编辑、暂停、存储、清空确认、自定义历史来源、功能开关、插件入口和保存错误。`G/settings/model.rs`、`V/settings/controller.rs` 保留草稿与保存决策。只改布局时禁止即时改写所有系统设置。
- 菜单用 `G/platform/macos/status_item.rs` 和 `G/platform/windows/tray.rs`，由 `G/app/events.rs` 路由当前应用、全局搜索、任务、设置和退出。实际注册成功才显示快捷键，跟随语言刷新。菜单项高度、图标、圆角和焦点由系统控制，292×314 仅供信息密度参考。菜单关闭要把焦点交还正确窗口。系统原生面板与系统菜单不做像素级仿制。

## 7 无网页渲染

### 7.1 需要区分的运行路径

| 路径 | 当前事实 | V3 要求 |
| --- | --- | --- |
| 第一方页面与包管理 | Rust GPUI，状态菜单由系统绘制 | 继续使用原有宿主，禁止引入 DOM、HTML/CSS、Electron、Tauri 页面、浏览器画布、网页贴图 |
| JSON、Text Transform | `C/application/native_plugins/mod.rs` 内置 JSON，转换为可安装示例。API 1，QuickJS 处理事件，GPUI 画工作台 | 保留宿主文本、版本、权限和限额，禁止把正文转给浏览器。不要假设干净安装有全部示例 |
| Quick Snippets、Issue Link、Background Context | API 2 的 list 或 background，可运行有界 QuickJS，无需网页显示 | 保留原生列表、后台计算与 broker。应用历史来源转换也使用计算脚本，不随网页宿主移除 |
| Text Pad、Selected CSV | `plugins/examples/web-text` 与 `selected-csv` 是独立网页示例。`C/application/web_plugins/builtin.rs` 没有内置 Web 包 | V3 文本草稿提供独立原生实现。CSV 不在 15 页内，已有 HTML 插件保留独立兼容构建，不得为它给默认启动器预热网页内核 |

**交付边界**。严格版和兼容版共用相同的产品页面、主题和组件，构建开关只控制传统插件的网页宿主能力。默认 V3 产品构建不含网页渲染宿主，15 个页面都不能走网页，纯计算脚本不负责任何界面。旧第三方任意 HTML 插件无法在去掉网页内核后原样运行。建议另保留显式选择的旧插件兼容构建，原生版保留安装信息与用户数据，升级前明确告知差异。兼容构建不参与“无 WebView 二进制”的通过结论，兼容路径也不能作为 V3 页面实现。禁止静默卸载插件或后台自动切到兼容版。此处是推荐的发行取舍，本轮没有改变发行默认值。

### 7.2 新增第一方文本草稿

1. 在 `C/features/` 按现有静态 feature 模式增加 `text_pad`。搜索 `core.files.search`、`HostView::NativeTool`、`features/catalog.rs`、`features/module.rs`、`features/contribution.rs` 与 `C/application/catalog/features.rs`，照现有第一方工具完成模块、策略、动作、中英文关键词与目录注册。以独立 ID 返回 `NativeTool { id: "text.pad", input }`，无需新造 Web 或脚本协议。默认空白打开，可按当前已授权的文本显式创建。不能让同名插件接管，也不能读取未授权剪贴板或文件。新增命令不能绕开当次执行冻结。
2. `V/mod.rs` 新增 `Screen::TextPad` 和懒创建状态，`V/text_pad/{mod,model,controller,render}.rs` 新建。查 `rg 'Screen::PluginWorkspace|Screen::WebTool' crates/anywhere-gpui/src` 补齐 `dispatch/render/screen_routes/navigation/keyboard/editor/window/tool_window`、标题、焦点与隐藏清理。输入解析有界，未知工具仍进 `UnsupportedTool`。若开放独立窗，必须有独立 session 与内容所有权，不能复用旧文档绑定。
3. 复用 `V/plugin_workspace/editor.rs` 的 GPUI 编辑器接入方式，单栏纯文本，标题、示例、复制、清空、行列、字符与行数。空时显示占位并禁用复制。正文单份所有权，统计按变更更新，避免逐帧全文扫描。支持撤销、重做、IME、全选、键盘选区与原生粘贴。建议第一版按 1 MiB UTF-8 上限，超限拒绝本次插入并保留原文和选区，勿截断中文。清空或覆盖非空草稿可撤销。当前 `plugins/examples/web-text/dist/main.js` 只有单个编辑器，处理获准文本导入和标题变化。旧截图说明提及多标签，需用原安装包复核。若存在多草稿能力，在第二份草稿创建时才显出标签栏，按稳定草稿 ID 独立维护内容与撤销。保留新窗口、刷新和标题等价入口，刷新不能无确认丢稿。
4. 草稿限当前工作会话，界面写清保留范围。非空草稿在真正丢弃前给出复制、放弃、取消，Esc 默认取消。主窗意外隐藏按既有保留上限处理，若会造成未确认的草稿丢失，采用编辑期禁止自动失焦隐藏的工具窗策略。严禁把正文写入 Usage、配置、日志或数据库。关闭后释放编辑器、订阅和撤销缓冲。

### 7.3 把旧网页宿主变成可选依赖

以下 feature 和命令是**待实现目标**。按顺序做，避免一开始删除依赖造成大量无关编译错误。

1. 在 `crates/anywhere-gpui/Cargo.toml` 新增 `legacy-webview = ["dep:gpui-webview", "dep:wry"]`，两项标为 optional，保留版本。迁移中显式测试两种构建，最终默认 features 不包含它。勿改 `gpui-fast` 后端。`cargo tree -e normal` 查真实目标依赖，遇到其他引入者用 `cargo tree -i wry` 逐个定位，不以 Cargo.lock 里是否出现名字判定。
2. 拆 `V/web/surface.rs::WebSurfaceState`，将包管理、确认、交互、unsupported 这些 GPUI 状态留在公共层。文档、`Entity<WebView>`、脚本、IPC 与重载只由可选子模块持有。`G/web_tool.rs`、`V/web/document.rs`、`V/web/controller.rs` 中实际创建和执行脚本部分、`V/appearance.rs`、`G/platform/{mod,windows}.rs` 的 wry 类型和调用分别加边界。用 `rg 'gpui_webview|wry::|web_tool::|\.web_surface\.|WebViewBuilder' crates/anywhere-gpui` 查漏。保留认证交互、列表和包管理的公共类型，避免到处复制空实现。
3. 由前端在 `C/application/frontend_runtime/` 装配注入“允许网页显示”的能力值，Core 仅接收能力，不依赖 GPUI 或窗口。沿 `C/application/web_plugins/{catalog,invocation,packages,application}.rs` 核验 `PluginRuntime::Webview`。严格版在展示与执行两处拒绝网页命令，混合包按命令区分，保留 list 与 background。阻断快捷键、文件关联、旧候选、独立窗和恢复路径。不得先分发再吞掉 `HostView::WebPlugin`。旧目的地意外到达时撤销 invocation、提示不支持，不创建文档。
4. 兼容版继续校验包审批、origin、CSP、导航、新窗、文档绑定和代次。仅用户明确调用传统插件后才能建网页，关闭清理。严格版无此构造函数。`TextHandle` 只对精确 session、page、generation 有效，包、窗口或会话更换后废弃旧计算、粘贴、复制与命令令牌。保留 `plugin.<package-id>.*` 命名空间和 Rust broker。不能用 JS 获得任意路径或系统权限。
5. 检查 `scripts/check-gpui.sh`、`scripts/check.sh`、`scripts/build-gpui.sh`、`scripts/package-windows-test.py`、`scripts/package-windows-release.py` 与 `.github/workflows/portable.yml` 的编译参数、依赖检测、插件样例和测试分组。严格包不要求 WebView2，兼容构建显式命名和说明，旧网页回归仍在兼容矩阵运行。补充 `docs/windows.md`、`docs/usage.md`、`docs/plugin-development.md`。不要把 SDK 开发依赖打进客户端。

```sh
# feature 落地后，两个平台分别执行。默认与无默认都必须检查。
cargo test --locked -p anywhere-gpui
cargo test --locked -p anywhere-gpui --no-default-features
cargo test --locked -p anywhere-gpui --features legacy-webview
cargo tree --locked -p anywhere-gpui -e normal --target aarch64-apple-darwin
cargo tree --locked -p anywhere-gpui -e normal --target x86_64-pc-windows-msvc
```

验收时自动解析目标树，默认和 no-default 两种均拒绝 `gpui-webview`、`wry`、`webview2-com`、`objc2-web-kit` 等网页宿主依赖。有系统传递依赖要查清来源并消除，不能只删掉检查。macOS 用 `otool -L`，Windows 用 `dumpbin /DEPENDENTS` 补查产物，动态加载还要跟踪进程、模块和创建计数。用 15 场景走查验证网页创建计数为零，包含点击包管理和恢复路径。系统自动加载模块、Quick Look 服务和浏览器数据来源要单列归因。仅未发现子进程不足以证明从未构造 WebView。

## 8 性能

### 8.1 已跑的 release 探针

[原始 JSON、环境与探针源码摘要](native-ui-v3/probes-macos.json)来自 Apple M5、macOS 27.3、同一未提交工作树。已重新用 `--locked --offline --release` 编译。以下数值只用于定位成本。Windows 尚无对应测量。

| 探针 | 结果 | 正确解读 |
| --- | --- | --- |
| `projection_measure`，10,000 个预建候选 | 5 轮，每轮预热 10 次再采 100 次。重建投影并访问八行的各轮 p50 中位数 123.958 µs，p95 中位数 149.083 µs。投影保留增量每轮 77,997 B | 未启动 GPUI 运行时，不含 Core 建快照、布局、字体、光栅化、GPU 和呈现 |
| 同探针，只更新元信息 | 各轮 p95 中位数 0.167 µs | 表示复用投影的微基准，不能当作按键响应时间 |
| `file_result_memory`，10,000 / 50,000 行 | 整个候选数组深复制新增 6,138,890 / 30,738,890 B。共享 Arc 的该步新增申请为 0 B | 这是两种操作的合成对比，未证明实际产品在每次查询都复制了该数组 |
| 同探针，固定窗口 | 64、10,000、50,000 行样本中，另建首 64 行的有界状态均为 77,946 B | 原始大数组仍存在，数值仅计新增 Rust 请求字节。与上行投影不同，不能相减推断整机节省 |

可重复运行以下命令。首次缺依赖时先按开发文档准备 Cargo 缓存。文件遍历探针只在 macOS 可用，使用合成文件，单独计量，未纳入上表。

```sh
mkdir -p build/ui-v3-measure
cargo build --release --locked -p anywhere-gpui --example projection_measure
cargo build --release --locked -p anywhere-core --example file_result_memory
for run in 1 2 3 4 5
do
  target/release/examples/projection_measure > "build/ui-v3-measure/projection-$run.json"
done
for rows in 64 10000 50000
do
  target/release/examples/file_result_memory "$rows" > "build/ui-v3-measure/rows-$rows.json"
done
cargo build --release --locked -p anywhere-core --example file_search_measure
python3 scripts/bench-file-search.py --output build/ui-v3-measure/file-search.json
```

### 8.2 优先限制内存增长的地方

1. **文件候选**。`V/page_shell.rs::render_scrollable_uniform_list` 已按 Range 渲染，`G/launcher/model/rows.rs` 延迟生成文件行，协议 `CandidateList` 已有 Arc 分页。`C/application/files/workspace.rs` 仍会扩展 `file_candidates`、`file_candidate_indices` 并 `append_page`，虚拟化不限制已访问总量。先加计数，连续往返 1、10、100、500 页，记录可见数、持有页数、索引字节、旧快照强引用和查询结束后留存。不能将这些字段打到含路径的日志。
2. **有界分页方案**。若页数与内存持续线性增长，独立工单处理。保留 `C/features/filesystem/result_store.rs` 的有序合并、取消与预算。现有连续游标不能假定可随机回读。先提供按查询代次与页号回读的有界索引或可重放的页记录，复用私有存储及清理策略，验证回滚动精确后再做淘汰。以现有 `PAGE_SIZE = 64` 为起点，试验可见范围前后各两页，保留选中页及在途执行所需冻结目标。真实窗口比一页高时扩大可见范围。页面视图、执行候选、ID 索引和快照引用同步释放，只存轻量总数与锚点。滚回时重新加载、核实查询身份和授权，加载中 Enter 不执行。禁止直接截断到前 64 条、改变全量排序、复用旧候选或把已选择对象替换为同下标对象。测试跨页去重、并发增量、磁盘预算不足、删除文件、改词后旧页迟到和关闭清理。
3. **图像**。`V/icons.rs::request_application_icons` 目前从 projected rows 收集图标，改为可见范围加有限预取。沿用 `G/launcher/icon_cache.rs` 的淘汰、失败重试、`trim_for_idle` 与 `drop_render_images`。CPU 淘汰后调用已有 `window.drop_image` 路径，关闭时取消请求。图片按解码后字节计费，沿用更严的现有限额。建议首轮可见缩略与图标共 16 MiB、隐藏 4 MiB，放大检查器仅保留当前图并单独记录。禁止在 UI 线程同步读盘或解码全图。
4. **隐藏与编辑器**。默认仅首页输入框就绪，设置和工作台沿用延迟初始化。检查 `V/navigation.rs`、`V/screen_routes.rs`、`V/state.rs`，隐藏即撤销授权、结束预览、取消订阅与轮询，过期释放缓存与大型编辑器。短时恢复遵循原有保留机制。浏览器 `model.close()` 按容量阈值回收大容器，参考历史 `release_workspace`。不能在每次按键上 shrink。任务按增量文本和可见行更新，没有新输出不刷全窗。全图预览、语法高亮、文本统计和插件计算不可同时生成多份无界正文。
5. **调度**。沿用 `LiveLauncher` 的后台 runtime、`HostRequest` 与 watch 最新快照。输入每次只更新当前值，旧查询立即失效。每类重操作限当前在途与最新待处理，保留现有取消与版本保护。仅变化区域 notify，禁用常驻动画、忙轮询和每帧整窗模糊。主线程仅做焦点、可见布局与渲染。无操作、无后台任务的隐藏态不得持续请求帧。

### 8.3 先建基线，再决定是否达标

按 [PERF-001 至 PERF-004](test-acceptance-macos.md) 做 A/B。A 为实施前冻结的同一工作树产物，B 为改后版本，另测严格版与兼容版。两端每组保持 release、签名方式、语言、字号、显示器刷新率、缩放、主题、插件清单和合成数据相同。记录二进制 SHA-256、HEAD、未提交差异摘要、系统构建、CPU/GPU、屏幕与电源状态。不要拿不同机型或 Debug 比较。保留独立 `ANYWHERE_DATA_DIR`、`ANYWHERE_PLUGIN_DIR`，不能采集日常剪贴板或重置正式配置。

建议新增 `scripts/desktop-acceptance/` 下独立采样入口，输出 `build/ui-v3-measure/<platform>/<variant>/<run>/`。字段至少有 run、variant、scenario、iteration、monotonic_ns、window_kind、session_epoch、query_seq、event、cpu_time、footprint/private_bytes、working_set、image_bytes、loaded_pages、live_editors、webview_count、timeout。计时点只写序号与状态，不写搜索词、正文、文件名或浏览记录。失败与超时单列，不得从样本中静默剔除。

- 唤起从 `G/app/events.rs` 收到热键至首个含目标页面的已呈现帧，同时记录编辑器可接受首个字符的时刻。冷启动从新进程开始计，预热唤起与隐藏超过 15 秒分开测。至少各 30 次，报告 p50/p95/max 与失败数。GPUI 的下一帧回调仅为提交近似值，需用系统帧跟踪或带时间标识的录屏核实呈现，不能把请求返回、布局完成标为用户已看见。
- 快速连续输入 100 次，同时切 Scope、类型并取消大目录搜索。记录输入事件、文字回显、查询发布、对应结果帧四个时刻，过滤过期代次。滚动 10,000 行 30 秒，统计 p95、p99、长帧、丢帧及主线程热点。分别测试冷/热图标缓存、输入法、无障碍和高对比。
- 进程启动稳定 30 秒、首页、打开工具、隐藏 5 秒、隐藏 20 秒、空闲 60 秒分别采样。每秒一次，CPU 按进程 CPU 时间增量除墙钟时间，单核满载为 100%。macOS 用 Instruments 与 `vmmap -summary` 记录 physical footprint，RSS 另列。Windows 用 [PROCESS_MEMORY_COUNTERS_EX](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex) 的 PrivateUsage 和 WorkingSetSize，PowerShell 可辅助读取 `Get-Process -Id $appPid | Select-Object CPU,PrivateMemorySize64,WorkingSet64,Handles`。GPU 资源单列。捕获归属本实例的 helper 与 Web 子进程，避免重复计算共享页，不要相加 RSS 当私有内存。
- Quick Look、设置、工作台、剪贴板大图、任务与编辑器分别做 100 次开关，兼容版单列网页工具。轮次含取消、隐藏超期和新会话，记录第 10、50、100 轮冷却后值。若有增长，用分配栈、GPU 纹理、后台任务数、对象和句柄计数区分缓存平台期与泄漏。

**首轮工程门槛，属于建议值，尚未实测达标**。先保存 A 的测量，再以同条件复测 B。两个平台分别判定。基线超出目标时也需报告、定位、优化并复测，不把门槛自动改到刚好通过。

| 项目 | 首轮目标与处理 |
| --- | --- |
| 功能硬门槛 | 15 个场景 WebView 创建 0，丢首字、重复执行、误目标、丢草稿、越权、崩溃均为 0。任一失败阻断对应工单 |
| 热唤起、输入 | 暖唤起可输入 p95 ≤ 80 ms，普通字符到回显 p95 ≤ 33 ms。冷启动与搜索结果单列，同机 p95 退化超过 10% 必须定位。磁盘与外部工具等待单独报告 |
| 滚动 | 以实际刷新率计，p95 帧间隔不超过 1.25 个刷新周期，超过 50 ms 的长帧占比 < 1%。检查系统跟踪中的 GPU 和主线程 |
| 空闲 | 无任务、无记录监听的隐藏态 60 秒 CPU 均值 ≤ 0.5% 单核，无持续重绘。开启监听另测，不以关闭功能换通过 |
| 内存 | 先以隐藏稳定 ≤ 100 MiB、首页 ≤ 140 MiB 为探索预算，使用各平台上述主指标。若原版更低，B 稳定值最多增加 5 MiB，峰值退化 > 10% 查分配栈。重工具各设独立基线 |
| 回收 | 第 100 轮对第 10 轮冷却后增量 ≤ 5 MiB，且末段资源数无持续上升。句柄、编辑器、图像、查询、文档和任务按生命周期回到预期。任何单调增长须解释并复测 |

## 9 工单

按编号推进。每行是一份可交付的变更，复杂项按子步骤单独提交评审。每次先写失败用例，再实现，通过本行验收后继续。不要求等人工回复才做独立工单。跨平台桌面不可用时标记待验，不能宣布该平台已完成。此表中的检查项尚未执行。

| 编号 | 依赖 | 处理顺序与主要范围 | 必须留下的证据 |
| --- | --- | --- | --- |
| T00 | 无 | 记录工作树与锁文件，冻结原版 release，运行第 8 节基线。按[86 状态表](native-ui-v3/regression.md)列明现有行为与新增能力 | 两端依赖树、基线原始数据、主窗截图、缺设备清单 |
| T01 | T00 | 两端复用同一批浅深色、字号、长中英标题、空和禁用状态夹具。平台差异用输入能力、字体和安全区模拟。新增可观测的网页创建、焦点、页数与缓存计数 | 先证明旧 UI 夹具能驱动。记录旧键冲突及现有失败，不删除失败测试 |
| T02 | T01 | 第 3.1 节。先生成和测试桌面 token，再接主题、字体、无障碍颜色、第 3.4 节的共享材质角色与实色回退 | 浅深两份共享颜色快照，两端同输入解析值相等，高对比独立验证，旧插件投影无意外漂移 |
| T03 | T02 | 第 3.2 节。只改列表行、图标、焦点、菜单、底栏与复合控件，先接一个真实结果列表 | 对照共享参考图验证同一行选中、失焦、悬停、禁用、长文本与英文效果，确保两端使用同一组件且无整表构建 |
| T04 | T03 | 第 3.3–3.4 节。统一窗口度量，所有应用窗口共用 GPUI `Blurred`，删除产品自有原生材质实现，保留窗口行为 | 空态、精简、有结果、无结果、窄屏、跨屏的尺寸测试及真机拖动。附统一背景、切页无写入、实色回退与恢复测试和第 10.3 节材质证据 |
| T05 | T01 | 第 4.1 节。独立完成固定项纯模型、序列化与并发保存 | 旧配置、零项、满项、非法项、重排、重启、写失败、与设置同时保存均有用例 |
| T06 | T04、T05 | 第 4.2 节。接现有绑定候选与返回锚点，渲染首页和当前应用，先通文件与 JSON | 缺权限、歧义选择、旧回调、重复点击、关闭后回调、Usage 单次测试 |
| T07 | T06 | 第 5 节。先纯路由表，再接窗口拦截、GPUI action、菜单、编辑器和无障碍，补 F2/F3 和完整 Tab 链 | 第 10 节 K01–K05，录制与按键冲突实测，保留未迁移页面入口 |
| T08 | T07 | 先迁移文件页和预览，再接 JSON 双栏。改动集中 `V/file_search`、`V/preview.rs`、`V/plugin_workspace`，不加网页依赖 | 第一条端到端路径、工作台运行、两端首字与性能对照。框架阻塞按第 1 节处理 |
| T09 | T08 | 第 6.3 节。先替换剪贴板动作索引，再做历史、浮窗、检查器与显式文本交接 | 第二条端到端路径，确认 JSON 来源准确，撤销、替换、过期和无权限用例均通过 |
| T10 | T08 | 第 6.2 节。分别改历史和浏览器，每次只接一个来源模型 | 切源后旧回复丢弃、两种语言、Win 无实时标签、历史源失败可恢复 |
| T11 | T08 | 第 6.4 和 7.2 节。独立完成文本草稿、转换模式、片段列表，缺少的后端动作逐个实现 | 无示例包、安装后、禁用后、重装后三种工具的路由与菜单，关闭回收 |
| T12 | T07 | 第 6.5 节。分开迁移任务、设置、插件管理与状态菜单 | 任务输出跟随与停止、保存失败回滚、导入来源替换、卸载取消与菜单热键 |
| T13 | T11、T12 | 第 7.3 节。先隔离网页类型，再添加能力过滤，再切换默认打包，兼容版单测独立运行 | 两端依赖、链接与运行时三份证据，无网页版实际打开 15 场景，兼容版旧插件独立回归 |
| T14 | T08 起持续，T13 后复测 | 第 8 节。先查真实峰值归因，再处理图像、编辑器、列表模型与查询寿命，分开提交 | 同机 A/B、长稳、分配栈、回滚动一致性、热键与输入到呈现口径 |
| T15 | 全部 | 第 10 节全量测试，更新使用、开发、Windows 和插件边界文档，清除已替换的渲染分支 | 两端各 30 张实机图对照同一组 30 张基准，附键盘状态与 86 行对照报告、性能原始数据、遗留问题和回退说明 |

**回退单位**。按工单保存独立差异和测试，视觉回退限组件与令牌源，生成物重新生成。键盘与入口连同冲突测试、标签一起回退。旧版本忽略新增偏好字段时检查再次保存是否丢失排序，降级前保存测试配置副本。分页回退必须同时恢复执行索引和快照契约。无网页构建遇到阻塞不能现场退回嵌网页，保留上一可用构建并报告阻塞。禁止整树 reset、恢复已删除的旧文档或修改正式用户数据。

## 10 验收

### 10.1 键盘和边界用例

以下每条从独立夹具开始。测试应断言实际焦点、选中 ID、执行请求次数、返回页、滚动位置与未触发的副作用。测试键名按平台解释。每组测一次鼠标进入再全键盘完成。

| 编号 | 操作 | 通过条件 |
| --- | --- | --- |
| K01 | 唤起，等待及不等待延迟回焦各一次，Tab → 右 → Enter → Esc | 进入剪贴板并返回相同固定项。延迟回焦不能抢走常用焦点 |
| K02 | F2，Space 移除再固定，Shift+左右，Esc，重启，恢复默认，移除全部 | 顺序与焦点正确，空数组不自动补回，全部工具仍能打开 |
| K03 | F3 → 方向键 → Enter，返回。输入查询，Tab → 左右 → Shift+Tab，P+Enter，再从更多进入根导航 | 范围、来源、输入和返回锚点正确，浮窗与工作台不会触发启动器切换 |
| K04 | 从常用位置直接输入中文拼音、空格选字、Enter 确认，再输入英文、emoji、含空格查询。测试切换输入法中途 Esc | 一个字符只进入一次，候选选择期间无执行、无预览，中文提交后查询只更新正确版本 |
| K05 | 结果换序、快速 P+数字、P+K、Shift+F10、长按 Enter、打开确认后 Esc | 标签和执行 ID 相同，菜单不透传，危险操作未确认不执行，返回原项 |
| K06 | 启动器 → 文件搜索 → 输入与清空 → 选择 → Space 开关 → P+Y → Esc → Esc | 单次预览，收起后焦点和选择正确，退回文件工具位置。无外部预览组件有说明 |
| K07 | 隔离剪贴板中选 JSON → 操作 → 在工作台中打开 → F6 → JSONPath 输入 `.users[1].name` → Enter → P+Shift+C → Esc | 使用固定输入 `{"users":[{"name":"Ada"},{"name":"林"}]}`，固定前缀为 `$`，输出 `"林"`。只复制一次，回到同一历史记录。切换菜单时不得拿另一条记录 |
| K08 | 工作台输入 Tab、Shift+Tab、F6、Shift+F6、Ctrl+Tab、P+L，错误后修复，超限粘贴，计算中关闭并替换包 | 正文缩进与模式切换正确，错误有定位，超限无静默截断，旧结果不能恢复或复制 |
| K09 | 新建文本草稿、编辑、撤销、退出取消。转换含 emoji 和中文的文本，片段筛选无结果后恢复 | 未确认不丢正文，焦点可离开编辑器，无可执行空行，片段绝不启动进程 |
| K10 | 历史换源、浏览器换资料、浮窗复制并返回、任务上滚再切任务 | 旧来源不串页，焦点回正确应用，旧任务详情与停止按钮不串目标 |
| K11 | 设置录制与取消、热键冲突、授权目录取消、保存失败，导入取消、卸载确认后刷新换包 | 背景快捷键未执行，草稿保留，取消无副作用，旧审批或删除不能作用于新包 |
| K12 | 10 次快速开关再做 100 次寿命测试，包含隐藏 5 秒与超过 15 秒、独立窗并行 | 恢复期内仅恢复允许的数据，过期重新激活，无执行资格残留、无持续资源增长 |

### 10.2 自动检查

在仓库根目录执行。最小循环先运行受影响测试，新增模块记得在父模块注册。确认测试报告确实有匹配用例，不能以零条通过。已有测试可从以下命令开始。

```sh
cargo test --locked -p anywhere-gpui shortcut_resolution_requires_choice_shows_confirmation_without_executing
cargo test --locked -p anywhere-gpui f6_cycles_focus_regions_and_escape_returns_to_editor
cargo test --locked -p anywhere-gpui ime_composition_keeps_workspace_shortcuts_out_of_the_way
cargo test --locked -p anywhere-gpui web_list_model_ignores_stale_revisions_and_tracks_selection
cargo test --locked -p anywhere-gpui launcher_quick_index_shortcut_selects_and_activates_row
```

`V/tests/mod.rs` 里 `tab_cycles_only_visible_scopes_from_the_focused_editor` 与 `tool_pages_consume_unmodified_tab_navigation` 描述旧语义。替换为聚焦组、方向切换、正反遍历和修饰键放行的精确断言。保留旧功能的替代入口测试。新增 `V/tests/home_tools.rs`、`keyboard_v3.rs`、`native_surface_lifecycle.rs` 等时，沿用 `V/tests/interaction_matrix.rs`、`async_regressions.rs`、`lifecycle_regressions.rs` 与 `V/plugin_workspace/tests/mod.rs` 的夹具。测试标识使用语义 ID，避免依赖像素坐标。

只运行与变更对应的生成器，检查生成差异，随后运行检查。修改内置原生包才同步内置归档，不能手改产物。

```sh
python3 scripts/generate-design-tokens.py
python3 scripts/generate-gpui-localizations.py
python3 scripts/generate-file-types.py
cargo run -p anywhere-core --example generate_feature_catalog --locked
python3 scripts/generate-docs.py
python3 scripts/build-web-examples.py --sync-builtin
```

完整合入检查按[开发文档](development.md)准备依赖。macOS 上执行脚本，Windows 原生环境另外编译和实测。保留第 7 节的双构建检查。

```sh
python3 scripts/generate-design-tokens.py --check
python3 scripts/generate-gpui-localizations.py --check
python3 scripts/check-localizations.py
python3 scripts/generate-file-types.py --check
python3 scripts/generate-docs.py --check
python3 scripts/check-docs.py
python3 scripts/check-architecture.py
python3 scripts/check-code-style.py
cargo test --locked -p anywhere-core
scripts/check-native-examples.sh
scripts/check-gpui.sh
scripts/check.sh
git diff --check
```

```powershell
cargo test --locked -p anywhere-gpui --target x86_64-pc-windows-msvc
cargo build --locked --release -p anywhere-gpui --target x86_64-pc-windows-msvc
```

### 10.3 桌面验收与证据

#### T04 材质验收

两端分别记录系统版本、主题、透明度、窗口角色、请求的 GPUI 枚举、实机观察和截图。自动测试只能证明策略和调用顺序。缺少对应桌面时标记待验。

1. 在浅色、深色与高反差背景前打开启动器，展开、输入、打开动作菜单、关闭。确认背景连续，无双层模糊、重复边框、黑角、漏底或字迹被背景淹没。菜单开关、列表滚动和连续输入不触发额外背景设置。
2. 启动器 → 设置 → 返回 → 工作台 → 隐藏再唤起，另开剪贴板悬浮窗和任务窗。两端所有应用窗口在普通模式下均为 `Blurred`。记录后台设置调用次数，偏好不变时切页和返回的新增调用必须为零。检查独立窗互不影响，主题切换、跨屏缩放、拖动和最大化无闪烁，中文首字、焦点与 Esc 返回正常。
3. 窗口打开时切换减少透明度或关闭透明效果、高对比，再恢复。实色模式不能透出桌面，正文、焦点、选中态与禁用态仍可辨。解除全部限制后所有应用窗口恢复 `Blurred`。若系统降级，记录原因和实图，不把实色截图当成材质成功。
4. 在仓库根目录运行下列检查，逐项核对命中位置。产品代码应无自有材质安装、清理、刷新或其他背景枚举分支。范围限定为 Anywhere 的 GPUI 代码，保留框架内部系统调用和无关窗口行为。

```sh
rg -n 'NSVisualEffectView|NSGlassEffectView|DWMWA_SYSTEMBACKDROP_TYPE|DWMSBT_|install_window_material|apply_material|desired_backdrop' crates/anywhere-gpui/src
rg -n 'WindowBackgroundAppearance|window_background:|set_background_appearance' crates/anywhere-gpui/src
```

5. 按第 8.3 节分别记录效果开启和实色下的唤起、输入、滚动、隐藏空闲及反复开关开销。检查无持续重绘、无逐次增加的材质视图、纹理或窗口句柄。

#### 完整场景验收

- 在专用 macOS 交互桌面使用 `python3 scripts/desktop-acceptance/run.py list` 查看已有项。现有 `python3 scripts/desktop-acceptance/run.py run --all --build` 会构建隔离候选并操作桌面，先核对夹具、自动化权限和测试包要求。拆分网页宿主后，同步调整脚本按构建能力分组，兼容构建继续跑旧网页场景，严格构建新增拒绝网页与原生草稿场景。保留原有验证，不可忽略错误。使用已打包 App 时按 `docs/development.md` 固定可执行文件 SHA-256。不要覆盖或重启用户日常实例。
- 现有自动化会切换到 ABC，不能证明中文 IME。另用 macOS 系统拼音、Windows 微软拼音手工走 K01–K12，验证首字、候选窗位置、焦点、辅助功能朗读与动作。使用 VoiceOver 和 Narrator 读出工具名称、选中状态、排序结果、错误和禁用原因。验证减少透明度、高对比、系统深浅切换、原生文件面板、系统托盘、登录项、Quick Look 及缺权限降级。
- 第 2 节的 30 张图是唯一视觉基准。实施后，两端各采集 15 个场景的浅色和深色实机图，共 60 张验收证据，按 `<scene>-<mac|win>-<light|dark>.png` 放在独立验收目录。两端同场景同主题均对照表中同一张图。例如两份浅色启动器实机图都对照 `home-mac-light.png`。禁止以实机图覆盖参考图。
- 在相同逻辑内容尺寸、字号、语言、数据及功能集合下，先验证两端共用颜色、间距、行高、字号、圆角与图标映射的解析值完全相同。关闭透明效果，再核对搜索顶线、图标槽、列表行、检查器分界和底栏，对齐误差建议 ≤ 2 逻辑单位。另对照第 3 节核验无边框搜索、整行蓝色选中、滑块式分段、键盘焦点与扁平图标。若某端出现独立视觉分支，修共享组件或平台输入，禁止再加一套主题补差。
- 系统字体字形与抗锯齿、标题栏按钮和安全区、系统材质、快捷键标签、菜单与真实能力差异单独记录。恢复系统效果后检查可读性、点击区域与焦点，另测英文、长路径、窄屏、字号上调、禁用、加载、空结果和错误。
- 结果分开报告静态检查、自动化、原生桌面和性能。未测 Windows 不得写“双端通过”。没有网页创建的计数、真实输入端到端与长期驻留报告前，不得宣称“零网页依赖、性能达标”。

## 11 交接

将以下任务文本直接交给实现模型。文档中的 T00–T15 是执行顺序，静态设计图、原始探针、回归表均在同目录下的 `native-ui-v3/`。

> 在 Anywhere 当前工作树实现第三版原生 UI。先读 AGENTS.md、docs/README.md、docs/architecture.md、docs/code-style.md、docs/native-ui-v3-implementation-plan.md。按第 9 节从第一张缺少证据的工单开始，每个场景先打开第 2 节的共享浅色和深色两张 PNG，按第 3 节统一参数施工，按第 10 节分别验证两个系统。macOS 和 Windows 只实现一套 UI，不分叉主题、布局、图标或页面。旧 Windows 原型只作历史参考。仅在平台桥处理真实系统差异。保持 Rust + gpui-kit，15 个页面不使用网页技术。按第 3.4 节让两端所有应用窗口统一使用 GPUI 内置 `Blurred`，仅在无障碍或不可用时回退 `Opaque`。删除 Anywhere 自有原生材质代码，不按页面切换材质，不自研模糊管线。沿现有 Core、宿主和授权路径工作。保留用户未提交改动、正式实例、插件数据和所有现有功能。优先把 T00–T08 的启动器与文件预览做到可实测，再完成剪贴板到 JSON 和其余工单。每次只改当前工单需要的文件，先记录旧行为并写测试，再改代码，按源配置生成资源。遇到 API 名变化用 rg 重定位，不能编造接口、模拟执行或降级成静态图。每完成一项，记录改动文件、命令、实际结果、截图、性能变化、未验项和下一项，继续可独立开展的工作。只有证据齐全才标记通过。

建议实施时新建 `docs/native-ui-v3-progress.md`，每次追加一行并指向证据。当前计划不代填任何实施结果。

| 工单 | 基线与变更范围 | 测试命令与结果 | Mac / Win 实机 | 内存与延迟 | 证据位置 | 阻塞与下一步 |
| --- | --- | --- | --- | --- | --- | --- |
| T00 | 待冻结 | 待测 | 待测 / 待测 | 仅有第 8 节微基准 | 待附 | 先建立整机基线 |
