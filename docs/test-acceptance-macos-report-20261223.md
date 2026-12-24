# macOS 实机测试报告（2026-12-23）

本报告对应被测工作区 `/Users/luckincoffee/Documents/Github/Anywhere`，测试用例基线为 [macOS 实机测试用例文档](test-acceptance-macos.md)（165 条基础用例、18 个应用历史来源矩阵、7 个插件示例矩阵）。本轮完成了工程门禁、打包、安装、4 个仓库脚本化桌面验收场景以及一组实机手工/混合验证；但**没有完成 165 条用例的逐条全量实机执行**，因此结论不是“全量通过”。

## 1. 结论摘要

- 打包与安装：**完成**。生成 `/Applications/Anywhere.app`（0.15.1 / build 5 / arm64），安装版主程序 SHA-256 为 `7722e4db6b7e2faeb36bc227b1c71cb8efc8a3fa81b619336bad9709155de64d`，与构建产物一致。
- 工程门禁：`scripts/check-gpui.sh`、`scripts/check.sh`、`python3 scripts/check-code-style.py`、`scripts/check-macos-menu.sh`、`check-docs.py`、脚本单测、`git diff --check` 与测试包自检均通过（详见第 4 节）。
- 脚本化桌面验收：最终运行 `desktop-acceptance-vz19j01p` 为 **4 Pass / 0 Fail / 0 Blocked**（脚本场景：ENV-001、ENV-002、LCH-003、SET-001；注意脚本场景不等同于文档同号用例的全部步骤）。
- 实机手工/混合验证：JSON Workspace、Settings 七类、目录授权与文件搜索、Quick Look、剪贴板历史与 Shelf、原生 Text Transform、Web 工具 Text Pad 均有实测证据（详见第 5 节），但大多只覆盖了对应文档用例的一部分步骤。
- 165 条用例本轮统计：**Pass 9 / Fail 0 / Blocked 156 / N/A 0**。其中 P0：Pass 7 / Blocked 29；P1：Pass 2 / Blocked 124；P2：Pass 0 / Blocked 3。Blocked 表示未执行、只完成部分步骤或缺少条件，不等同于通过。
- 正式发行边界：当前仅为本地开发签名与未公证预览包，Gatekeeper 评估为 rejected、stapler 无票据、PKG 无签名；Windows 未覆盖。

## 2. 被测身份与安装结果

| 项目 | 值 |
| --- | --- |
| 源码 HEAD | `690c66c0fa73d7fe5dab779a97db3eaee2b3d0f1` |
| 工作区状态 | 脏工作区（`git status --porcelain` 798 行；含大量既有未提交修改；测试包 manifest `source_dirty=true`）。本轮未 reset/清理既有改动，未提交 commit。 |
| 本轮新增/修改的交付文件 | `docs/test-acceptance-macos.md`、`docs/test-acceptance-macos-report-20261223.md`、`docs/README.md`、`scripts/desktop-acceptance/run.py`、`scripts/desktop-acceptance/MacDesktop.swift`（均为文档或桌面验收执行器；产品源码未由本轮修改） |
| 安装路径 | `/Applications/Anywhere.app` |
| 版本 / 构建号 | `0.15.1` / `5` |
| 架构 / Bundle ID | `arm64` / `dev.anywhere.launcher` |
| 最低系统 | `LSMinimumSystemVersion = 15.0` |
| 签名 | `Authority=Anywhere Local Code Signing`；`TeamIdentifier=not set`；`codesign --verify --deep --strict` 通过；`codesign` flags `0x0(none)` |
| 正式发行状态 | 未公证；`spctl` 评估 `rejected`；`stapler validate` 无票据；预览 PKG `no signature`；仅本地预览，不宣称正式发行通过 |
| 旧安装备份 | `build/preinstall-Anywhere-20261223.app`；替换出的旧安装 `build/replaced-Anywhere-20261223.app` |
| 安装方式 | 挂载 `build/Anywhere-preview-macos-arm64.dmg` 后复制安装到 `/Applications/Anywhere.app`；安装后哈希与 `build/Anywhere.app` 一致 |

| 产物 | SHA-256 |
| --- | --- |
| `build/Anywhere.app/Contents/MacOS/Anywhere` | `7722e4db6b7e2faeb36bc227b1c71cb8efc8a3fa81b619336bad9709155de64d` |
| `/Applications/Anywhere.app/Contents/MacOS/Anywhere` | `7722e4db6b7e2faeb36bc227b1c71cb8efc8a3fa81b619336bad9709155de64d` |
| `build/Anywhere-test.app/Contents/MacOS/Anywhere` | `e3f945281e146fc364b39508b20711c38fa6d1f9510f0a1d31f2cce03a42a56c` |
| `build/Anywhere-preview-macos-arm64.pkg` | `06620cfa50218ff660702ccf3d744a5da80b06d90ec429f11fd5723af2ac38fa` |
| `build/Anywhere-preview-macos-arm64.dmg` | `9183ba25d247525b347bfca94e3913efa82d6ef7c88ca38965bad445b63395d5` |
| `build/Anywhere-test-macos-arm64.zip` | `d420965b539e2895efeb6f732cb15176cdbffed3fe522b674402906e33b34a72` |

校验日志：`build/qa-runs/install-hashes.log`、`build/qa-runs/install-codesign.log`、`build/qa-runs/artifacts-sha256-final.log`、`build/qa-runs/environment-release-final.log`、`build/qa-runs/self-test.log`。

## 3. 环境、权限与夹具

