# macOS 实机测试用例文档

本文用于在已解锁的 macOS 实机桌面上验证当前工作区的 Anywhere。用例基线为
0.15.1（构建号 5，架构 arm64），覆盖 GPUI 主窗、Clipboard Shelf、Running Tasks、
独立工具窗口、原生 API 1 插件、Web API 2 插件、浏览器工作台、18 个应用历史来源
以及安装包与持久化边界。Windows 不在本文实测范围内，仅在发行项记录跨平台缺口。

本文只定义测试方法和预期，执行结果统一写入对应的实机测试报告。全部分项初始为
**Pending**，实际执行后只能记为 Pass、Fail、Blocked 或 N/A；不得用旧截图、旧构建
或单元测试通过数替代本轮实机证据。

## 1. 执行规则与结果记录

### 1.1 状态与方法

| 字段 | 含义 |
| --- | --- |
| P0 | 启动阻断、错误目标执行、越权、数据破坏或敏感正文泄露 |
| P1 | 主链路、键盘/IME/焦点、持久化、错误恢复和主要边界 |
| P2 | 次要视觉、资源趋势、跨环境和低概率边界 |
| M | 在真实桌面上通过键鼠/触控板/AX 模拟用户操作 |
| H | 真实桌面操作，配合确定性夹具、延迟或故障注入验证边界 |
| A | 在本机对真实产物运行的自动化门禁、打包校验或隔离运行时检查 |
| Pass / Fail | 有本轮预期与实际对照及可复核证据；Fail 必须保留复现序列 |
| Blocked | 缺少设备、权限、已安装应用、网络或故障注入条件，不等同于 Pass |
| N/A | 明确不交付或不适用于本轮平台，必须写明原因 |

每条 M/H 用例的记录模板：

```text
Run ID / 执行人 / 时间与时区 / 输入来源：
用例 ID / 环境参数（语言、主题、显示器、缩放、权限）：
源码 HEAD / 未提交差异摘要 / App 绝对路径 / 主程序 SHA-256：
版本 / 构建号 / 签名 / macOS / 数据目录：
前置条件与实际操作：
Expected：
Actual：
Result：Pending / Pass / Fail / Blocked / N/A
证据：截图、日志、命令退出码、夹具清单或复现步骤
```

### 1.2 执行顺序

1. 核对源码差异、App 身份、版本、签名与主程序 SHA-256，备份原安装包。
2. 构建 release App、测试包与开发预览安装包；验证包元数据和自检。
3. 安装到 `/Applications`，使用隔离的 `ANYWHERE_DATA_DIR` 与
   `ANYWHERE_PLUGIN_DIR` 启动实机实例，避免改动个人数据。
4. 执行工程门禁与桌面自动化：`check-gpui.sh`、`check.sh`、测试包自检和
   `scripts/desktop-acceptance/run.py`。
5. 按模块顺序执行实机手工/混合用例：启动与唤醒、键盘与 IME、上下文、搜索、
   文件、预览、剪贴板、Shelf、设置、应用历史、浏览器、Git/开发任务、原生与 Web
   插件、UI、性能、竞态，最后复核退出与安装。
6. 在报告中逐条填写 165 条基础用例和 18 个应用历史来源、插件示例矩阵的结果。

### 1.3 环境矩阵

同一用例不要求机械执行完整笛卡尔积，但报告中必须覆盖以下环境因素：

| 维度 | 必测值 | 重点 |
| --- | --- | --- |
| 系统 / 架构 | 当前 macOS arm64；如声明 Intel 支持则补 x86_64 | 启动、签名、AX、Quick Look、WebKit、登录项 |
| 语言 | 跟随系统、简体中文、English；保存后重启 | 状态菜单、设置、对话框、工具标题；正文不翻译 |
| 输入 | ABC/US、真实中文拼音 IME、候选窗、取消、粘贴、长按 | Launcher、设置录制器、文件搜索、JSON 工作台 |
| 权限 | 未授权、允许、拒绝、运行中撤销、重新授权 | 辅助功能、屏幕录制、自动化、目录访问、输入监控 |
| 显示 | 当前单屏、不同缩放、小可用区域、全屏 Space；有硬件时补多屏 | 窗口定位、Shelf 右下角、工具窗口和菜单边界 |
| 外观 | 跟随系统、浅色、深色、Reduce Transparency、Increase Contrast | 原生窗口、材质、菜单、编辑器、错误状态 |
| 生命周期 | 冷启动、暖唤醒、失焦隐藏 <15 s / >15 s、休眠恢复、退出重启 | 输入保留、执行资格、任务和插件文档 |
| 数据 | 空、少量、跨页、损坏、只读、工具缺失 | 空态、部分结果、错误恢复、原数据保护 |
| 安装状态 | 首次安装、同 Bundle ID 覆盖升级、App 移位、旧数据升级 | 迁移、权限身份、签名、登录项和单实例 |

### 1.4 测试数据集

| 编号 | 内容 |
| --- | --- |
| F0 | 独立数据目录、独立插件目录、脱敏证据目录、剪贴板和输入法基线；结束后恢复 |
| F1 | 测试包 `fixtures.py` 生成的 Unicode、隐藏文件、长文件名、嵌套目录、160 个分页文件和本地 Git 仓库；另需照片/PDF/不支持格式各一个合成文件 |
| F2 | 合成文本、URL、中文、emoji、严格/转义 JSON、图片、HTML/RTF、多文件引用；不得使用个人剪贴板或密码 |
| F3 | 临时 Git 仓库：干净提交、未提交/已暂存差异、无提交、detached HEAD、origin 多 URL、无 remote、worktree |
| F4 | 最小 Cargo/Node 项目和可运行测试任务；如工具链可用再补 Maven/Gradle/Spring Boot；只操作临时目录 |
| F5 | 应用历史合成 XML/SQLite/JSON、目标目录/文件/workspace/remote URI 和损坏来源副本 |
| F6 | 当前构建的原生示例 `native-examples/*.awplugin` 与 Web 示例 `web-examples/*.awplugin` |
| F7 | 权限允许/拒绝/撤销、中文 IME、浅深外观、辅助显示选项、单/多屏、锁屏恢复、无网络 |

### 1.5 关键限额

| 对象 | 验收边界 |
| --- | --- |
| Launcher / Context | 隐藏保留 15 s；近期剪贴板 15 s；选区优先等待 500 ms；读取不续期 |
| 文件搜索 | 最多 8 个授权根目录、32 个排除名；隐藏文件默认排除；全局搜索最多补 5 条快批文件 |
| 剪贴板 | 1,000 条、128 MiB、单条 16 MiB、64 格式；保留期 1/7/30/90 天或容量淘汰 |
| 任务 | 最多 4 个运行会话、保留 32 个会话；stdout/stderr 各 128 KiB |
| 应用历史 | 8 MiB 输入、2 MiB 转换输出、4,096 条；来源总截止 5 s |
| 原生插件 | 打包文件 512 KiB；TextHandle 1 MiB；控制 JSON 64 KiB；QuickJS 堆 32 MiB、栈 256 KiB；解析 250 ms、工作台/命令 Release 750 ms |
| Web 包 | Manifest 128 KiB、归档 20 MiB、2,000 条目、解压 80 MiB、单资源 16 MiB；bridge frame 64 KiB、正文 1 MiB |
| JSON Workspace | 输入/输出各 1 MiB；深度 128；查询 50,000 值、10,000 匹配、路径 1,024 字符；高亮 64 Ki UTF-16 / 4,096 token 后降级 |
| 快捷键 | 最多 128 个动作绑定、每意图 16 条路由；当前应用与全局搜索键必须不同 |

