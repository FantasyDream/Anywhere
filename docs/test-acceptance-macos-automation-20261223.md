# macOS 实机自动化测试报告（阶段一，2026-12-23）

本报告记录第一阶段桌面自动化扩展：把本机可自动执行的 P0/P1 场景批量落入
`scripts/desktop-acceptance/run.py`，并验证一条命令跑完、自动恢复环境与输出报告。

## 结论

- 最终批量运行：`desktop-acceptance-okyq7erf`，**28 Pass / 0 Fail / 0 Blocked / 0 Pending**。
- 被测安装版：`/Applications/Anywhere.app`，`0.15.1 (5)`，arm64，主程序 SHA-256
  `7722e4db6b7e2faeb36bc227b1c71cb8efc8a3fa81b619336bad9709155de64d`。
- 机器可读报告：`build/desktop-acceptance-okyq7erf/report.json`；Markdown 报告：
  `build/desktop-acceptance-okyq7erf/report.md`；运行日志：`build/qa-runs/phase1-all-final.log`。
- 环境恢复：运行前自动保存剪贴板并临时切换到 `com.apple.keylayout.ABC`；运行结束后恢复
  原输入法 `com.bytedance.inputmethod.doubaoime.pinyin` 与原剪贴板（报告记录
  `clipboard_restored=true`、`input_source_restored=true`）。

## 一条命令

```sh
python3 scripts/desktop-acceptance/run.py run --all \
  --app /Applications/Anywhere.app \
  --sha256 7722e4db6b7e2faeb36bc227b1c71cb8efc8a3fa81b619336bad9709155de64d
```

运行前会校验现有 Anywhere 进程、交互桌面、辅助功能、屏幕录制、事件注入与输入法布局；
每次运行把 App 复制到隔离目录，为每个场景创建独立数据/插件目录，不读写个人默认数据目录；
结束时生成 `report.json` 与 `report.md`。

## 阶段一场景结果（28）

| 用例 | 自动化验证范围 | 结果 |
| --- | --- | --- |
| ENV-001 | 隔离启动、PID/可执行身份、隔离 SQLite、正常停止与 `quick_check` | Pass |
| ENV-002 | 状态菜单打开 Universal Search、真实键盘事件与 OCR 可见文本 | Pass |
| ENV-003 | 相对路径、`..`、`/`、不可创建路径的 `ANYWHERE_DATA_DIR` 明确失败且不写个人数据 | Pass |
| ENV-004 | 同 Bundle 再次 `open` 复用单实例与单 PID | Pass |
| ENV-006 | 隔离目录内搜索、设置、原生插件导入；默认个人数据目录文件快照不变 | Pass |
| ENV-007 | 状态菜单退出、进程退出与所有 SQLite `quick_check` | Pass |
| LCH-003 | 默认全局热键唤醒、真实按键注入与 OCR | Pass |
| LCH-006 | Launcher 查询 Esc 先清空再隐藏；工具页 Esc 先清查询再返回父查询 | Pass |
| LCH-008 | 有结果后切零命中，方向键/Enter 不执行旧候选 | Pass |
| SET-001 | Settings 七类页面导航与页面专属控件 | Pass |
| SET-002 | 全新数据目录默认值核对 | Pass |
| SET-007 | Context 三个采集开关关闭/开启并持久化 | Pass |
| CTX-008 | 唯一查询/剪贴板标记不进入日志、设置、Usage 或其他持久化文件 | Pass |
| ACT-002 | 合法 HTTP(S) 对照出现默认浏览器动作；`javascript:`/`data:`/`file:`/`mailto:`/裸域名/含空白 URL 均无外部打开动作 | Pass |
| CLIP-001 | 默认不录制、不补录旧剪贴板；开启后新内容可录 | Pass |
| CLIP-003 | 剪贴板历史按查询过滤、Down 选择不复制、Enter 恢复剪贴板 | Pass |
| CLIP-004 | 相同 payload 去重并更新最新顺序、大小写不同保持独立、快速改词与清空刷新 | Pass |
| CLIP-005 | 裸 Backspace/Forward-Delete 只编辑查询；删除确认取消保留、确认只删目标条目 | Pass |
| CLIP-007 | 重启后历史持久化、系统剪贴板不被改动、标记不泄漏到历史库以外的日志/Usage/设置 | Pass |
| NATIVE-002 | JSON Workspace 大整数/指数/重复键/转义保留；格式化/压缩/转义/查询结果复制 | Pass |
| NATIVE-003 | JSONPath 空公式、missing、空数组、JavaScript 精度保护、Ctrl+Tab 模式恢复与精度安全输出 | Pass |
| NATIVE-006 | 原生 Text Transform 导入/批准、收据、工作台大写/小写与复制 | Pass |
| PKG-002 | Web Text Pad 导入取消不落盘、再次导入批准、收据摘要校验 | Pass |
| FILE-001 | 文件搜索入口、普通查询不隐式扫描、返回保留父查询 | Pass |
| FILE-002 | 未授权不扫描；授权指定 root 后 160 条、root 外文件 0 条 | Pass |
| FILE-004 | 单字符/多词/大小写/标点/中文/拼音、排除 `node_modules`、切换包含隐藏文件 | Pass |
| FILE-005 | Tab 循环类型过滤、计数与查询保持、回到 All | Pass |
| FILE-007 | 160 条分页滚动到 `anywhere-page-159.txt`；分页键后查询保持；改词清除旧批次 | Pass |

## 覆盖边界

- 以上脚本场景验证了对应文档用例的核心可观察断言，但不宣称逐条覆盖同号文档用例的
  全部手工步骤（例如 Explorer/Finder 选区、Quick Look 视觉、权限 TCC 撤销、真实中文
  IME 组词、多屏/缩放、VoiceOver、浏览器 Profile、应用历史 18 来源、Windows 实机等）。
- CLIP-007 的“关闭存储失败后恢复”仍属于故障注入手工项。
- 所有脚本场景使用隔离 App 副本与隔离数据目录；自动化不替代打包签名、安装和正式发行验证。

## 工程验证

- `python3 scripts/desktop-acceptance/run.py doctor`：交互桌面、辅助功能、屏幕录制、
  事件注入、Vision 标定通过。
- `python3 -m unittest discover -s scripts/tests -p test_desktop_acceptance.py`：
  9 tests OK。
- `python3 scripts/check-code-style.py`：python/web/native/swift/shell 全部通过。
- `python3 scripts/check-docs.py`：通过。
- `git diff --check`：通过。
- Swift 适配器 `xcrun swiftc -O -parse-as-library scripts/desktop-acceptance/MacDesktop.swift`：编译通过。
- `scripts/check.sh`：复跑通过（全部 Rust 套件、插件示例、SDK、架构与脚本检查通过）。