- 主机：macOS 27.3（Build 26C62），Darwin 27.3.0，arm64；单主屏 5120×2880（UI 2560×1440 @ 60 Hz）。
- 测试输入：自动化执行期间切换到 `com.apple.keylayout.ABC` 以满足 ASCII 布局要求；测试结束后已恢复系统原输入源 `com.bytedance.inputmethod.doubaoime.pinyin`，并恢复测试前的系统剪贴板（不记录其内容）。真实中文拼音 IME 组词未在本轮覆盖。
- 桌面权限（`run.py doctor`）：`interactive=true`、`accessibility=true`、`screen_capture=true`、`post_events=true`、`vision_calibration=true`；切换到 ABC 时 `ascii_layout=true`。
- 本机相关应用：已安装并可见 IntelliJ IDEA、Cursor、Obsidian、Google Chrome、Microsoft Edge、Safari；应用历史 18 个来源中仅 IntelliJ IDEA、Cursor、Obsidian 已安装（其余 15 个未安装）。
- 夹具：`build/qa-runs/20261223-fixtures`（由 `scripts/test-package/fixtures.py --count 160` 生成）；manifest 记录 166 个生成文件，目录内共 197 个文件，含 160 个分页文件、`files/nested/deeper/report.md`、`.hidden-fixture.txt`、Unicode/长文件名与合成 Git 仓库。
- 隔离数据目录：`build/qa-runs/manual-installed/data` 与 `build/qa-runs/manual-installed/plugins`；自动化各场景使用独立临时数据目录。

## 4. 自动化与工程门禁结果

| 检查 | 结果 | 证据 / 说明 |
| --- | --- | --- |
| `scripts/check-gpui.sh` | Pass（exit 0） | GPUI 454 tests passed，0 failed；Clippy/资源/本地化/plist 检查通过；日志 `build/qa-runs/check-gpui.log` |
| `python3 scripts/check-code-style.py` | Pass（exit 0，最终状态） | web/python/native/swift/shell 全部通过；日志 `build/qa-runs/check-code-style-final.log` |
| `scripts/check.sh` | Pass（exit 0，最终状态） | 19 个 Rust 测试套件合计 1359 passed / 6 ignored / 0 failed（含 Core 514 passed+1 ignored、MVP 196 passed+4 ignored、GPUI 454 passed）；脚本测试、文档、生成物、SDK/示例、QuickJS conformance、架构检查全部通过；日志 `build/qa-runs/check-final.log` |
| 脚本单测 | Pass（8 tests OK） | `python3 -m unittest discover -s scripts/tests -p test_desktop_acceptance.py`；日志 `build/qa-runs/unit-desktop-final.log` |
| `scripts/check-macos-menu.sh` | Pass（exit 0） | 菜单/剪贴板/身份/自动化/资源/Spotlight/应用启动等原生测试通过；日志 `build/qa-runs/check-macos-menu-final.log` |
| `python3 scripts/check-docs.py` | Pass | `Documentation OK: 27 Markdown files, 102 local links; project files and licenses present`；日志 `build/qa-runs/check-docs-final.log` |
| `git diff --check` | Pass（exit 0） | 空白/冲突标记检查通过；日志 `build/qa-runs/git-diff-check-final.log` |
| 测试包自检 | Pass | `ok=true`，version 0.15.1 / build 5 / arm64 / 6 项 QA feature；日志 `build/qa-runs/self-test.log` |
| 脚本化桌面验收 `run.py run --all` | Pass（4/4，exit 0） | 最终报告 `build/desktop-acceptance-vz19j01p/report.json`：ENV-001、ENV-002、LCH-003、SET-001 全部 Pass；日志 `build/qa-runs/desktop-run-final4-20261223.log` |

说明：桌面验收脚本的 4 个场景是仓库既有自动化入口，其中脚本名 `LCH-003` 实际验证“全局热键唤醒+真实按键+OCR”，`SET-001` 验证“七类设置页面专属控件”，并不自动覆盖文档同号用例的所有步骤；完整逐条结果见第 6 节。本轮还修复了执行器在 macOS 27 上的可观察性问题（LaunchServices 注册、长驻进程实时焦点窗口、GPUI 搜索框 AX 文本字段回退、debug 日志采集、设置分类按页面专属控件确认），并重新打包测试包。

## 5. 实机手工/混合验证记录

### 5.1 Launcher、状态栏与全局热键

- 隔离环境启动安装版 `/Applications/Anywhere.app`；状态栏 AX 菜单转储确认 5 个入口：当前应用 ⌃⌥Space、全局搜索 ⌥Space、运行中的任务…、设置…、退出 Anywhere；启动日志显示辅助应用激活策略 `NSApplicationActivationPolicy(1)`。
- Option+Space 可唤醒 Launcher 并聚焦搜索框；自动化脚本发送真实 key down/up 后 OCR 匹配 `qaocr`，验证窗口获得键盘输入。状态栏“设置…”可打开设置窗口；自动脚本七类页面全部通过。
- 从 Launcher 搜索 `JSON Workspace` 可打开原生 JSON 工作台；搜索“应用历史”可看到 Cursor 最近项目与文件、IDEA 最近项目、Obsidian 最近仓库等动作。

### 5.2 JSON Workspace（内置原生工作台）

- 空白入口可手输；粘贴含大整数 `900719925474099312345`、指数 `1e9999`、重复键 `n`、转义 `\u0041` 的 JSON 后，格式化保留全部原样。
- JavaScript 模式输入 `.users[1].name` 出现精度保护提示：`JavaScript would lose numeric precision. Use JSONPath for this document.`；切到 JSONPath 后输出 `"林"`，点击“复制结果”后系统剪贴板为 `"林"`。
- “在独立窗口打开”产生新窗口 `JSON 工作台`（ID 前缀 `dev.anywhere.window.tool...`）；观察到草稿保留、右侧输出为空（独立会话）。CUA 对独立窗口 `super+w` 出现 timeout，未确认是产品行为还是 CUA 限制，未判缺陷。

### 5.3 Settings、目录授权与文件搜索 / Quick Look