## 2. 分模块实机用例

### 2.1 ENV：身份、启动、权限与隔离

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| ENV-001 | P0 / M | F0；退出旧实例，从 `/Applications/Anywhere.app` 以隔离环境启动，核对 PID、可执行路径、plist 与 SHA-256 | 运行的是本轮构建；无旧进程冒充、崩溃或重复实例 | Pending |
| ENV-002 | P0 / M | 冷启动后点击状态栏图标，观察窗口、Dock 和菜单栏 | 进入可交互 Ready 界面；无 Dock 图标泄漏；状态项五类入口可见 | Pending |
| ENV-003 | P0 / H | 依次用相对路径、含 `..`、`/`、不可创建路径设置 `ANYWHERE_DATA_DIR` 启动 | 明确失败且不回退写入个人数据目录 | Pending |
| ENV-004 | P1 / M | 已运行实例存在时再次从 Finder/open 打开同一 App | 复用或激活现有进程，不生成第二个后台实例和独立热键冲突 | Pending |
| ENV-005 | P1 / M | 授权、拒绝、撤销辅助功能/屏幕录制/自动化后重启并检查 Settings Context 与菜单 | 权限状态真实反映；撤销后旧凭证立即失效；非相关功能不受连带阻断 | Pending |
| ENV-006 | P0 / H | 在隔离目录中执行搜索、设置、插件导入并检查实际文件与默认个人数据目录 | SQLite/配置/插件仅写入 `ANYWHERE_DATA_DIR`；个人库未被修改 | Pending |
| ENV-007 | P0 / M | 正常退出 App 后检查进程、受管任务、helper、Quick Look/Web 表面与 SQLite `quick_check` | 进程全部退出，受管任务终止，数据库完整，无残留窗口或 helper | Pending |
| ENV-008 | P1 / M | 备份旧 App 后以同签名、同 Bundle ID 替换安装并启动，再检查设置与数据 | 升级不丢数据，版本/构建号更新，签名校验通过 | Pending |

### 2.2 LCH：Launcher、导航、Scope 与窗口保留

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| LCH-001 | P0 / M | 在 Finder/TextEdit 前台按 `⌃⌥Space`，不点击窗口直接键入字符和 Esc | 目标应用被正确冻结，窗口置前并获得键盘；输入、Esc 均生效 | Pending |
| LCH-002 | P1 / M | 在外部应用存在选区或新剪贴板时按 `⌥Space` 打开全局搜索 | 进入空白全局名称搜索，不把选区/剪贴板误填为查询 | Pending |
| LCH-003 | P1 / M | 状态栏菜单逐项检查当前应用、全局搜索、运行中的任务、设置、退出 | 五项齐全、名称与快捷键准确，各入口到达对应窗口或执行退出 | Pending |
| LCH-004 | P1 / M | 在不同查询下按 Tab / Shift+Tab 切换 Scope，再切回 | Scope 只过滤动作；Context 不改变；标签循环可达并滚入视口 | Pending |
| LCH-005 | P1 / M | 在 Launcher 按 `⌘Enter` 打开根导航，↑↓ 选择、Enter 切换，再重开用 Esc 取消 | 选中模式立即切换并保留查询；Esc 仅关根导航并恢复原模式 | Pending |
| LCH-006 | P1 / M | 工具页 → 空根 → 隐藏连续按 Esc；有查询时先按 Esc | 局部菜单/预览先关闭；内容页返回父页；普通查询先清空；最后才隐藏 | Pending |
| LCH-007 | P1 / M | 有查询和工具页时失焦隐藏，分别 5 s、14 s 内及 16 s 后恢复 | 保留期内恢复原查询/页面；超期进入新会话；旧到期回调不清空新会话 | Pending |
| LCH-008 | P1 / M | 查询输入后快速改为零命中再按 Enter/方向键 | 零结果不保留旧选择，Enter 不执行旧动作；方向键不复活过期候选 | Pending |

### 2.3 KEY：物理键盘、IME、焦点与编辑

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| KEY-001 | P0 / M | 切到真实中文拼音输入法，在 Launcher 逐键输入拼音，用 ↑↓、Enter、Esc、Space 操作候选 | 候选窗由 IME 接管；组词期间不切 Scope、不执行候选动作、不关闭页面 | Pending |
| KEY-002 | P1 / M | 在 Launcher、文件搜索、剪贴板、应用历史、任务筛选、设置和 JSON 编辑器中测试 ⌘A/C/V、光标移动与删除 | 各编辑器只操作当前可见内容；不误删列表项或影响隐藏输入 | Pending |
| KEY-003 | P1 / M | 在快捷键录制器、公式输入框、设置文本框中输入中文并在组词时按 Esc/Tab | 取消只取消输入或录制；不触发背后全局动作，提交后文本正确 | Pending |
| KEY-004 | P1 / M | 长按 Enter 执行动作、长按 ⌘Y/Space 切换预览、长按方向键 | 执行副作用只发生一次；导航有界，不重复打开窗口或复制 | Pending |
| KEY-005 | P1 / M | 在 Launcher 与 Shelf 间切换、打开任务/工具窗口、点击外部应用再唤醒 | 键盘焦点只落在当前 key window；无“窗口可见但无法输入/退出” | Pending |
| KEY-006 | P1 / M | 打开动作菜单、设置确认框、下拉选择器，使用 Tab/Shift+Tab/Enter/Esc 及点击遮罩 | 焦点限制在模态内；Esc 只关最上层；关闭后恢复原控件/查询焦点 | Pending |

### 2.4 CTX：上下文采集与对象语义

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| CTX-001 | P1 / M | 在 Finder 分别选择单文件、多文件、目录、无选中项后按 `⌃⌥Space` | 捕获的 Context 类型、来源与动作匹配真实选中对象；无选中时不伪造路径 | Pending |
| CTX-002 | P1 / M | 在 TextEdit 选中合成 URL，再选中普通文本后分别唤醒；同时准备有效剪贴板 | 有效选区优先；不可识别选区允许回退近期剪贴板；冻结来源不漂移 | Pending |
| CTX-003 | P1 / M | 启动前复制 A，启动后不复制直接唤醒；再复制 B 后在 15 s 内和超期后唤醒 | 年龄未知的启动前剪贴板不自动填入；B 只在有效期内预填 | Pending |
| CTX-004 | P1 / M | 在 Safari/Chrome/Edge 有效 HTTP(S) 页面唤醒，切换 Tab/窗口后再唤醒 | 读取冻结来源应用的当前 URL；不把其他窗口地址当作原对象 | Pending |
| CTX-005 | P0 / M | 对文件、目录、workspace、多根 workspace、remote URI 分别唤醒并执行复制路径动作 | 对象类型彼此区分；不把 workspace 当目录或任选 roots[0]；remote 不变本地路径 | Pending |
| CTX-006 | P0 / M | 唤醒时输入 `~other`、`$HOME`、裸域名、非法 URL、shell 表达式和不存在的路径 | 不执行 shell/环境展开，不猜测 URL/路径，不使用外部能力 | Pending |
| CTX-007 | P1 / M | 在编辑器选中严格 JSON 后唤醒，再选择普通文本；观察 JSON 上下文与后台命令 | 合法对象/数组进入 JSON 原生插件上下文；标量/注释不触发；复制动作不创建窗口 | Pending |
| CTX-008 | P0 / H | 在测试文本中放入唯一标记，经搜索、设置、Usage、日志后检查数据库/日志/配置 | 正文标记不出现在 Usage、设置、快捷键配置或日志中 | Pending |

