# GPUI UI 设计与原生材质

当前 GPUI 产品视觉契约。页面行为见 [Launcher 交互](launcher-interaction.md)，
源码入口是 `crates/anywhere-gpui/src/`。最后整理于 2026-12-02。

原版 Liquid Glass、文字度量、插件透明画布及逐页布局的目标与实施状态见
[界面对齐方案](archive/gpui-ui-alignment-plan.md#2-界面目标与基线)。当前代码已经接入
原生材质 host；物理效果仍按验收矩阵记录。

## 信息层级

按页面任务决定可见性。主要任务常驻；低频动作使用带文字的菜单或行内入口；
错误、权限和未保存草稿不能被折叠或紧凑布局掩盖。

| 页面 | 默认突出 | 按需打开 |
| --- | --- | --- |
| Launcher | 输入、Scope、候选、执行 | `⌘K` 对象动作、模式选择、菜单浏览 |
| 文件搜索 | 查询、类型过滤、稳定列表 | Quick Look、对象动作、错误详情 |
| Clipboard History | 查询、内容列表、复制 | Quick Look、`⌘K` 操作 |
| Clipboard Shelf | 搜索、快速复制、行反馈 | 预览、删除、刷新 |
| 应用历史 | 来源查询、选择和打开 | 对象动作、刷新；来源配置在 Settings |
| Settings | 分类、开关、目录、保存和错误 | 来源路径、隐藏应用、能力说明 |
| 浏览器 | 查询、标签页 / 书签 / 历史记录、打开 | 浏览器名称菜单切换浏览器或个人资料、刷新，对象操作可复制链接 |
| 插件原生列表 | 查询、结果、插件提供的主动作 | 多个动作时展开页头操作 |
| Running Tasks | 状态、输出、停止和复制 | 对象操作、键盘帮助，向上滚动后可跳回最新输出 |
| Web 工具 | 工具内容、权限状态和返回 | 重载、打开独立副本，第三方包在管理页的更多操作中回滚或移除 |

单一 Current App 使用搜索框上方的应用标签说明范围，不显示只有一个选项的
Scope 标签栏。首页保留 Rust 顺序并限制可见条数；菜单浏览入口必须在首屏可达。
文件搜索、剪贴板历史、应用历史与 Web 工具共用页头返回按钮、内容区和随主题变化的操作浮层样式。
应用历史在页头直接刷新。剪贴板历史无选中项时在页头直接刷新，有选中项时由操作菜单提供刷新和对象操作。
JSON 工作区用带文字的“JSON 操作”按钮区分文档操作与宿主页头的工具选项。
查询工具栏使用透明的模式下拉、带底线的公式输入和实色主按钮。语法错误在工具栏下方显示为
一条带行列位置的提示。模式选择、公式和错误提示沿用共享控件样式，窗口背景由平台提供材质。
Web 工具页头显示工具名称。应用历史的对象菜单保留对象标题，长列表只在操作行区域
滚动，方向键会把选中行滚入视野。菜单项左对齐，菜单占用的高度随可用窗口调整。

### 二级菜单桌面验收

macOS 和 Windows 均待实机验证。使用隔离数据，在默认宽度和窄窗各做一遍。先用鼠标从可见入口找到操作，再用键盘选择、执行并按 Esc 返回，核对选中对象和焦点。

- 在剪贴板历史依次筛选图片、文件、全部。选中一条后用页头「…」预览，取消删除，再清空查询。用空列表检查刷新入口。到设置的「管理存储」取消一次清空，核对原条目仍在。
- 在应用历史切换来源、打开对象、刷新。到设置展开来源模式，从自定义路径切回自动，并展开「自定义适配」定位适配目录。更换来源后，操作应作用于新来源。
- 在浏览器的书签与历史记录页打开浏览器名称菜单。在有多个个人资料的夹具上选择末项，再选全部并切换浏览器。结果范围与菜单勾选应一致，查询截断时应有提示。
- 在任务详情向上滚动输出，再点「最新」。从「工具选项」打开键盘帮助，运行中的测试任务可以从详情停止。
- 在快捷键设置中修改一个默认快捷键，确认该行出现重置入口，重置后入口收起。停用上下文来源后，该行只保留说明和开关。
- 在设置中切换三个主题。打开有多个动作的插件列表，从选中行运行主动作，从页头运行其他动作。用 Web 工具菜单打开独立副本并关闭，在插件管理中切换选中行，核对启停操作跟随选中包，在第三方插件上取消卸载。核对内置包无卸载入口、无历史版本的包无回滚入口。

## Tokens 与组件

[设计参数](../resources/design-tokens.json) 是颜色、字号、间距、圆角、页头高度
和控件尺寸的唯一来源。Rust 投影由
`python3 scripts/generate-design-tokens.py` 生成到
`crates/anywhere-gpui/src/ui/design_tokens.rs`。

- 页面使用 GPUI 普通组件和 `ui/theme.rs`，不另建平行 UI framework。
- Launcher 输入区、Scope 行和结果行共享相同焦点边框、行高和文字层级。
- 共享结果行使用中性半透明选中底与随主题配对的字色。左侧 2 × 16 px 标记表示选择，实际焦点控件另有轮廓。普通行悬停使用中性底，常规密度标题使用 `Medium` 字重与 `Bold` 查询匹配关键词形成清晰字重区分。Launcher 结果图标以轮廓表达类型，真实应用图标置于 32 px 槽内。
- Launcher、文件搜索、剪贴板历史、Shelf 与应用历史的列表标题支持查询关键词高亮（`StyledText::with_highlights`，按 UTF-8 边界安全切分）；文件路径副标题按中段省略（保留首段与末两级路径），悬停 tooltip 保留完整绝对路径。
- 剪贴板历史在选中行显示复制，页头「…」提供所选项的操作。应用历史的对象操作在行尾，页头的刷新图标直接执行刷新。剪贴板、应用历史、浏览器与插件列表把原页脚空间用于结果；浏览器结果截断时单独提示。Launcher 以紧凑搜索头和结果列表组织窗口。
- 剪贴板历史在页头提供单个类型菜单（全部 / 文本 / 图片 / 文件）、选中项右侧实时预览检查器（含十六进制 / RGB 颜色色块预览、字节数、相对时间与快捷操作）以及非阻塞底部居中 HUD Toast（1.6 秒自动消失，不引发窗口尺寸重排）。
- 文件搜索扫描中与 Running Tasks 活跃任务状态（Running / Stopping）使用动态 `Spinner` 替代静态图标；Running Tasks 未选中行保留语义状态色，选中行使用适配实色选中底的前景对比色（`resultInk` / `resultDetailInk`）保证对比度，并在侧栏与详情头展示已运行/总耗时，Output / Diagnostics 标签具备 hover 与 active 按压态。文件搜索在滚动接近底部时自动续页，不再常驻冗余的静态“加载更多”按钮，仅在翻页在途时展示内联加载指示。初次搜索的加载提示在收到扫描进度后由结果区上方的状态行接替。有匹配项后显示已找到的数量，结束后显示最终数量。
- Settings 所有模态对话框（剪贴板确认、未保存关闭提示、Action 快捷键选择器）使用随明暗主题自适应的 100% 不透明 `actionMenuSurface` 与主题前景色，避免浅色模式下黑字叠黑底；侧栏七个分类使用统一的 `theme::secondary()` 单色线性图标与左侧选中指示条；外观下拉菜单显示当前主题，可选跟随系统、浅色或深色。主题、语言、开机自启、采集和文件搜索选项即时保存。搜索目录、排除目录名和隐藏应用展示可逐项移除的标签，批量文本编辑按需展开。路径与快捷键草稿在设置栏保存或放弃，侧栏标记未保存分类。
- Launcher 搜索头左侧使用 32 px 图标槽 + 12 px 间距，使候选标题与搜索输入文字左对齐、图标框与搜索图标左对齐。结果区上下留白对称。空间不足时先将行内「搜索文件」按钮折叠为紧凑图标，低于 `520 px` 或文本余量不足时再折行。空白全局主页右侧显示搜索模式。按 `Esc` 或点击窗外使窗口失焦即可收起。输入查询后使用搜索框的清空按钮，浏览菜单时使用返回按钮。
  副标题为空、与标题重复或与来源标签重复时不显示，Core 也不为空 Context 详情拼接
  悬空的 `·`。
- 普通搜索不显示结果条数。有对象动作时行内显示 `… ⌘K`；无对象动作时保留
  Enter 提示。
- 文件页在类型过滤下方突出结果数。扫描中、完成、部分结果分别配搜索、对勾或警示图标，扫描期间已有的问题数同步显示，重试与状态文字并排。指定类型搜索完成且无匹配、无错误时，可点“搜索所有文件类型”保留关键词并返回输入框。再次点击当前类型保留浏览位置与预览。
- Launcher、应用历史、剪贴板历史与 Shelf 使用同一套行内主操作按钮，文字和细边界标出打开或复制。Shelf 的「复制」支持直接点击，应用历史中可悬停查看完整标题和路径。
- 共享结果行向辅助技术提供标题和副标题。不可用候选保留原因和禁用指针，点击后维持当前选择、菜单层级及提示。
- Settings 使用紧凑侧栏和统一行背景；标题、状态、描述和控件保持稳定对齐。
- Clipboard capture 属于 Clipboard 页，并以 “When opening Launcher” 分区说明
  15 秒自动填入；隐藏应用属于 Search 页。Context 只列 Finder selection、Selected
  text 和 Browser current page，Features 使用顶部能力说明与 “Built In” 分组。
- Settings 的未保存关闭确认框使用 100% 不透明且随明暗外观切换的 `actionMenuSurface`，外层使用
  `modalScrim` 遮挡底页；底层设置文字不得透过对话框。工具栏 dirty 状态按自然
  宽度显示，不能用固定 120 px 硬截断。确认框打开后，遮罩负责阻断底层指针命中；
  Tab / Shift+Tab 只在确认按钮间循环，普通字符和组合键不能到达底页，Esc 只取消
  当前模态，关闭后恢复打开前的焦点。
- 模式选择器的两条记录各 44 px，标题和说明显式设置行高；搜索头和选择器
  均不可被 Flex 压缩。紧凑窗口打开选择器必须实际 resize 后再显示完整内容。
- Scope 内容不足一屏时整组水平居中；内容溢出时从可访问的左侧起点排列，溢出
  宽度进入横向滚动范围，选中项必须能滚入视口。不能通过给溢出滚动内容直接
  `justify_center` 把首项放到负坐标。
- Launcher Notice 使用共享的 44–96 px 有界高度；内容超过上限时在 Notice 内部
  纵向滚动。搜索头、Notice 和结果区按文档流依次布局，不得互相覆盖；文案变化
  后的窗口高度仍由同一可见状态收敛入口更新。
- 动态 resize 从当前事件回调延后执行，避免重借当前窗口而失败；执行时读取
  最新页面，防止过期的 Launcher resize 覆盖刚打开的 Settings。
- 输入、清空查询和结果数量变化引起的窗口伸缩直接切换，不播放原生 resize 或
  图层隐式动画。macOS 在同一无动画事务内更新窗口位置、尺寸与材质布局，并在
  提交前重绘可见内容，避免缩放旧的 Metal 图像造成撕裂；顶部锚点保持不变。
- 窗口外框、高光边和阴影由系统材质提供。GPUI 使用统一的内容圆角，页面高度不能因
  原生边框被挤压或裁切。
- 「设置 → 通用 → 阅读字号」提供系统、至少 125% 和至少 150%。Windows 读取独立系统文字倍率。共享列表用文字倍率重算行高，标题与副标题显式截断。结果选中区保留主动作宽度。
- 工具页右侧菜单使用不透明表面、228 px 首选宽度和滚动上限。原生列表页通过透明区域拦截菜单外点击，关闭时恢复编辑器焦点。Launcher 与文件搜索在目标行附近有足够空间时锚定操作面板，窄窗或高度不足时下钻。面板有独立查询和滚动。
- Settings、Tasks、Clipboard Shelf 和独立工具窗口的窗口按钮通过统一平台抽象按系统习惯呈现：macOS 保留左上角原生交通灯，Windows 在右上角绘制最小化 / 最大化（还原）/ 关闭按钮。
  工具页头位于 28 px 窗口控制区下方。多操作区和脏草稿操作区在窄宽度下换行，
  不覆盖标题或相邻操作。
- Running Tasks 输出区跟随当前可见流；用户向上滚动后暂停自动跟随，直到选择
  Latest。空任务只在内容区提示。有可复制的输出时显示复制。
- Clipboard History 使用 Launcher 宽度（648 px）并在宽度 ≥ 600 px 时展示 40% 检查器，低于 600 px 隐藏内联检查器并通过行动作菜单中的 `Details` 弹出缩放详情框；Clipboard Shelf 使用独立
  480×520 浮动窗口，最小 360×360，定位在鼠标所在屏幕右下角，不内嵌完整正文。Shelf 每行仅保留 `More` 与 `Copy` 两个尾部动作按钮（不堆叠行号快捷键胶囊或在按钮内重复显示 `⌘K`），删除确认框使用焦点陷阱（`Tab` / 左右方向 / `Space` / `Enter` / `Esc`）并在关闭后恢复触发前焦点。
  Shelf 页头从 28 px 窗口控制区后开始，搜索框上方显示窗口名称和异常录制状态。
  操作列表通过页头左箭头回到条目列表，窗口通过标题栏关闭。键盘 Esc 依次处理预览、局部操作、
  删除确认和查询，最后关闭窗口。
- 未知 NativeTool 明确显示错误，
  不尝试解释任意 UI DSL；输入正文在固定页头下使用有界滚动区域，长路径和无空格
  标识必须换行且最后一行可到达。
- 会删除剪贴板数据的 Clear 和缩短保留期限必须先显示不可恢复范围；取消不改写
  运行时，提交期间阻止重复触发。暂停提供恢复 / 5 / 15 / 60 分钟，期限提供容量
  上限 / 1 / 7 / 30 / 90 天，并显示当前真实状态。
- Reduce Motion 从 macOS 辅助功能设置读取并在运行中同步到 GPUI；该状态只关闭
  额外动效，不覆盖用户的系统选择。所有页面和辅助窗口在原生 resize 时按当前
  屏幕可用区域约束宽高，内容在窄宽度下滚动或换行。

不因一次页面需求建立通用表单 schema、页面配置系统或一层包装组件。出现重复
布局且语义相同，再提取。颜色和尺寸不散落为一次性字面量。

## 样式责任边界

页面以组合方式使用统一呈现层，不再重复维护同一语义的字号、行高与选中态：

| 层 | 责任 | 入口 |
| --- | --- | --- |
| 参数 | 颜色、尺寸、字体的唯一源与生成投影 | `resources/design-tokens.json` |
| 语义样式 | `body_text`、`caption_text`、`label_text`、`result_surface` | `crates/anywhere-gpui/src/ui/styles.rs` |
| 公共组件 | Keycap、Notice、EmptyState、SectionHeading、StatusBadge | `crates/anywhere-gpui/src/launcher/components/mod.rs` |
| 页面容器 | 统一搜索头、返回、提示与内容区域 | `crates/anywhere-gpui/src/launcher/view/page_shell.rs` |
| 页面 | 数据、事件、业务状态和不同内容的布局组合 | `crates/anywhere-gpui/src/launcher/view/` |
| 原生背景 | 系统玻璃、辅助功能降级、窗口轮廓 | `crates/anywhere-gpui/src/platform/material.rs`、`platform/material/macos.rs` |

本轮合并 43 处重复文字 / 选中态定义及 6 处结果行圆角 / hover 逻辑。
样式在 render 时读取当前主题，不能缓存旧主题颜色。统一样式不增加窗口背景、
蒙层或玻璃描边。Tasks 元数据、Settings 表单及插件内容仍有各自布局；这些不是
同一种页面，不强行用 schema 解释它们。后续相同语义的控件继续进入公共组件，
不要在页面复制一份再调参数。

## 焦点与输入

- Launcher 初始焦点在查询编辑器。方向键移动选择；Enter 执行；`F6` / `Shift+F6` 在当前页编辑器（或 Settings 侧栏）与交互控件区之间循环焦点，焦点位于非编辑控件时按 Esc 先返回编辑器；根页 Esc 按 Content → Current App → Global → 隐藏返回，局部菜单、对象操作和预览先退出所属层。
- Launcher 是菜单栏后台应用：启动时不显示窗口、不抢焦点，也不进入 Dock。
  点击菜单栏搜索图标或全局热键后，无边框浮动窗口才获得焦点。
- 呼出期间保持 Accessory policy，通过程序化激活让浮动窗口成为 key；失去 key
  后隐藏。这样不会为了获得焦点临时暴露 Dock 项。样式变化后重新恢复 GPUI
  first responder，再在主循环下一拍聚焦当前编辑器。
- Launcher、其文件搜索和内容页失焦后隐藏。Settings 与 Running Tasks 使用普通
  窗口层级和默认 Space 行为，失焦后保持打开但可以被其他应用覆盖。Clipboard
  Shelf 只保持置顶，失焦不隐藏，必须使用明确的关闭入口。Quick Look 显示期间
  不把系统预览面板误判为外部失焦。
- 输入法组字优先；内容页编辑器聚焦且无修饰键时，Launcher 在字符输入前接管
  `↑` / `↓`、`Enter` / `Return`，而 `Shift+Enter` 和其他修饰组合保留编辑语义。
  其余 `prefer_character_input` 字符、Esc、方向键和 Space 先交给输入法。
- 查询中的空间是文字；只有列表已选中且不在输入法组合态时，Space 才切换
  系统预览。
- Quick Look 关闭后，焦点回到发起预览的当前页面编辑器。
- 设置分类切换、未保存草稿和工具返回都恢复对应页面的原编辑器，而非首页。
- WebView 获得焦点后，WebKit 先将按键送到当前控件。网页浮层消费 Esc 后留在文档，
  未消费的 Esc 通过当前文档句柄发给宿主，沿相同的返回路径处理。输入法组词继续由
  WebKit 处理。

## 材质与可读性

macOS 的搜索、文件、设置、任务、剪贴板与 Web 工具窗口共用单层
`NSVisualEffectView`，由 AppKit 对后方窗口执行模糊合成。macOS 26 起浅色使用
`Popover`，深色使用 `Menu`。较早版本使用 `Menu`。开启 Reduce Transparency
或 Increase Contrast 后，统一使用系统 `windowBackgroundColor`。
GPUI Kit Root、页面根层和页头露出同一窗口材质。

搜索输入与占位文字使用中等字重。GPUI 的 Metal 画布
在 AppKit 材质上呈现。次级文字和必要控件边界还按深色材质在亮背景上的合成参考值、
浅色材质在暗背景上的合成参考值调整。对比计算也计入会压低普通文字对比度的交互底色。
危险按钮保留语义字色，悬停与按下共用中性交互底色。参考值只用于计算前景和边界。
当前应用模式在右侧切换按钮显示，左侧显示已解析的应用名。
切换半透明材质时原位更新 AppKit 视图。切换实底时复用原 GPUI 内容视图，保留当前 AppKit responder。
[Spotlight 界面](https://support.apple.com/en-tm/guide/mac-help/mchlp1008/mac) ·
[AppKit 材质](https://developer.apple.com/documentation/appkit/nsvisualeffectview) ·
[AppKit 窗口颜色](https://developer.apple.com/documentation/appkit/nscolor/windowbackgroundcolor)

在 macOS 27.2.1 上用独立 AppKit 无边框和标准标题栏窗口比较了 73、232、530 pt 三种高度，
以及纯白、纯黑、明暗交界、密集文字和高饱和色背景。浅色 `Popover` 的黑白底中位亮度差约 88 个 sRGB 级，
`Menu` 约为 56–57 级。在该矩阵中，浅色 `Popover` 的纯黑字与最暗采样点约为
6.27∶1，深色 `Menu` 换位复测后，纯白字与最亮采样点最低约为 5.39∶1。深色 `Popover` 降至
3.99∶1，深色 Regular 和 Clear 约为 2.04∶1 和 1.56∶1。
亮度差用于比较背景变化的保留程度。夹具数字描述材质底图和指定字色，产品文字、工具窗口和
WebView 的实际桌面对照按 UI-005 验收。

Windows 11 由 DWM 为 Launcher 和工具窗口提供同一种 Desktop Acrylic，同时负责窗口外框。
关闭透明效果、使用对比度主题、显式切换到与系统不同的明暗模式或 DWM 拒绝材质时，
使用对应的系统或兼容窗口色。对比度主题采用 `GetSysColor` 的窗口、正文和选中配对色。
[Windows 系统背景材质](https://learn.microsoft.com/en-us/windows/apps/develop/ui/system-backdrops) ·
[Windows 系统颜色](https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uisettings.getcolorvalue)

产品内的菜单、提示和确认框使用系统控件背景。编辑器、代码与输出区域共用低不透明度的文档表面，
深浅主题均为约 9% 不透明度，露出窗口材质。软件实底降级使用系统文档颜色。
普通页面、结果行、页头、说明和设置分组使用留白与分隔线组织内容。搜索结果、工具列表、
操作菜单和设置分类使用共享的行样式。选中项使用半透明中性色和 2 × 16 pt 的短标记，
文字保持与窗口外观匹配。焦点有可见边界，阻塞式确认用透明命中层拦截底层操作。
WebView 与 GPUI 共用这组语义角色。权限确认正文滚动时，取消和批准保持在窗口底部。

系统正文与次级文字解析成适合 GPUI 和 WebView 的不透明颜色。窗口、文档、弹层的已知实底上，
正文和次级文字以 4.5∶1 为下限，识别控件所需的边界以 3∶1 为下限。GPUI 的文字由 Metal 或
DirectWrite 路径呈现，实时玻璃后的桌面内容和渲染结果需要分别取样，验收覆盖纯白、纯黑与
明暗交界、系统深浅和辅助显示选项。
[文字对比](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) ·
[非文字对比](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html)

设置 → 通用 → 外观可选择跟随系统、浅色和深色。主题和辅助显示变化同时刷新产品窗口、工具窗口
和当前 Web 文档，通过当前 Rust 文档句柄更新样式，保留正文、选区和滚动位置。
GPUI 与 Web 工具使用同一套 Noto Sans SC 和 Fira Mono 字体，缺字由系统补齐。宿主从当前插件文档的本地协议提供内置字体，SDK Mock 使用接入包内的同源资源。
[Noto Sans SC 2.004](https://github.com/notofonts/noto-cjk/releases/tag/Sans2.004) ·
[Fira Mono](https://github.com/google/fonts/tree/4c89430f86c811a3522161890da7b63894e1117c/ofl/firamono)

Web 工具的默认控件和第三方框架适配由同一份 SDK 样式提供，随宿主外观和阅读字号刷新。
组件库的布局层使用透明表面，弹层使用宿主菜单色，选中项使用共享的中性底色、前景色和左侧标记。
支持范围和插件接入方式见 [SDK 统一样式](../plugins/plugin-sdk/README.md#统一样式)。

自动回归覆盖透明画布、可读前景和边界计算、Windows 材质选择、权限确认布局和 Web 主题。
实机素材、焦点和 IME 复验见 [macOS 桌面验收](test-acceptance-macos.md#623-ui布局材质本地化与可访问性)
与 [Windows 桌面验收](test-acceptance-windows.md)。

## Web 默认样式

`resources/web-controls.css` 和 `resources/web-bootstrap.js` 由 GPUI Web 文档
自动注入。普通 HTML 按钮、输入框、下拉框、标签、checkbox / radio、链接、
代码块和分隔线因此继承主题；插件不导入另一份基础 CSS。

公共规则使用低优先级选择器，允许插件局部覆盖布局。WebView 挂载后由宿主把
`--aw-web-canvas` 与承载窗口的表面同步。macOS 和采用 DWM 背景的窗口通过透明画布
露出宿主材质，Windows 兼容降级时用同一窗口色填充其子文档。下拉框使用 WebKit /
WebView2 控件的原生样式。宿主同时把
Primary / Secondary / Muted、状态色、Field、Card、交互表面、Tooltip 与圆角（`--aw-modal-radius`、`--aw-filter-radius`）等
`--aw-*` 变量及 `--aw-reading-scale` 从首帧起使用当前玻璃表面配色，并随主题与缩放更新。更新只作用于当前 Rust 文档句柄，不重载页面。CSS 控件层
不创建第二个模糊层。Web 与 GPUI 共享 fonts、colors、spacing 和 control metrics，
允许系统 WebKit 与 GPUI 文字栅格存在细微差异。

macOS `lb-wry 0.53.3` 依赖已显式启用 `transparent` feature，因此
`.with_transparent(true)` 会关闭 WKWebView 自身背景绘制，再由
`--aw-web-canvas` 与原生材质交接。普通 Web 控件与 `.aw-action-popover`、dialog、tooltip 的 `color-scheme` 均继承当前浅色或深色主题；主强调提交动作保留 `--aw-commit-surface` / `--aw-on-dark-*`。自动依赖与 CSS 检查不能替代
桌面、主题和 Reduce Transparency 的真实 WebView 验收；诊断与回归范围见
[Web 插件排查](archive/reviews/gpui-web-plugin-background-review-2026-11-16.md)。

## 窗口

| 窗口 | 行为 |
| --- | --- |
| Launcher | 648 px 宽，初始 72 px 高并随内容增长到 520 px；无边框、不可缩放、置顶并加入所有 Space；失焦隐藏，根页 Esc 按 Content → Current App → Global → 隐藏返回。文件搜索、Clipboard History、Application History 和 Web / Plugin 是本窗口内的页面 |
| Settings | 复用主原生窗口，648×508、普通窗口层级和默认 Space 行为、透明标题栏、保留关闭 / 最小化按钮；未保存草稿先显示保存 / 放弃提示，失焦不隐藏但可被其他应用覆盖；再次打开时从最小化恢复 |
| Clipboard Shelf | 480×520、最小 360×360、可缩放；首次定位到鼠标所在屏幕右下角，可拖动并在本次进程内保留位置；置顶并加入所有 Space，保留关闭 / 最小化 / 缩放按钮；失焦不隐藏，只有明确关闭或清空查询后的 Esc 才结束窗口；再次打开时从最小化恢复 |
| Quick Look | 系统 QLPreviewPanel，同一进程最多一个所有者 |
| 浏览器 | 查询、标签页 / 书签 / 历史记录、打开 | 浏览器名称菜单切换浏览器或个人资料、刷新，对象操作可复制链接 |
| 插件原生列表 | 查询、结果、插件提供的主动作 | 多个动作时展开页头操作 |
| Running Tasks | 按需 920×600 普通窗口，最小 760×420，默认 Space 行为；保留任务会话和滚动位置，可被其他应用覆盖；再次打开时从最小化恢复 |
| Web / Plugin | Launcher 内用页头左箭头返回并保留父查询与选择。工具选项提供重载和打开副本。独立窗口直接重载并使用标题栏关闭 |

主窗口启动时隐藏且不激活。产品以 `LSUIElement` / Accessory 身份运行，菜单栏
搜索图标提供 Current App、Universal Search、Settings、Running Tasks 和 Quit；两项搜索入口
同时显示当前配置的快捷键。关闭 Launcher 只隐藏，关闭 Settings 先走草稿决策。

Launcher 隐藏后，有查询或工具页面的状态保留 15 秒；空白首页再次唤醒重新采集
环境。Shelf 有自己的窗口寿命，主窗口隐藏不强制关闭 Shelf，但应用退出释放全部。

## 状态与提示

成功、信息、警告和错误使用不同语义颜色与图标，正文保持可读主色。错误显示
具体动作和可重试入口，不以单个 toast 替代持久状态。来源权限问题只禁用对应
来源，其他动作保持可用。

Web 工具栏和操作区允许换行；窄宽或矮高时内容滚动，不丢操作。输入焦点使用
明确边框。加载只显示当前查询状态，不把空结果误标为失败。

## 验收

自动化覆盖状态模型、路由和清理顺序。物理验收另行检查：

- 中文输入法组合、候选窗、Enter、Esc、方向键与 Space；
- 主窗口、状态栏、Shelf 和 Quick Look 的焦点往返；
- Reduce Transparency、浅 / 深主题、显示缩放和窗口边界；
- Quick Look、WebKit helper、登录项和 Accessibility 的系统行为；
- VoiceOver 页面顺序、名称、状态与操作。

当前证据与未验证项见 [GPUI 技术方案与验收](mvp-gpui.md#物理桌验矩阵)。