- 7 个分类按钮均可点击（`settings-categories.log`）；最终自动化逐一 AXPress 并核对页面专属控件全部通过。观察到浅色/深色/跟随系统切换与“已保存设置”提示，隔离 `settings.json` 中 `uiTheme=system`。
- Settings → 搜索：初始“文件搜索”与“在全局搜索中显示文件”关闭、隐藏文件关闭、“系统索引”引擎；通过原生目录选择器授权夹具目录后，`settings.json` 记录 `fileSearchEnabled=true` 与 `fileSearchRoots=[.../20261223-fixtures/files]`。
- 从 Launcher 搜索“文件搜索”进入后，查询 `anywhere-page` 显示“找到 160 项”，列表从 `anywhere-page-000.txt` 起；Down 选中后 ⌘Y 打开系统 Quick Look，标题 `anywhere-page-000.txt`、内容 `pagination fixture 000`；Esc 关闭后查询与选择保留。Tab 将类型从“所有类型”切到“文件”。
- 查询 `.hidden-fixture` 为“找到 0 项”（默认隐藏排除生效）；查询 `report` 为“找到 1 项”并显示 `report.md`（`nested/deeper` 路径）；Esc 返回父页/Launcher 并保留父查询“文件搜索”。
- 未确认观察：在文件结果选中后按 ⌘C，系统剪贴板内容未变为报告路径；可能该快捷键不是路径复制绑定或焦点/选择方式不匹配，未按产品缺陷判定。相关 FILE-008 记 Blocked 并保留复现线索。

### 5.4 剪贴板历史与 Clipboard Shelf

- Settings → 剪贴板初始“记录剪贴板历史”关闭，“剪贴板文本”开启；手动开启后复制 4 条合成文本（第 2 条重复一次），隔离库 `clipboard-history.sqlite3` 统计 `clipboard_items=3`、`clipboard_formats=3`、`clipboard_settings=1`（按真实 payload 去重生效）。
- 从 Launcher 搜索“剪贴板历史”进入历史页，列表包含 clipboard 3、当前查询“剪贴板历史”、clipboard 2、clipboard 1；Down 选中 clipboard 1 后 Return，系统剪贴板恢复为 `Anywhere QA clipboard 1 — 中文 🚀`。⌘K 菜单可见“复制 / 预览 / 删除此记录 / 刷新”。
- 从 Launcher 打开“剪贴板悬浮窗”出现独立窗口 `Clipboard Shelf`（ID `dev.anywhere.window.clipboard-shelf`）；⌘3 复制第三条后 `pbpaste` 为 `Anywhere QA clipboard 3`；⌘Shift+Backspace 显示删除确认“取消 / 删除此记录”，Esc 取消，⌘W 关闭 Shelf。

### 5.5 原生插件（Text Transform）

- 从原生插件管理页选择 `build/native-examples/dev.example.native-text-transform.awplugin` 导入；审查页显示 `安装 Text Transform?`、ID `dev.example.native-text-transform`、版本 `0.1.0`、摘要 `a1b5fe4e4faaf8bc`、1 条命令、1 工作台命令/0 后台/0 识别器、权限“选中的上下文：core.text”“写入剪贴板文本”、本地处理提示。
- 点击“批准并安装”后列表出现 `Text Transform 0.1.0 · 2 权限`；隔离数据 `data/native-packages/a1b5fe4e.../package.awplugin` 与 `receipts.json`（enabled=true）落盘。
- 点击“立即打开”进入双栏工作台（预填剪贴板文本 `Anywhere QA clipboard 3`）；大写命令输出 `ANYWHERE QA CLIPBOARD 3`，点“复制结果”显示“已复制”且剪贴板一致；切小写立即输出 `anywhere qa clipboard 3`。Launcher 出现“文本转换”动作（Help: `剪贴板 · Text Transform · 23 characters`）。

### 5.6 Web 工具（Text Pad）

- Web 工具页初始为空态“尚未安装 Web 工具。”；导入 `build/web-examples/dev.example.text-pad.awplugin` 后审查页显示 `安装 Text Pad?`、`dev.example.text-pad · 1.1.1`、摘要 `b74a6ea4dc5e549f`、1 条命令、权限“选中的上下文：core.text”“读取启动器搜索内容”、本地处理提示；批准后列表出现 `Text Pad 1.1.1 · 2 权限`。
- 点击“立即打开”加载真实 WebView：标题 `Text Pad`，显示计数 `0 characters` 与占位符 `Write something…`；通过系统键盘输入真实文本后计数依次变为 `3 characters`、`21 characters`（AppleScript `keystroke` 对中文输入只提交了 ASCII 部分，属自动化输入限制，不判产品问题；界面文本可见 `zzz WebView-QA-aa-ABC`）。Escape 返回 Launcher。未完成清空、隐藏保留、独立窗口、卸载清理。

### 5.7 未确认观察与未覆盖范围

- 确认产品 Fail 项：**0 项**。上述文件搜索 ⌘C、独立 JSON 窗口 super+w timeout 均为未确认观察，未归类为产品缺陷。
- 重大未覆盖：165 条中仅 9 条完整通过；真实中文 IME 组词、VoiceOver、多屏/缩放、权限拒绝与运行中撤销、8 h 长稳、性能采样与全部数值限额边界、浏览器 Tabs/Bookmarks/History、Git/DEV/TASK、应用历史 18 来源真实打开、恶意包与越权测试、Windows 实机均未完成。

## 6. 165 条基础用例逐项结果

状态定义遵循用例文档：Pass/Fail 需有本轮证据；Blocked 表示缺少条件、未执行或只完成部分步骤；N/A 仅用于明确不适用。未执行项统一记为 Blocked 并在原因中注明，不记为空/Pending，也不写成通过。

| 状态 | 数量 |
| --- | --- |
| Pass | 9 |
| Fail | 0 |
| Blocked | 156 |
| N/A | 0 |
| 合计 | 165 |

### 6.1 ENV：身份、启动、权限与隔离（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| ENV-001 | Pass | 脚本启动验证包、使用隔离数据/插件目录、生成 usage.sqlite3、按 PID 关闭并执行 PRAGMA quick_check=ok（run desktop-acceptance-vz19j01p）。 |
| ENV-002 | Pass | AX 观察到状态栏五项入口与快捷键；从状态栏打开 Universal Search 后真实按键注入+OCR 匹配通过；辅助应用激活策略（无 Dock 常驻）。 |
| ENV-003 | Blocked | 未执行相对路径、含 ..、根路径、不可创建路径启动的负例。 |
| ENV-004 | Blocked | 未执行已运行实例再次 open/Finder 打开的单实例复用验证。 |
| ENV-005 | Blocked | 未执行辅助功能/屏幕录制/自动化权限允许、拒绝、撤销、重启矩阵。 |
| ENV-006 | Blocked | 已观察到数据写入隔离目录（manual-installed/data 下 settings/usage/clipboard/native-packages 等）；未对个人数据目录做前后对照。 |
| ENV-007 | Blocked | 单实例关闭后 SQLite quick_check 通过；未验证受管任务、helper、Quick Look/Web 表面全部清理。 |
| ENV-008 | Blocked | 已备份旧 App 并以同 Bundle ID 替换安装、fresh data 启动成功；未用旧隔离数据验证升级迁移。 |