### 2.5 APP / MENU：应用索引与当前应用菜单

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| APP-001 | P1 / M | 在全局搜索按显示名、中文别名、全拼和首字母搜索已安装/未安装应用并 Enter | 找到应用并启动或切到正确实例；多语言别名不因界面语言丢失 | Pending |
| APP-002 | P1 / M | 在 Settings → Search 排除一个测试应用、增加应用搜索路径，保存重启，再移除排除 | 生效并持久化；排除不破坏其他应用和动作，移除后恢复可搜索 | Pending |
| APP-003 | P1 / M | 在结果展示后移除/替换应用或制造同名多实例，再执行旧候选 | 执行前复验；不可用或歧义明确失败，不猜另一份安装 | Pending |
| APP-004 | P2 / M | 观察无图标/读取失败应用的占位与选择，快速更新列表 | 使用稳定占位；无错误提示被占位覆盖，无立即重试风暴 | Pending |
| MENU-001 | P1 / M | 在 Finder/TextEdit 等有菜单栏应用唤醒 Current App，搜索菜单命令 | 菜单项进入搜索和动作列表；原应用快捷键不伪装为 Anywhere 绑定 | Pending |
| MENU-002 | P1 / M | 打开 Browse Menus，用鼠标/键盘进入子菜单，测试禁用项和分隔符附近 | 层级与父路径准确；禁用/隐藏项不可执行；Esc/←→ 行为正确 | Pending |
| MENU-003 | P0 / M | 在测试应用执行无破坏菜单（如 Copy），随后切窗口、退出目标应用再试旧候选 | 只执行到原目标一次；目标变化/退出后旧候选明确失效，不误触其他应用 | Pending |
| MENU-004 | P1 / M | 撤销辅助功能权限后重新唤醒，搜索应用、URL、文件和菜单 | 菜单动作隐藏，菜单采集状态提示准确；其他不依赖 AX 的功能继续可用 | Pending |

### 2.6 ACT：URL、文件对象动作、复制与 Usage

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| ACT-001 | P1 / M | 输入本地测试 HTTP URL，执行 Open in Default Browser 与 Copy URL | 浏览器打开正确 URL 一次；复制内容只含规范 URL；识别阶段不发网络请求 | Pending |
| ACT-002 | P0 / M | 输入 `javascript:`、`data:`、`file:`、mailto、裸域名和含内部空白的 URL | 不生成危险 HTTP(S) 外部打开动作；不启动任意 scheme | Pending |
| ACT-003 | P1 / M | 对夹具文件/目录执行 Open File、Reveal、Open Directory、Open Terminal Here、Copy Path | 对象与目标准确，Reveal 选中正确文件，复制路径与实际对象一致 | Pending |
| ACT-004 | P1 / M | Finder 多选含中文、引号、空格的路径，执行 Copy Selected Paths as JSON | 剪贴板为合法 JSON 数组，包含全部冻结路径且转义不丢失 | Pending |
| ACT-005 | P1 / M | 重复执行复制动作，观察成功/失败反馈、剪贴板与返回值 | 成功反馈只在真实写入后出现；失败不显示成功、不改写错误对象 | Pending |
| ACT-006 | P0 / H | 成功、失败、取消动作分别执行，检查 Usage 与三类历史数据库 | 只记录符合成功契约的稳定动作；不保存正文/路径到 Usage；三类历史不合并 | Pending |
| ACT-007 | P1 / M | 打开 Git 或插件长输出详情，复制长文本、返回父页，再执行失败动作 | 输出有界可读；复制/返回作用于当前详情；失败不残留旧成功反馈 | Pending |

### 2.7 FILE：文件搜索、引擎、授权与对象动作

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| FILE-001 | P1 / M | 用 File Search、文件搜索、`wjss` 从 Launcher 进入，执行搜索后按 Esc/返回 | 工具入口可达且普通名称搜索不隐式全盘扫描；返回恢复父查询和选择 | Pending |
| FILE-002 | P1 / M | 在默认关闭状态进入 File Search；在 Settings → Search 授权 F1 目录并重试 | 未授权时显示停用/无范围；授权后仅搜索指定 roots，不暗中回退 Home | Pending |
| FILE-003 | P1 / M | 依次切换 System Index、Ripgrep、Combined、Direct Scan 并重启，再让 rg 缺失重试 | 引擎选择持久化；每种引擎结果一致；rg 缺失时明确降级或错误，不崩溃 | Pending |
| FILE-004 | P1 / M | 查询单字符、多词、大小写、标点、中文/拼音，切换隐藏文件和排除 `node_modules` | 多词均匹配 basename；隐藏/排除遵循有效设置；不误排项目同名目录 | Pending |
| FILE-005 | P1 / M | 依次用 Tab / Shift+Tab 切 All/Files/Folders/Documents/PDF/Images/Audio/Video/Archives/Code | 类型过滤准确，计数与结果一致；查询保留；IME 组词期间不切换 | Pending |
| FILE-006 | P1 / M | 输入查询后直接按 Enter，再用首次 ↑/↓ 选择并 Enter 打开夹具文件 | 默认无选择；未选择不打开旧对象；方向键选首项且打开正确文件 | Pending |
| FILE-007 | P1 / M | 用 160 个分页夹具滚动/键盘加载多批，测试 PageUp/PageDown 与加载中改词 | 列表稳定去重、可定位；鼠标加载不跳选；旧批次不污染新查询 | Pending |
| FILE-008 | P1 / M | 对文件结果执行 Enter、对象菜单、复制路径、Reveal；对目录执行打开 | 对当前对象执行正确动作；反馈/剪贴板与对象一致；不误开同名文件 | Pending |
| FILE-009 | P1 / M | 输入 `~/`、绝对目录、现存文件、父目录内部分文件名和越界路径 | 主目录/目录/文件语义准确；越界路径不获得额外读取权限 | Pending |
| FILE-010 | P1 / M | 显示结果后删除/改类型/撤销授权，再执行旧候选；搜索期间改 roots 后观察旧结果 | 执行前拒绝过期目标；旧扫描批次不追加到新列表，错误可恢复 | Pending |