### 6.2 LCH：Launcher、导航、Scope 与窗口保留（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| LCH-001 | Blocked | 已观察 Option+Space 全局热键唤醒并获得键盘输入（脚本 OCR 通过）；未按文档构造 ⌃⌥Space 当前应用目标冻结与选区场景。 |
| LCH-002 | Blocked | Option+Space 在系统剪贴板非空时打开空白全局查询（脚本等待空输入通过）；未构造外部应用选区场景。 |
| LCH-003 | Blocked | AX 菜单转储确认当前应用/全局搜索/运行中的任务/设置/退出五项与快捷键；已分别到达全局搜索与设置；未逐项点击运行中的任务与退出菜单项。 |
| LCH-004 | Blocked | 未执行 Launcher Tab/Shift+Tab Scope 切换矩阵。 |
| LCH-005 | Blocked | 未执行 ⌘Enter 根导航打开、切换、Esc 取消流程。 |
| LCH-006 | Blocked | 已观察文件搜索 Esc 返回 Launcher 且保留父查询、Web 工具 Esc 返回 Launcher；未按用例逐层验证所有菜单/预览/空根隐藏链。 |
| LCH-007 | Blocked | 未执行失焦 5 s/14 s/16 s 隐藏保留与超期会话隔离测试。 |
| LCH-008 | Blocked | 未执行快速改词到零命中后旧选择/旧候选不复活测试。 |

### 6.3 KEY：物理键盘、IME、焦点与编辑（6 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| KEY-001 | Blocked | 未执行对应物理键盘/IME/焦点场景（本轮自动化使用 ABC/US，未进行真实中文拼音 IME 组词）。 |
| KEY-002 | Blocked | 未执行对应物理键盘/IME/焦点场景（本轮自动化使用 ABC/US，未进行真实中文拼音 IME 组词）。 |
| KEY-003 | Blocked | 未执行对应物理键盘/IME/焦点场景（本轮自动化使用 ABC/US，未进行真实中文拼音 IME 组词）。 |
| KEY-004 | Blocked | 未执行对应物理键盘/IME/焦点场景（本轮自动化使用 ABC/US，未进行真实中文拼音 IME 组词）。 |
| KEY-005 | Blocked | 未执行对应物理键盘/IME/焦点场景（本轮自动化使用 ABC/US，未进行真实中文拼音 IME 组词）。 |
| KEY-006 | Blocked | 未执行对应物理键盘/IME/焦点场景（本轮自动化使用 ABC/US，未进行真实中文拼音 IME 组词）。 |

### 6.4 CTX：上下文采集与对象语义（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| CTX-001 | Blocked | 未执行 Finder 单文件/多文件/目录/无选中项上下文采集。 |
| CTX-002 | Blocked | 未执行选区与剪贴板优先级/回退对照。 |
| CTX-003 | Blocked | 未执行启动前/启动后剪贴板 15 s 年龄边界。 |
| CTX-004 | Blocked | 未执行 Safari/Chrome/Edge 当前页面 URL 上下文。 |
| CTX-005 | Blocked | 未执行文件/目录/workspace/多根/remote 对象语义与复制路径矩阵。 |
| CTX-006 | Blocked | 未执行危险/非法输入不展开、不猜测的负例。 |
| CTX-007 | Blocked | JSON 工作台已通过名称入口手工打开，未验证编辑器选中严格 JSON 后进入上下文动作。 |
| CTX-008 | Blocked | 未插入唯一标记并审计 Usage/日志/配置正文泄露。 |

### 6.5 APP / MENU：应用索引与当前应用菜单（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| APP-001 | Blocked | 未执行对应应用索引/别名/排除/过期候选场景。 |
| APP-002 | Blocked | 未执行对应应用索引/别名/排除/过期候选场景。 |
| APP-003 | Blocked | 未执行对应应用索引/别名/排除/过期候选场景。 |
| APP-004 | Blocked | 未执行对应应用索引/别名/排除/过期候选场景。 |
| MENU-001 | Blocked | 未执行对应当前应用菜单采集/浏览/执行/权限撤销场景。 |
| MENU-002 | Blocked | 未执行对应当前应用菜单采集/浏览/执行/权限撤销场景。 |
| MENU-003 | Blocked | 未执行对应当前应用菜单采集/浏览/执行/权限撤销场景。 |
| MENU-004 | Blocked | 未执行对应当前应用菜单采集/浏览/执行/权限撤销场景。 |

### 6.6 ACT：URL、文件对象动作、复制与 Usage（7 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| ACT-001 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |
| ACT-002 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |
| ACT-003 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |
| ACT-004 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |
| ACT-005 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |
| ACT-006 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |
| ACT-007 | Blocked | 未执行对应 URL、文件对象动作、复制反馈或 Usage/历史分离场景。 |

### 6.7 FILE：文件搜索、引擎、授权与对象动作（10 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| FILE-001 | Blocked | 已从 Launcher 搜索“文件搜索”进入并检索，Esc 返回 Launcher 保留父查询；未验证普通名称搜索不隐式扫描及父级选择恢复。 |
| FILE-002 | Blocked | 已观察默认关闭文件搜索与“在全局搜索中显示文件”；通过系统目录选择器授权 F1 root 后可检索 160 条；未做未授权/Home 回退负例。 |
| FILE-003 | Blocked | 未切换 System Index/Ripgrep/Combined/Direct Scan，也未模拟 rg 缺失降级。 |
| FILE-004 | Blocked | 已验证查询 anywhere-page 找到 160 项、report 找到 report.md、.hidden-fixture 为 0（隐藏文件默认排除）；未验证多词/大小写/中文/拼音/node_modules 排除。 |
| FILE-005 | Blocked | 已观察 Tab 将类型从“所有类型”切到“文件”；未验证全部 10 个类型过滤及计数。 |
| FILE-006 | Blocked | 已观察 Down 选中首项与 Quick Look；未验证直接 Enter 默认无选择不打开旧对象。 |
| FILE-007 | Blocked | 显示 160 项并从 anywhere-page-000.txt 起；未测试滚动/PageUp/Down 多批加载与加载中改词。 |
| FILE-008 | Blocked | 未确认观察：选中文件结果按 ⌘C 后系统剪贴板未变化（可能非路径复制绑定或焦点问题，未判缺陷）；未执行对象菜单/Reveal/打开动作矩阵。 |
| FILE-009 | Blocked | 未执行 ~/、绝对路径、现状文件、父目录与越界路径语义测试。 |
| FILE-010 | Blocked | 未执行删除/改类型/撤销授权后的旧候选及扫描期间改 roots 测试。 |

### 6.8 PRE：Quick Look 与预览生命周期（5 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| PRE-001 | Blocked | 已对选中文本结果按 ⌘Y 打开系统 Quick Look；未测试未选择/Space/不支持格式。 |
| PRE-002 | Blocked | 仅预览了文本文件 anywhere-page-000.txt（内容 pagination fixture 000）；未覆盖中文文本、图片、PDF、未知二进制。 |
| PRE-003 | Blocked | Esc 关闭 Quick Look 后查询与选择保留已验证；未覆盖 Space/⌘Y/系统关闭按钮及后续导航。 |
| PRE-004 | Blocked | 未执行预览目标删除/替换/改查询/迟到回调测试。 |
| PRE-005 | Blocked | 未执行预览中切外部应用/隐藏/打开设置/工具页的清理测试。 |

### 6.9 CLIP：剪贴板历史与存储策略（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| CLIP-001 | Blocked | 观察到全新隔离库默认录制关闭、手动开启后仅写入新复制的 3 条，历史中未见更早剪贴板内容（部分）；未在历史页/Shelf 未开启时执行外部复制对照。 |
| CLIP-002 | Blocked | 仅验证文本类型；未测试 URL、图片、文件引用及 All/Text/Images/Files 过滤。 |
| CLIP-003 | Blocked | 历史页列表、选择与 Return 恢复系统剪贴板已验证；未测试按标题/内容搜索、双击/行内复制。 |
| CLIP-004 | Blocked | 4 次复制含 1 条重复，隔离库 clipboard_items=3、clipboard_formats=3，已验证真实 payload 去重；未测试大小写差异、快速改词、空态刷新。 |
| CLIP-005 | Blocked | 未测试历史页查询编辑时裸 Backspace/Delete 与确认框刷新/改选绑定。 |
| CLIP-006 | Blocked | 未测试暂停 5/15/60 分钟、保留期、清空确认与系统剪贴板不受影响。 |
| CLIP-007 | Blocked | 已观察到 clipboard-history.sqlite3 持久化；未验证退出重启后历史保留、正文不外溢日志/Usage、写入失败恢复。 |
| CLIP-008 | Blocked | Shelf 中 ⌘3 复制第三条成功且 pbpaste 精确匹配；未测试 Enter/⌘Enter 粘贴回原应用、无效数字、过滤结果范围。 |

### 6.10 SHELF：独立悬浮窗（6 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| SHELF-001 | Blocked | 已通过 Launcher 打开 Clipboard Shelf 独立窗口并以 ⌘W 关闭；未测试重复触发复用、最小化恢复、单实例。 |
| SHELF-002 | Blocked | 截图观察到单屏悬浮窗位于右下附近；未测量 360×360/480×520 尺寸与边界。 |
| SHELF-003 | Blocked | 未测试 Shelf 搜索、筛选、方向键/PageUp/PageDown、⌘F/⌘R。 |
| SHELF-004 | Blocked | 未测试 Shelf 点击/Enter/⌘Enter 复制并粘贴回原目标编辑器。 |
| SHELF-005 | Blocked | ⌘Shift+Backspace 删除确认（取消/删除此记录）与 Esc 取消已验证；未覆盖右键/⌘K 全菜单、预览、复制并返回、刷新。 |
| SHELF-006 | Blocked | 未测试 Shelf 失焦保持、Launcher 唤醒、关闭清理预览与快速切窗竞态。 |

### 6.11 SET：设置七类、草稿与系统效果（10 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| SET-001 | Pass | 脚本逐一 AXPress 七个分类并等待各页专属控件（Open at login、Add action shortcut、Finder selection、File Search、Record clipboard history、All sources、Saved Directories）出现，七类全部通过；手工逐类点击日志 settings-categories.log。 |
| SET-002 | Blocked | 已观察全新数据目录默认：文件搜索/在全局搜索显示文件/隐藏文件/剪贴板历史录制关闭，剪贴板文本开启，Features 多项开启；未逐项对照源码默认与旧包隔离。 |
| SET-003 | Blocked | 未验证分类切换草稿保留及关闭时继续编辑/放弃/保存。 |
| SET-004 | Blocked | 已观察设置写入隔离 settings.json（fileSearchEnabled、fileSearchRoots、uiTheme 等）；未执行保存失败重试与多项设置重启复核。 |
| SET-005 | Blocked | 已切换浅色/深色/跟随系统并观察到界面和 uiTheme=system 保存；未测试阅读字号三档及系统主题变化同步。 |
| SET-006 | Blocked | 观察到启动状态菜单文案从 En 更新为当前语言 Zh；未执行手动切换 System/中文/English、重启与全窗口文案核对。 |
| SET-007 | Blocked | 未测试 Context 来源开关（访达选中项、选中文本、浏览器当前页面）对唤醒的影响。 |
| SET-008 | Blocked | 已验证目录授权添加、root 持久化、隐藏文件默认排除；未测试 8 roots/32 排除名、非法路径、首页文件、引擎切换。 |
| SET-009 | Blocked | 已验证剪贴板历史录制开关默认与开启及设置字段；未测试自动填入、保留期、暂停、清空确认、重启。 |
| SET-010 | Blocked | 观察到应用历史来源卡片与自动/开关状态（含 Cursor/IntelliJ IDEA/Obsidian 等）；未测试过滤、自定义路径、停用、安装副本选择、保存重启。 |