### 2.8 PRE：Quick Look 与预览生命周期

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| PRE-001 | P1 / M | 在不选择文件时按 Space/⌘Y；选择文本、图片、PDF 文件结果后按 Space 与 ⌘Y | 未选择不预览；支持的格式打开系统 Quick Look；不支持格式失败可恢复 | Pending |
| PRE-002 | P1 / M | 选中夹具中的中文文本、图片、PDF 和未知二进制依次预览 | 中文正文/媒体正常显示；未知格式有明确失败提示，不卡住应用 | Pending |
| PRE-003 | P1 / M | 预览中分别按 Space、Esc、⌘Y、系统关闭按钮，再按 ⌘L 或方向键继续浏览 | 仅关闭当前预览；查询/选择保留；焦点回到正确列表或编辑器 | Pending |
| PRE-004 | P1 / M | 预览 A 后快速改选 B/改查询；预览前删除文件或替换为坏链接再执行 | 只预览当前仍有效目标；删除/失效对象拒绝，迟到回调不重新打开旧面板 | Pending |
| PRE-005 | P1 / M | 预览中切外部应用、隐藏 Launcher、打开 Settings 或工具页，再恢复 | 预览按契约关闭并释放；恢复时不自动重开；不抢回外部焦点 | Pending |

### 2.9 CLIP：剪贴板历史与存储策略

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| CLIP-001 | P0 / M | 全新数据目录，在历史页/Shelf 不开启录制时复制外部文本；再开启录制复制新文本 | 默认不持久采集；打开页面不会自动启用；只录开启后的内容，不补录旧剪贴板 | Pending |
| CLIP-002 | P1 / M | 开启录制后依次复制文本、URL、图片和文件引用，再按 All/Text/Images/Files 过滤 | 支持类型按能力采集并正确过滤；文件引用不复制原文件；缺失对象明确失败 | Pending |
| CLIP-003 | P1 / M | 在历史页按标题/内容搜索、单击选择、双击/Enter/行内按钮复制到系统剪贴板 | 搜索结果与输入匹配；单击只选中；复制只作用于明确对象且成功后反馈 | Pending |
| CLIP-004 | P1 / M | 连续复制重复内容、大小写不同内容和快速改词后刷新 | 按真实 payload 去重并保持最新顺序；旧请求不回灌；空态可刷新 | Pending |
| CLIP-005 | P0 / M | 在历史页编辑查询时按裸 Backspace/Delete；打开某条删除确认后刷新/改选，再确认/取消 | 裸删除键只编辑文本；确认始终绑定原条目；取消不删除，不因下标发生变化误删 | Pending |
| CLIP-006 | P0 / M | 在 Settings → Clipboard 测试暂停 5/15/60 分钟、提前恢复、保留期与清空确认 | 暂停不补录；缩短/清空需确认；只改测试历史，不改系统剪贴板或原文件 | Pending |
| CLIP-007 | P0 / M | 退出重启后检查历史与日志/Usage 中的合成标记；关闭存储失败后恢复 | 历史按配置本机持久化；正文不外溢到日志/Usage；写入失败不冒充空结果 | Pending |
| CLIP-008 | P1 / M | 从动作/快捷键打开 Clipboard Shelf，复制多条并用 ⌘1–9、Enter/Cmd+Enter 粘贴回原应用 | Shelf 只作用于当前过滤结果；无效数字不复制旧选择；复制并返回在成功后回到原应用 | Pending |

### 2.10 SHELF：独立悬浮窗

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| SHELF-001 | P1 / M | 通过动作/快捷键打开 Shelf，重复触发、最小化后再触发、关闭再打开 | 复用独立置顶窗口；最小化先恢复；不创建多个 Shelf 实例 | Pending |
| SHELF-002 | P1 / M | 在小屏/单屏当前鼠标位置打开 Shelf，缩放至约 360×360 和默认 480×520（或最小尺寸） | 位于可用屏幕右下角且不越界；关键按钮、搜索和列表可达 | Pending |
| SHELF-003 | P1 / M | 在 Shelf 搜索、切筛选、用 ↑↓/⌘↑↓/PageUp/PageDown 导航，测试 ⌘F/⌘R | 结果与选择一致；翻页到筛选结果首尾；快捷键只作用于当前窗口 | Pending |
| SHELF-004 | P1 / M | 对当前结果单击复制、Enter、⌘Enter，并切回目标文本编辑器粘贴 | 普通复制保留 Shelf 反馈；Enter/⌘Enter 复制并返回原应用；目标内容精确 | Pending |
| SHELF-005 | P1 / M | 用右键/⌘K/“…”打开菜单，测试预览/复制/复制并返回/删除/刷新；按 Esc 逐层退出 | 菜单作用于点中条目；删除需确认；Esc 从菜单→查询→关闭逐层处理 | Pending |
| SHELF-006 | P1 / M | Shelf 打开时点击其他应用、唤醒 Launcher、关闭窗口，再复制并返回且快速切窗口 | Shelf 失焦保持打开；复制后不抢新焦点；关闭时清理预览，无迟到回调干扰新窗口 | Pending |

### 2.11 SET：设置七类、草稿与系统效果

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| SET-001 | P1 / M | 从状态菜单和全局搜索分别打开 Settings，依次点击 General、Shortcuts、Context、Search、Clipboard、Application History、Features | 七类全部可达，内容正常渲染，选择态正确，无空白页或错位控件 | Pending |
| SET-002 | P1 / M | 全新数据目录启动，逐项核对默认：主题/语言跟随系统、历史录制关闭、文件搜索关闭、隐藏文件排除 | 默认值与当前源码一致；旧包配置不会冒充新默认 | Pending |
| SET-003 | P1 / M | 修改一项设置后切分类/筛选/再返回；关闭时分别选择继续编辑、放弃、保存 | 草稿在分类切换间保留；取消/放弃恢复已保存值；保存失败保留草稿并可重试 | Pending |
| SET-004 | P0 / M | 保存多项设置并重启复核；模拟保存失败后重试 | 成功后持久化并即时生效；失败不假报成功，不回读旧快照覆盖新草稿 | Pending |
| SET-005 | P1 / M | 在 General 切换跟随系统/浅色/深色和阅读字号（默认/较大/最大），打开各窗口观察 | 外观即时生效并持久化；系统主题变化在跟随模式下同步；无低对比或裁切 | Pending |
| SET-006 | P1 / M | 切换 System/中文/English，保存/放弃/重启，检查状态菜单、设置、对话框、插件标题与正文 | 界面文案跟随语言且不溢出；用户正文、路径和 Action ID 不被翻译或清空 | Pending |
| SET-007 | P1 / M | 在 Context 逐项开关 Finder 选择、选中文本、浏览器当前页，唤醒后观察状态 | 关闭来源立即退出参与；其他来源继续；权限/错误状态准确可读 | Pending |
| SET-008 | P1 / M | 在 Search 增删授权目录、排除名、隐藏文件、首页文件和引擎，测试非法输入 | 最多 8 roots/32 排除名；非法路径/空目录被拒绝；保存后搜索行为一致 | Pending |
| SET-009 | P1 / M | 在 Clipboard 测试历史录制、自动填入、保留期、暂停和清空确认，再重启 | 历史与自动填入互不替代；清空不改系统剪贴板；确认与取消都正确 | Pending |
| SET-010 | P1 / M | 在 Application History 过滤来源、展开自定义路径、禁用/启用来源、选安装副本 | 仅对应卡片变化；保存后立即生效；安装选择可移除/恢复自动；失败保留错误 | Pending |