### 6.12 HOT：快捷键录制、分派与兼容（5 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| HOT-001 | Blocked | 日志确认默认 ⌃⌥Space 与 ⌥Space 注册；未修改快捷键验证新旧键切换、菜单标签与重启保留。 |
| HOT-002 | Blocked | 未执行对应快捷键校验/录制/作用域/旧配置迁移场景。 |
| HOT-003 | Blocked | 未执行对应快捷键校验/录制/作用域/旧配置迁移场景。 |
| HOT-004 | Blocked | 未执行对应快捷键校验/录制/作用域/旧配置迁移场景。 |
| HOT-005 | Blocked | 未执行对应快捷键校验/录制/作用域/旧配置迁移场景。 |

### 6.13 HIST：应用历史、来源与目标权威（7 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| HIST-001 | Blocked | Launcher 搜索“应用历史”出现 Cursor 最近项目与文件、IDEA 最近项目、Obsidian 最近仓库动作；未进入最近项目或核对完整筛选/空态。 |
| HIST-002 | Blocked | 未执行对应应用历史配置/合成来源解析/目标打开/过期目标/恶意输入场景。 |
| HIST-003 | Blocked | 未执行对应应用历史配置/合成来源解析/目标打开/过期目标/恶意输入场景。 |
| HIST-004 | Blocked | 未执行对应应用历史配置/合成来源解析/目标打开/过期目标/恶意输入场景。 |
| HIST-005 | Blocked | 未执行对应应用历史配置/合成来源解析/目标打开/过期目标/恶意输入场景。 |
| HIST-006 | Blocked | 本机 18 来源中仅 IntelliJ IDEA、Cursor、Obsidian 已安装且未执行真实记录打开；其余 15 个未安装；详见第 7 节矩阵。 |
| HIST-007 | Blocked | 未执行对应应用历史配置/合成来源解析/目标打开/过期目标/恶意输入场景。 |

### 6.14 BRW：浏览器工作台与浏览器上下文（6 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| BRW-001 | Blocked | Features 页观察 Chrome/Edge 工作台及 Browser Workbench 开关为 on；未打开工作台核对 Profile/标签。 |
| BRW-002 | Blocked | 未执行对应浏览器 Tabs/Bookmarks/History/权限/当前页上下文场景。 |
| BRW-003 | Blocked | 未执行对应浏览器 Tabs/Bookmarks/History/权限/当前页上下文场景。 |
| BRW-004 | Blocked | 未执行对应浏览器 Tabs/Bookmarks/History/权限/当前页上下文场景。 |
| BRW-005 | Blocked | 未执行对应浏览器 Tabs/Bookmarks/History/权限/当前页上下文场景。 |
| BRW-006 | Blocked | 未执行对应浏览器 Tabs/Bookmarks/History/权限/当前页上下文场景。 |

### 6.15 GIT：仓库识别与只读 Git 动作（5 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| GIT-001 | Blocked | 未执行对应 Git 仓库识别/只读报告/复制/歧义/过期候选场景。 |
| GIT-002 | Blocked | 未执行对应 Git 仓库识别/只读报告/复制/歧义/过期候选场景。 |
| GIT-003 | Blocked | 未执行对应 Git 仓库识别/只读报告/复制/歧义/过期候选场景。 |
| GIT-004 | Blocked | 未执行对应 Git 仓库识别/只读报告/复制/歧义/过期候选场景。 |
| GIT-005 | Blocked | 未执行对应 Git 仓库识别/只读报告/复制/歧义/过期候选场景。 |

### 6.16 DEV：项目识别、构建动作与收藏目录（7 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| DEV-001 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |
| DEV-002 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |
| DEV-003 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |
| DEV-004 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |
| DEV-005 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |
| DEV-006 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |
| DEV-007 | Blocked | 未执行对应 Cargo/Maven/Gradle/Node/Spring Boot/Saved Directory/损坏元数据场景。 |

### 6.17 TASK：后台进程与 Running Tasks（6 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| TASK-001 | Blocked | 未执行对应 Running Tasks 生命周期/输出/停止/筛选/限额场景。 |
| TASK-002 | Blocked | 未执行对应 Running Tasks 生命周期/输出/停止/筛选/限额场景。 |
| TASK-003 | Blocked | 未执行对应 Running Tasks 生命周期/输出/停止/筛选/限额场景。 |
| TASK-004 | Blocked | 未执行对应 Running Tasks 生命周期/输出/停止/筛选/限额场景。 |
| TASK-005 | Blocked | 未执行对应 Running Tasks 生命周期/输出/停止/筛选/限额场景。 |
| TASK-006 | Blocked | 未执行对应 Running Tasks 生命周期/输出/停止/筛选/限额场景。 |

### 6.18 PKG：原生/Web 包管理、批准与撤销（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| PKG-001 | Blocked | 管理页观察到内置 JSON Workspace 0.8.0（3 权限，启用）；未执行导入同 ID 示例包并验证批准前命令不可用。 |
| PKG-002 | Blocked | 已从 Web 工具导入 Text Pad 并查看审查页（名称/1.1.1/摘要 b74a6ea4dc5e549f/两条权限），随后批准安装成功；未执行先取消再批准。 |
| PKG-003 | Blocked | 已观察到安装 receipt enabled=true 落盘（隔离 data/native-packages/receipts.json）；未测试禁用/启用/重启/同 ID 新版本重新审查。 |
| PKG-004 | Blocked | 未执行对应卸载重装/恶意包/多入口/篡改同 ID 副本场景。 |
| PKG-005 | Blocked | 未执行对应卸载重装/恶意包/多入口/篡改同 ID 副本场景。 |
| PKG-006 | Blocked | 已切换原生插件/Web 工具双页签并观察到导入、立即打开、更多操作；未测试取消/刷新/连点/卸载确认。 |
| PKG-007 | Blocked | 未执行对应卸载重装/恶意包/多入口/篡改同 ID 副本场景。 |
| PKG-008 | Blocked | 未执行对应卸载重装/恶意包/多入口/篡改同 ID 副本场景。 |