### 2.12 HOT：快捷键录制、分派与兼容

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| HOT-001 | P1 / M | 在 Shortcuts 修改 Current App 和 Global Search 快捷键，保存后按旧键与新键 | 新键生效、旧键释放；状态菜单标签同步；重启后保留 | Pending |
| HOT-002 | P1 / M | 尝试无修饰符、无效键、两个入口相同、与动作绑定冲突的快捷键 | 明确验证错误并保留原有效快捷键，不部分写入 | Pending |
| HOT-003 | P1 / M | 在录制器按 Esc/Tab/普通字符/中文 IME 组词，取消再重新录制 | 录制状态清晰；取消恢复原焦点；不触发全局动作或残留组合态 | Pending |
| HOT-004 | P1 / M | 给普通动作绑定本地/全局快捷键，分别在 Launcher 内与外部前台触发 | 本地键只在 Launcher 内生效；全局键在外部可用；Context 不匹配时拒绝旧目标 | Pending |
| HOT-005 | P1 / M | 放入旧默认快捷键配置、部分无效配置和整体损坏的 `settings.json` 后启动 | 合法旧配置按规则迁移；无效项过滤；整体损坏明确报错且不静默覆盖 | Pending |

### 2.13 HIST：应用历史、来源与目标权威

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| HIST-001 | P1 / M | 打开 Application History 与全局应用名搜索，分别进入最近项目 | 入口可达；来源列表/筛选可读；无可读来源时显示准确状态而非空白 | Pending |
| HIST-002 | P1 / M | 在 Settings → Application History 切换自动/自定义/停用，保存并重启 | 自定义优先且路径规范化；停用不读源；显式开关不被刷新覆盖 | Pending |
| HIST-003 | P1 / H | 放入合成 XML/SQLite/JSON 来源，按来源读取、去重、排序 | 仅展示来源记录；无时间保留原顺序；损坏来源失败并保留其他来源 | Pending |
| HIST-004 | P1 / M | 对 directory、file、workspace、Rider solution、remote URI 分别执行打开/复制 | 用来源应用打开正确对象；workspace/solution 保持文件语义；remote 只复制 URI | Pending |
| HIST-005 | P0 / M | 结果展示后删除目标/改类型/换坏链接/卸载应用，再执行旧候选 | 执行前重新核验 key 和目标；拒绝过期或歧义目标，不猜另一安装 | Pending |
| HIST-006 | P1 / H | 按 18 来源矩阵准备合成记录；对本机已安装应用各做一次真实记录打开 | 能解析的来源显示正确；未安装应用只 Blocked 对应实机项；不把其他来源判失败 | Pending |
| HIST-007 | P1 / H | 放入超限/恶意 XML、损坏 SQLite、非法 target，执行搜索和来源读取 | 限时/有界读取；不执行脚本或写源文件；失败不阻塞普通搜索和设置 | Pending |

### 2.14 BRW：浏览器工作台与浏览器上下文

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| BRW-001 | P1 / M | 打开浏览器工作台动作，检查已安装/运行中的 Chrome、Edge 与 Profile 列表 | 仅显示可用来源/Profile；未运行或有多个 Profile 时状态明确，不猜测 | Pending |
| BRW-002 | P1 / M | 在 Edge/Chrome 多个标签页间打开 Tabs 列表，执行切换和带确认的关闭 | 显示当前实时标签；切换/关闭作用于正确窗口标签；取消不关闭 | Pending |
| BRW-003 | P1 / M | 在 Bookmarks 与 History 中按标题/URL/目录搜索，执行打开/复制 | 结果来自对应 Profile；搜索和打开目标准确；空/无权限状态可读 | Pending |
| BRW-004 | P1 / M | 在 Settings → Features 禁用/启用 Chrome/Edge 工作台，切换 Profile 后重启 | 开关持久化；禁用的来源不出现；其他来源不被连带关闭 | Pending |
| BRW-005 | P1 / M | 拒绝/撤销自动化权限后重新打开 Tabs/Bookmarks/History，再恢复权限 | 缺权限时明确降级；不无限弹窗；恢复后无需错误状态即可重试 | Pending |
| BRW-006 | P1 / M | 在浏览器当前页唤醒 Current App，执行复制 URL/打开页面，再切另一标签页 | 使用冻结来源页面的地址；不混入另一窗口或历史记录，打开一次正确 URL | Pending |

### 2.15 GIT：仓库识别与只读 Git 动作

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| GIT-001 | P1 / H | 对 F1 仓库根、子目录、普通目录、`.git` 文件和 worktree 分别唤醒搜索 Git 动作 | 正确识别仓库根；识别不执行 Git；非仓库不伪造动作 | Pending |
| GIT-002 | P1 / M | 在 F1 仓库分别执行 Git Status、Log、Diff、Staged Diff、Branches | 展示真实只读报告；暂存区为空有明确状态；不修改仓库 | Pending |
| GIT-003 | P1 / M | 复制当前分支名、完整/短 hash、仓库根、remote URL 到系统剪贴板 | 剪贴板等于当前真实值；无提交/无 remote 等状态按能力禁用或明确失败 | Pending |
| GIT-004 | P1 / H | 在无 origin、多 remote、origin 多 URL 和 insteadOf 仓库中执行复制 URL | 只按明确规则取唯一值；歧义不猜测；不发起网络请求或写仓库 | Pending |
| GIT-005 | P1 / M | 展示结果后切换分支/HEAD/remote、删除目录、移除 Git 或关闭模块，再执行旧候选 | 执行前重新读取并拒绝过期候选；不记录错误成功 Usage | Pending |

### 2.16 DEV：项目识别、构建动作与收藏目录

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| DEV-001 | P1 / M | 在 F4 Cargo 项目执行 Check/Test；多 bin / workspace 项目检查 Run 候选 | 使用明确项目目录和参数；多目标不任选一个；任务输出可在 Tasks 查看 | Pending |
| DEV-002 | P1 / M | 在最小 Maven 项目执行 Test/Package，比较无 wrapper 与有 `mvnw` 两组 | 工具可用时动作正确；wrapper 优先；缺失工具链明确失败，不伪造成功 | Pending |
| DEV-003 | P1 / M | 在最小 Gradle 项目执行 Build/Test，比较 wrapper 与系统 Gradle | 目标与参数准确；不拼接任意 shell；缺失 JDK/工具链有原因 | Pending |
| DEV-004 | P1 / M | 在临时 Node 项目配置多 scripts，执行一个脚本；再删除/改名脚本后重试旧候选 | 只列有效脚本；执行使用声明管理器；执行前重读并拒绝过期脚本 | Pending |
| DEV-005 | P1 / M | 如本机可备 Spring Boot 最小项目，执行 Run；普通项目验证无 Boot 动作 | 只对明确 Boot 插件项目提供运行；普通项目不误判，失败有可读输出 | Pending |
| DEV-006 | P1 / M | 对 F1 或测试目录执行 Save Directory，在全局搜索按目录名/别名打开，再 Forget | 收藏持久且可检索；默认动作打开目录；Forget 只移收藏不删磁盘 | Pending |
| DEV-007 | P1 / M | 制造损坏项目元数据、不可执行工具或超长命令输出后执行动作 | 识别/启动有界失败，不阻塞普通文件操作；错误可见，任务不泄漏孤儿进程 | Pending |

### 2.17 TASK：后台进程与 Running Tasks

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| TASK-001 | P1 / M | 在 F4 项目启动短/长任务后立刻切页/隐藏/open Running Tasks | 状态栏/菜单打开独立 Tasks 窗口并选中新任务；窗口成为 key；任务不因 Launcher 隐藏停止 | Pending |
| TASK-002 | P1 / M | 观察零任务、运行中、成功、失败、停止状态；复制命令与 stdout/stderr 输出 | 状态/退出码对应真实进程；两路输出不混淆；复制内容准确且完整 | Pending |
| TASK-003 | P0 / M | 启动持续输出并派生子进程的长任务，执行停止/⌘.，重复停止；再停止另一任务 | 仅停止选中任务及其受管进程组；不误杀其他任务/外部进程；重复停止安全 | Pending |
| TASK-004 | P1 / M | 用 ⌘F 搜索标题/工作目录、改筛选、零命中时按 ⌘./删除/Enter | 筛选与选择一致；零命中没有可执行选择，不操作隐藏首项；Esc 清空/关闭正确 | Pending |
| TASK-005 | P1 / M | 关闭/最小化 Tasks、隐藏 Launcher 后重新打开；最后退出 App 检查任务 | 窗口关闭不停止任务；退出 App 时受管任务终止，无复位恢复承诺 | Pending |
| TASK-006 | P1 / H | 快速达到 4 个并发会话、制造第 5 个和超过 32 个保留会话；详情旧回包迟到 | 并发/保留限额生效；不遗留孤儿进程；旧详情不覆盖当前选择和停止按钮 | Pending |

### 2.18 PKG：原生/Web 包管理、批准与撤销

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| PKG-001 | P0 / M | 从 Settings → Features → Native plugins 导入 `build/native-examples/dev.anywhere.json-workspace.awplugin` | 显示名称、版本、摘要、工作台/命令/权限；批准前命令不可用；批准后立即生效 | Pending |
| PKG-002 | P0 / M | 从 Web tools 导入 `build/web-examples/dev.example.text-pad.awplugin`，检查权限并取消再批准 | 取消不安装；批准快照绑定摘要；新权限/旧 token 不混淆 | Pending |
| PKG-003 | P1 / M | 禁用/启用已批准包、重启 App，再导入同 ID 新版本并重新审查 | 状态持久化；更新必须重新批准；旧版本/旧任务不继续获得新权限 | Pending |
| PKG-004 | P0 / M | 卸载测试包后搜索旧动作/快捷键，再重装同 ID；检查私有存储 | 旧动作/授权立即失效；卸载清理本包私有存储，不影响他包数据 | Pending |
| PKG-005 | P0 / H | 导入损坏 ZIP、路径穿越、绝对/逃逸资源、非法 manifest/API 和超限包 | 有界拒绝且不写出安装目录；错误清晰，不签发 grant | Pending |
| PKG-006 | P1 / M | 在 WebPackages 页 Native/Web 双页签切换、刷新、导入取消/连点、卸载确认 | 两个页签列表/选择稳定；取消不清空原列表；同时最多一个确认框 | Pending |
| PKG-007 | P1 / M | 通过管理页、设置拖放/入口和 Finder 双击 `.awplugin`（路径含中文/空格）进入审查 | 各入口显示同一审查信息；冷启动/运行中均可打开；审查时隐藏恢复不丢状态 | Pending |
| PKG-008 | P0 / M | 尝试导入与内置 JSON Workspace 同 ID 的篡改副本，再禁用/恢复内置包 | 同摘要显示已安装；不同摘要拒绝覆盖；禁用状态按宿主策略恢复，不替换内置内容 | Pending |

### 2.19 NATIVE：原生工作台与内置 JSON Workspace

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| NATIVE-001 | P1 / M | 全局名打开 JSON Workspace 空白工作台；再选中合法 JSON 文本后用 Current App/复制命令打开 | 名称入口为空白且可手输；合法对象/数组自动匹配；标量/非法 JSON 不触发上下文命令 | Pending |
| NATIVE-002 | P0 / M | 输入含大整数、指数、重复键、`\u0041` 转义的 JSON，分别执行 Copy Formatted/Minified/Escaped | 三个命令复制整个文档对应变体；右侧复制只复制当前查询结果；不创建 WebView | Pending |
| NATIVE-003 | P1 / M | 切换 JavaScript/JSONPath，测试空公式、数组、过滤、missing、空数组结果与 Ctrl+Tab | 模式前缀不重复；空公式显示完整格式化文档；0 matches 与空数组可区分 | Pending |
| NATIVE-004 | P1 / M | 输入多行及长 JSON（含 64 Ki/4,096 token 附近），滚动、选中文本、左右上下移动和复制选区 | 高亮与文字对齐；大文档自动降级纯文本但内容/复制不变；选区与滚动稳定 | Pending |
| NATIVE-005 | P1 / M | 在 JSON 编辑器用真实中文 IME 组词、取消、提交，输入非法 JSON 后修正；快速改稿立刻复制 | 组词期间不计算/执行；300 ms 防抖后更新；旧结果立即失去复制资格；诊断行号可读 | Pending |
| NATIVE-006 | P1 / M | 导入 `native-text-transform.awplugin`，输入 `Anywhere 测试`，切换 UPPERCASE/lowercase 并执行复制动作 | 双栏结果正确；复制经宿主权限写入；无 WebView/HTML 依赖 | Pending |
| NATIVE-007 | P0 / H | 用含恶意 handler 的测试原生包尝试直接读取系统剪贴板、访问网络/文件、伪造 `TextHandle` 或越界类型 | 拒绝未授权能力/类型/句柄；解析器只读；失败不写剪贴板、不污染其他页面 | Pending |
| NATIVE-008 | P1 / M | 在原生工作台按 `⌘⇧O` 打开独立副本，再打开主窗输入新查询、切主题/语言、隐藏 >15 s | 工具窗口与 Launcher 会话隔离；主题/语言同步；隐藏恢复不串正文/选区；关闭清理文档 | Pending |