### 6.19 NATIVE：原生工作台与内置 JSON Workspace（8 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| NATIVE-001 | Blocked | 已通过 Launcher 名称入口打开空白 JSON 工作台并输入/粘贴合法 JSON；未验证编辑器选中合法 JSON 的 Context 自动匹配及标量/非法 JSON 负例。 |
| NATIVE-002 | Blocked | 已验证大整数 900719925474099312345、指数 1e9999、重复键 n、\u0041 转义原样保留，且 JSONPath 结果 "林" 可复制到剪贴板；未逐一执行 Copy Formatted/Minified/Escaped 三命令。 |
| NATIVE-003 | Blocked | JavaScript 模式输入 .users[1].name 出现精度保护错误 `JavaScript would lose numeric precision. Use JSONPath for this document.`，切 JSONPath 输出 `"林"`；未测试空公式/数组/过滤/missing/空数组/Ctrl+Tab。 |
| NATIVE-004 | Blocked | 未测试长/多行 JSON、滚动选区、高亮降级。 |
| NATIVE-005 | Blocked | 未测试真实中文 IME 组词/取消/提交、非法 JSON 修正与 300 ms 防抖旧结果失效。 |
| NATIVE-006 | Pass | 导入并审查/批准 native-text-transform 0.1.0（摘要 a1b5fe4e4faaf8bc；1 工作台命令、0 后台、0 识别器；权限 core.text 与写剪贴板）；工作台双栏预填 Anywhere QA clipboard 3，大写输出 ANYWHERE QA CLIPBOARD 3，复制结果后剪贴板一致且显示“已复制”，切小写输出 anywhere qa clipboard 3；Launcher 出现“文本转换”动作；无 WebView 依赖。 |
| NATIVE-007 | Blocked | 未执行恶意原生包/越权能力/伪造 TextHandle 测试。 |
| NATIVE-008 | Blocked | 已打开独立工具窗口（JSON 工作台，dev.anywhere.window.tool…，草稿保留、输出为独立空会话）；未测试主题/语言同步、隐藏 >15 s 与关闭清理；CUA super+w timeout 未确认。 |

### 6.20 WEB：WebView、后台任务、原生列表与文件能力（7 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| WEB-001 | Blocked | 导入/审查/批准 Text Pad 1.1.1（摘要 b74a6ea4dc5e549f；权限 core.text 与读取启动器搜索内容）；WebView 首帧显示 Write something…/0 characters，真实键盘输入后计数更新 3→21 characters，Esc 返回 Launcher；未测试清空与选区/剪贴板重开不误填。 |
| WEB-002 | Blocked | Issue Link 未导入/未测试 url.open 确认与取消。 |
| WEB-003 | Blocked | JSON Summary 未导入/未测试后台 resolver。 |
| WEB-004 | Blocked | Quick Snippets 未导入/未测试 WebList。 |
| WEB-005 | Blocked | Selected CSV 未导入/未测试单文件句柄与预览。 |
| WEB-006 | Blocked | 未执行缺权限/越权 Web 包测试。 |
| WEB-007 | Blocked | 已观察 Web 工具 Esc 返回与页面关闭日志；未测试重载、隐藏 <15/>15 s、独立窗口、主题/语言、卸载清理与旧 IPC。 |

### 6.21 UI：布局、外观、本地化、可访问性与多窗口（7 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| UI-001 | Blocked | 未系统测量空态/3/5/7 行/长标题/路径/查询与 Scope 溢出。 |
| UI-002 | Blocked | 已观察浅色/深色界面与深色材质日志；未覆盖跟随系统/纯色背景/Reduce Transparency/Increase Contrast 全窗口矩阵。 |
| UI-003 | Blocked | 观察到启动菜单 En→Zh 与部分中文界面；未逐页做中英文切换与溢出检查。 |
| UI-004 | Blocked | 已观察剪贴板历史 ⌘K 菜单（复制/预览/删除此记录/刷新）与删除确认框；未测试全应用浮层/点击穿透/Esc/焦点恢复。 |
| UI-005 | Blocked | 未开启 VoiceOver 测试可访问性遍历。 |
| UI-006 | Blocked | 仅单屏 5K（UI 2560×1440），未测试小可用区域/缩放/多屏/Space 切换。 |
| UI-007 | Blocked | 观察到部分空态/选中/已复制/确认框状态；未逐项核对全部交互状态。 |

### 6.22 PERF：性能、内存与资源趋势（4 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| PERF-001 | Blocked | 未执行对应采样/压力/长稳/资源回收测试。 |
| PERF-002 | Blocked | 未执行对应采样/压力/长稳/资源回收测试。 |
| PERF-003 | Blocked | 未执行对应采样/压力/长稳/资源回收测试。 |
| PERF-004 | Blocked | 未执行对应采样/压力/长稳/资源回收测试。 |