### 2.20 WEB：WebView、后台任务、原生列表与文件能力

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| WEB-001 | P1 / M | 导入并批准 Text Pad，名称为入口打开后输入/清空文本，再在 Launcher 有选区/剪贴板时重开 | 真实 WebView 首帧可用；手工输入/清空正确；父查询/捕获不误填正文 | Pending |
| WEB-002 | P1 / M | 导入 Issue Link，输入合成 HTTPS URL 执行打开，在确认框分别 Enter 和 Esc | 只在确认后打开精确 origin；取消不调用系统浏览器，焦点返回 Launcher | Pending |
| WEB-003 | P1 / M | 导入 JSON Summary，选中合法 JSON 文本后执行后台复制命令，再选非法文本 | 仅匹配对象/数组；显式命令复制摘要并关闭窗口；无工具页；非法输入不生成动作 | Pending |
| WEB-004 | P1 / M | 导入 Quick Snippets，打开 WebList 输入中文/英文筛选，用 ↑↓/Enter/⌘K 执行条目动作 | 宿主列表渲染、筛选和动作准确；运行中不误开详情/复制旧项；权限按 manifest 请求 | Pending |
| WEB-005 | P1 / M | 导入 Selected CSV，在 Finder 选中单文件 CSV 执行命令，验证读取与预览 | 仅正规单文件获准；resources.read 返回内容；preview.open 打开宿主快照；目录/多选拒绝 | Pending |
| WEB-006 | P0 / H | 用缺权限/越权 manifest 包尝试 context、clipboard、storage、url.open、input 和 file 访问 | 未声明或未批准能力拒绝；不写部分数据、不自动重试写；错误不冒充成功 | Pending |
| WEB-007 | P1 / M | 在 Web 工具中重载、左箭头返回、隐藏 <15 s / >15 s、打开独立窗口（⌘⇧O）、切主题/语言，再卸载包 | 旧 IPC/close/error 被忽略；隐藏撤销执行；独立窗口与主窗隔离；卸载清理文档/存储 | Pending |

### 2.21 UI：布局、外观、本地化、可访问性与多窗口

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| UI-001 | P1 / M | 观察 Launcher 空态、3/5/7 行、长标题、长路径、长查询和 Scope 溢出 | 行高/首屏数量稳定；无重复页脚或裁切；长内容省略/可读，Scope 可达 | Pending |
| UI-002 | P1 / M | 在浅色/深色/跟随系统、纯白/纯黑/明暗交界背景上打开 Launcher、Settings、Shelf、Tasks、原生/Web 工具；切换 Reduce Transparency 与 Increase Contrast | 材质连续、文字和控件边界清晰；切换主题不清空查询/正文；辅助显示选项有可辨状态 | Pending |
| UI-003 | P1 / M | 中英文逐页检查状态菜单、设置、文件、剪贴板、历史、任务、插件、错误和确认框 | 文案完整、无明显溢出；第三方内容/用户正文不被错误翻译；文案与生成源一致 | Pending |
| UI-004 | P1 / M | 打开动作菜单、工具菜单、设置确认、卸载确认、tooltip，测试点击外部/Esc/Tab | 无点击穿透；浮层不改变背景布局；同时仅一个顶层菜单；Esc 恢复焦点 | Pending |
| UI-005 | P1 / M | 开启 VoiceOver，用键盘遍历 Launcher 空态/结果、设置、Shelf、Tasks、确认框和工具页 | 名称/角色/选中/禁用/展开可理解；主流程可无鼠标完成；快捷键/按钮有可读标签 | Pending |
| UI-006 | P1 / M | 调整窗口到小可用区域、改变缩放、移动窗口；有硬件时切换屏幕/Space | 窗口不越出可用屏幕；关键按钮/对话框不被裁掉；Shelf 跟随当前屏幕 | Pending |
| UI-007 | P1 / M | 检查普通、hover、selected、focus、disabled、busy、success、error、空态、加载态 | 各状态可区分；disabled 不可触发；成功提示不早于真实结果；错误可恢复 | Pending |

### 2.22 PERF：性能、内存与资源趋势

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| PERF-001 | P2 / H | 固定 Release、语言、缩放和数据集，冷/暖唤醒各采样至少 30 次并记录耗时 | 保存 p50/p95/max 和失败数；区分热键到可见与输入可交互时间；无异常长尾 | Pending |
| PERF-002 | P1 / M | 连续快速改词、切 Scope/类型、取消搜索 100 次，同时开启大文件扫描 | UI 保持响应；旧任务不无限积压；取消后结果/内存有界，无卡死 | Pending |
| PERF-003 | P2 / M | 让主进程空闲、激活、隐藏 <15 s / 超期，间隔采样 RSS、footprint 和 CPU | 记录平台期与缓存变化；无不合理持续增长或忙轮询；与同机基线对比不编造 SLA | Pending |
| PERF-004 | P1 / H | 连续打开/关闭 Quick Look、Settings、原生/Web 工具各 100 次，每轮含取消和超期 | 有效资源无持续累积，Web/原生句柄释放，helper 随归属回收，无崩溃 | Pending |

### 2.23 REL：工程门禁、打包、安装与发行边界

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| REL-001 | P0 / A | 运行 `python3 scripts/check-code-style.py` 与 `scripts/check-gpui.sh`，保存退出码 | 生成本地化/设计变量校验、fmt、GPUI 测试和 Clippy 全部通过 | Pending |
| REL-002 | P0 / A | 运行 `scripts/check.sh` 与 `git diff --check` | 脚本、文档、workspace 测试/Clippy、SDK/示例、架构检查和差异检查通过 | Pending |
| REL-003 | P0 / A | 运行 `scripts/build-macos.sh`、`scripts/package-macos-test.sh`、测试包 `self_test.py` | App 签名/版本/架构正确；测试包 manifest、tool ZIP、SDK 哈希和自检通过 | Pending |
| REL-004 | P0 / M | 生成开发预览 PKG/DMG（`package-macos-release.sh --development-preview`）并安装到 `/Applications` | 包元数据、App 版本、payload、ZIP/DMG 校验和安装路径正确；不冒充公证发行包 | Pending |
| REL-005 | P0 / M | 核对安装后主程序 SHA-256、`codesign`、plist、架构、Bundle ID、最低系统版本与动态依赖 | 与构建包一致；无本机 target 动态路径依赖；可执行文件完整 | Pending |
| REL-006 | P1 / M | 保留旧隔离数据复制并升级同 Bundle ID 安装，检查设置/Usage/历史/插件批准迁移 | 按各自契约保留或迁移；损坏/未来 schema 不静默覆盖 | Pending |
| REL-007 | P1 / M | 检查正式发行条件：Developer ID、Hardened Runtime、公证、stapler、Gatekeeper | 本机只有本地签名时记 Blocked/N-A；不能用预览 PKG 宣称正式发行完成 | Pending |

### 2.24 RACE：跨模块竞态与清理

| ID | 级别/方法 | 前置与操作 | 验收预期 | 初始状态 |
| --- | --- | --- | --- | --- |
| RACE-001 | P0 / H | 查询 A 后马上查询 B，使 A 的异步结果晚于 B 返回；再重复切换 Session/Catalog | A 的旧候选、错误和快照不能覆盖 B 或恢复执行资格 | Pending |
| RACE-002 | P0 / H | 动作入队后改目标/授权/目录/插件版本或隐藏窗口，再让 worker 放行 | 真正副作用前再次拒绝；不产生错误目标执行或错误成功 Usage | Pending |
| RACE-003 | P1 / H | 交替快速选择文件/剪贴板/历史 A→B，并延迟 A 的预览和动作回包 | 当前页面只接受 B；迟到 Quick Look/菜单/删除回调不操作新目标 | Pending |
| RACE-004 | P0 / H | 原生/Web 工具打开或重载期间隐藏、切换页面、更新/卸载包，再释放旧 IPC | 旧 handle/epoch 失效；不写剪贴板、不关闭新文档；新页面可正常重开 | Pending |

## 3. 18 个应用历史来源参数矩阵

每一行分别展开 HIST-003 合成解析、HIST-004 真实目标打开、HIST-006 默认检测/
开关与 HIST-007 错误隔离。真实应用未安装时只阻塞该行实机打开项，不自动把合成
解析判失败；原应用打开不能由只读解析或复制目标代替。

| 参数 ID / source.id | 应用 / 解析家族 | 重点路径与目标 | 合成解析 | 实机打开 |
| --- | --- | --- | --- | --- |
| SRC-01 / idea | IntelliJ IDEA / XML | Ultimate/Community/EAP；`recentProjects`；directory | Pending | Pending |
| SRC-02 / pycharm | PyCharm / IDEA XML | Professional/Community/EAP；`PyCharm*`/`PyCharmCE*` | Pending | Pending |
| SRC-03 / webstorm | WebStorm / IDEA XML | WebStorm/EAP；directory | Pending | Pending |
| SRC-04 / goland | GoLand / IDEA XML | GoLand/EAP；directory | Pending | Pending |
| SRC-05 / clion | CLion / IDEA XML | CLion/EAP；directory | Pending | Pending |
| SRC-06 / phpstorm | PhpStorm / IDEA XML | PhpStorm/EAP；directory | Pending | Pending |
| SRC-07 / rubymine | RubyMine / IDEA XML | RubyMine/EAP；directory | Pending | Pending |
| SRC-08 / datagrip | DataGrip / IDEA XML | DataGrip/EAP；directory | Pending | Pending |
| SRC-09 / rustrover | RustRover / IDEA XML | RustRover/EAP；directory | Pending | Pending |
| SRC-10 / rider | Rider / IDEA XML | `recentSolutions`/`recentSolution`；`.sln/.slnx/.slnf` 保持 file | Pending | Pending |
| SRC-11 / android_studio | Android Studio / IDEA XML | Google/AndroidStudio*；directory | Pending | Pending |
| SRC-12 / vscode | Visual Studio Code / SQLite | `.vscode-shared` 优先/旧 Code 库；directory/file/workspace/remote | Pending | Pending |
| SRC-13 / vscode_insiders | VS Code Insiders / vscode | `Code - Insiders`；固定应用身份 | Pending | Pending |
| SRC-14 / cursor | Cursor / vscode | Cursor 配置；不读取 Agent 会话正文 | Pending | Pending |
| SRC-15 / windsurf | Windsurf / vscode | Windsurf 配置；remote 仅复制 | Pending | Pending |
| SRC-16 / vscodium | VSCodium / vscode | VSCodium 配置；workspace 不任选 roots[0] | Pending | Pending |
| SRC-17 / sublime | Sublime Text / JSON | 4/3 位置；folder/file/workspaces；忽略缓冲区正文 | Pending | Pending |
| SRC-18 / obsidian | Obsidian / JSON | `obsidian.json`；vault ID 区分同名；不扫描最近笔记 | Pending | Pending |

## 4. 插件与关键动作覆盖矩阵

| 示例包 | 路径 | 关键验证点 | 参考用例 | 初始状态 |
| --- | --- | --- | --- | --- |
| JSON Workspace 0.8.0 | 内置原生包 | TextHandle、JSONPaths/JS、三个后台命令、300 ms 防抖、高亮降级 | NATIVE-001..005、008 | Pending |
| native-text-transform 0.1.0 | `build/native-examples/` | 双栏、大小写、插件动作、宿主 copyResult、无 WebView | NATIVE-006 | Pending |
| Text Pad | `build/web-examples/` | 真实 WebView、输入/清空、无上下文误填 | WEB-001 | Pending |
| Issue Link | `build/web-examples/` | `url.open` 精确 origin 与确认卡 | WEB-002 | Pending |
| JSON Summary | `build/web-examples/` | 后台 resolver + 显式复制命令，无页面 | WEB-003 | Pending |
| Quick Snippets | `build/web-examples/` | `Screen::WebList`、筛选、⌘K 动作 | WEB-004 | Pending |
| Selected CSV | `build/web-examples/` | 单文件句柄、`resources.read`、`preview.open` | WEB-005 | Pending |

## 5. 可复用自动化入口

| 范围 | 命令 / 入口 | 说明 |
| --- | --- | --- |
| 工程门禁 | `scripts/check-gpui.sh`、`scripts/check.sh` | 均在本机执行；SDK 步骤可能需要网络 |
| 测试包 | `scripts/build-macos.sh`、`scripts/package-macos-test.sh build/Anywhere.app` | 构建 release App 与带 QA 资源的测试 ZIP |
| 包自检 | `python3 build/Anywhere-test.app/Contents/Resources/QA/self_test.py` | 核对 manifest、SDK/工具哈希、签名与基本启动资源 |
| 夹具 | `python3 scripts/test-package/fixtures.py <新目录>` | 生成合成文件、分页文件、JSON 与 Git 仓库，不读取个人内容 |
| 桌面自动化 | `python3 scripts/desktop-acceptance/run.py list|doctor|run --all --app /Applications/Anywhere.app --sha256 <sha256>` | 已实现 28 个 macOS 场景：ENV-001/002/003/004/006/007、LCH-003/006/008、SET-001/002/007、CTX-008、ACT-002、CLIP-001/003/004/005/007、NATIVE-002/003/006、PKG-002、FILE-001/002/004/005/007；运行自动临时切换 ABC 输入法，结束时恢复原输入法与剪贴板，并在运行目录输出 `report.json` 与 `report.md`。脚本场景不等同于同号文档用例的全部手工步骤 |
| 隔离启动 | `ANYWHERE_DATA_DIR=<dir> ANYWHERE_PLUGIN_DIR=<dir> /Applications/Anywhere.app/Contents/MacOS/Anywhere` | 真实 runtime，不加 `--preview`；不隔离系统剪贴板/权限/热键 |
| 原生/Web 示例 | `python3 scripts/build-web-examples.py`、`scripts/check-native-examples.sh` | 生成原生与 Web 示例 `.awplugin`；不改个人插件目录 |

## 6. 完成判定与报告要求

- 165 条基础用例和 18 个应用历史来源、7 个示例包矩阵均须有本轮状态；未执行不得
  留空或写成通过。
- P0/P1 范围内的错误目标执行、越权、数据写坏、正文泄露必须为 0 个未处理项；
  Fail 必须附最小复现、原序列、日志/截图和修复后复验结果。
- 报告至少包含：被测源码与 App 身份、环境与权限、夹具与包摘要、自动化命令与退出
  码、逐用例结果统计、P0/P1 缺陷、Blocked 原因与恢复条件、18 来源真实覆盖、
  物理 IME/焦点/权限/外观/多屏覆盖、未交付范围和最终结论。
- 本地开发签名和未公证预览包不得写成正式发行或 Gatekeeper 验证通过；Windows 实机
  覆盖须另出 Windows 报告。