### 6.23 REL：工程门禁、打包、安装与发行边界（7 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| REL-001 | Pass | scripts/check-gpui.sh 退出 0（GPUI 454 passed；Clippy/资源/plist 通过）；python3 scripts/check-code-style.py 最终退出 0。 |
| REL-002 | Pass | scripts/check.sh 最终退出 0（19 个测试套件合计 1359 passed / 6 ignored / 0 failed，含脚本测试、文档、本地化/生成物、SDK/示例、QuickJS conformance、架构检查）；git diff --check 退出 0。 |
| REL-003 | Pass | scripts/package-macos-test.sh build/Anywhere.app 退出 0；测试包 self_test.py 返回 ok=true（0.15.1/build 5/arm64）；测试 ZIP SHA-256 d420965b539e2895efeb6f732cb15176cdbffed3fe522b674402906e33b34a72。 |
| REL-004 | Pass | 开发预览 PKG/DMG 已生成且 SHA-256 与 .sha256 一致（PKG 06620cfa…、DMG 9183ba25…）；hdiutil verify 校验 VALID；已从 DMG 安装到 /Applications/Anywhere.app（0.15.1/build 5/arm64）。PKG 无签名，DMG 为本地开发签名，非公证预览。 |
| REL-005 | Pass | 安装版主程序 SHA-256 7722e4db… 与 build/Anywhere.app 一致；codesign --verify --deep --strict 通过；Bundle ID dev.anywhere.launcher，版本 0.15.1/build 5，arm64，LSMinimumSystemVersion 15.0；otool 无本机 target 路径依赖。 |
| REL-006 | Blocked | 未保留旧隔离数据做同 Bundle ID 升级迁移并核对设置/Usage/历史/插件批准。 |
| REL-007 | Blocked | 仅本地签名 Anywhere Local Code Signing（TeamIdentifier 未设置，codesign flags=0x0）；没有公证票据（stapler validate 无票据），spctl 评估 rejected，PKG 无签名；不满足正式发行条件，Windows 未测试。 |

### 6.24 RACE：跨模块竞态与清理（4 条）

| 用例 ID | 结果 | 本轮证据 / Blocked 原因 |
| --- | --- | --- |
| RACE-001 | Blocked | 未执行对应异步竞态/旧候选/旧 IPC 清理测试。 |
| RACE-002 | Blocked | 未执行对应异步竞态/旧候选/旧 IPC 清理测试。 |
| RACE-003 | Blocked | 未执行对应异步竞态/旧候选/旧 IPC 清理测试。 |
| RACE-004 | Blocked | 未执行对应异步竞态/旧候选/旧 IPC 清理测试。 |

## 7. 18 个应用历史来源矩阵

| 参数 ID / source.id | 应用 / 家族 | 合成解析 | 实机打开 | 说明 |
| --- | --- | --- | --- | --- |
| SRC-01 / idea | IntelliJ IDEA / XML | Blocked | Blocked | 已安装；Settings 显示来源卡片，未执行合成解析与真实记录打开 |
| SRC-02 / pycharm | PyCharm / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-03 / webstorm | WebStorm / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-04 / goland | GoLand / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-05 / clion | CLion / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-06 / phpstorm | PhpStorm / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-07 / rubymine | RubyMine / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-08 / datagrip | DataGrip / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-09 / rustrover | RustRover / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-10 / rider | Rider / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-11 / android_studio | Android Studio / IDEA XML | Blocked | Blocked | 未安装，未执行 |
| SRC-12 / vscode | Visual Studio Code / SQLite | Blocked | Blocked | 未安装，未执行 |
| SRC-13 / vscode_insiders | VS Code Insiders / vscode | Blocked | Blocked | 未安装，未执行 |
| SRC-14 / cursor | Cursor / vscode | Blocked | Blocked | 已安装；Launcher 出现“Cursor 最近项目与文件”动作，未执行合成解析与真实记录打开 |
| SRC-15 / windsurf | Windsurf / vscode | Blocked | Blocked | 未安装，未执行 |
| SRC-16 / vscodium | VSCodium / vscode | Blocked | Blocked | 未安装，未执行 |
| SRC-17 / sublime | Sublime Text / JSON | Blocked | Blocked | 未安装，未执行 |
| SRC-18 / obsidian | Obsidian / JSON | Blocked | Blocked | 已安装；Launcher 出现“Obsidian 最近仓库”动作，未执行合成解析与真实记录打开 |

## 8. 插件与关键动作覆盖矩阵

| 示例包 | 结果 | 本轮证据 / 未覆盖 |
| --- | --- | --- |
| JSON Workspace 0.8.0（内置原生） | Blocked（部分验证） | 名称入口、空白编辑、大整数/指数/重复键/转义保留、JavaScript 精度错误、JSONPath 查询与结果复制、独立窗口打开已验证；三个后台复制命令、IME、长文档、跨窗口完整生命周期未测 |
| native-text-transform 0.1.0 | Pass | 导入审查/批准、双栏工作台、大小写转换、复制结果、receipts 持久化、Launcher 动作已验证（NATIVE-006） |
| Text Pad 1.1.1 | Blocked（部分验证） | 导入审查/批准、真实 WebView 渲染、真实键盘输入与字符计数、Esc 返回已验证；清空、上下文不误填、隐藏/独立窗口/卸载未测 |
| Issue Link | Blocked | 未导入/未执行 |
| JSON Summary | Blocked | 未导入/未执行 |
| Quick Snippets | Blocked | 未导入/未执行 |
| Selected CSV | Blocked | 未导入/未执行 |

## 9. 已确认缺陷、Blocked 汇总与恢复条件

- **已确认 Product Failure：0 项**；无本轮可提交的最小复现产品缺陷。
- **Blocked 的主要原因**：
  - 未执行/时间不足：P0/P1 的大部分键盘/IME、上下文、菜单、文件动作、预览边界、剪贴板策略、Shelf 全流程、浏览器/应用历史/Git/DEV/TASK/包管理/竞态/性能与限额边界用例。
  - 设备/软件条件缺失：15/18 应用历史来源未安装；多屏/缩放、Windows 实机、正式 Developer ID/公证发行条件不具备。
  - 只完成部分步骤：文件搜索/Quick Look、剪贴板/Shelf、JSON Workspace、Text Pad、插件管理等已在第 5 节记录部分证据，但不足以按用例整体判 Pass。
- 恢复条件：补齐剩余步骤与负例、安装/准备缺失来源与权限环境、在 Windows 独立执行 Windows 报告；对任何确认 Fail 保留最小复现与修复后复验。

## 10. 最终判定

本轮已**成功打包并安装** Anywhere 0.15.1（build 5，arm64，本地开发签名），工程门禁与仓库脚本化桌面验收（4/4）通过，并在安装版上完成了 Limited 实机手工/混合验证。依据 165 条实机用例基线，本轮完整通过 9 条、确认失败 0 条、Blocked 156 条；因此最终结论为：**已打包安装并完成自动化及部分实机验证，尚未完成全量 165 条实机验收，不能判定为全量通过或正式发行就绪**。
