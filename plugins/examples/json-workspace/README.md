# JSON Workspace

第三方原生插件示例，包 ID 为 `dev.anywhere.json-workspace`，当前版本 `0.8.0`。它使用 `@anywhere/sdk/native` 与 `@anywhere/sdk/native-builder`，把 `jsonc-parser`、`jsonpath-js`、SandboxJS 和 Acorn 的纯业务逻辑打包为单个 `dist/plugin.js`；没有 Preact、HTML、CSS 或 i18next，也不创建 WebView。宿主用通用 GPUI 工作台提供双栏编辑、模式菜单、公式输入、IME、UTF-16 选区与高亮、复制反馈、隐藏恢复和独立窗口。

插件由一个无副作用 resolver、一个原生工作台和三个后台命令组成：输入或选中合法 JSON 对象 / 数组时自动匹配；也可空白打开工作台手动输入。所有文本只在插件与宿主之间通过 `TextHandle` 传递，剪贴板由宿主在重新校验授权后写入。

## 构建与测试

在插件目录执行：

```sh
npm install
npm test
npm run build
```

`npm run build` 通过 `buildNativePlugin` 静态解析 `src/native-entry.mjs`，生成 `dist/plugin.js` 与 `manifest.json`，并复制第三方许可证。Manifest 是生成物，不要手工维护 handler 或权限。

在仓库根执行：

```sh
python3 scripts/build-web-examples.py
```

产物为 `build/native-examples/dev.anywhere.json-workspace.awplugin`；加 `--sync-builtin` 会同步内置原生包。`scripts/check-native-examples.sh` 会构建并检查原生示例包、核对内置包，再运行 Rust / QuickJS `native_sdk_conformance`。

安装时核对名称、版本、包摘要与权限：`context.read` 包含 `core.text` 与插件自有类型 `plugin.dev.anywhere.json-workspace.json`；写入剪贴板需要 `clipboard.writeText`；读取缩进偏好需要 `storage.local` 的 `indent` 键。API 2 后台与列表插件使用 `@anywhere/sdk` 的后台/列表路径，与本原生工作台各自独立。

## 原生入口与工作台

`src/native-entry.mjs` 声明：

- `resolver('json-document', ['core.text'], [JSON_CONTEXT], resolve)`：只读取获准的文本 Context，解开最多 4 层带引号或无外层引号的转义，发布 `{text}`（保留原始数字、指数、转义和重复键）。自动识别输入不超过 16 KiB，嵌套不超过 128 层；不匹配标量、注释或尾随逗号，也不转换为 JS Number。
- `workspace('open', ...)`：`inputPolicy: 'optional'`，模式为 JavaScript（固定前缀 `this`）与 JSONPath（固定前缀 `$`），`debounceMs: 300`；动作包含 `copy-format` / `copy-minify` / `copy-escaped`（`kind: plugin`）和 `copy-result`（`kind: copyResult`）。标题与动作使用 Manifest 中的静态中英 `localizedTitles`，不使用 i18next。
- `command('copy-format' | 'copy-minify' | 'copy-escaped', ...)`：三个后台命令均声明 `inputPolicy: 'required'` 与 `accepts: [JSON_CONTEXT]`，只在匹配到 JSON 对象 / 数组时显示；没有匹配时仍可按名称打开空白工作台。

工作台 handler 的职责如下：

- `onOpen`：读取输入句柄，解码为规范文本并通过 `writeText` 返回 `source`；没有输入时返回 `{}`。空输入不会清空已有草稿。
- `onPaste`：仅当宿主标记 `wholeDocument` 时尝试解码整段粘贴；成功且内容变化时返回 `{replacement, consumed: true}`，局部粘贴或普通文本返回 `{consumed: false}`。
- `onCompute`：从 `request.source` 读取文本，用 `QueryEngine` 完成格式化与 JSONPath / 受限 JavaScript 计算；返回可选的 `formatted`、基于格式化文本的 UTF-16 `selection`、`output`、`count`、输入语义 `spans`、结果语义 `outputSpans` 及 `diagnostics`。格式化成功但公式失败时仍保留 `formatted`。
- `onAction`：读取 `state.source` 或事件中的当前源句柄，调用 `prepareJsonAction` 生成文本并返回 `{copied: writeText(...)}`；`copy-result` 由宿主直接复制当前结果。插件不直接读系统剪贴板，也不直接写剪贴板。
- 三个后台命令读取输入句柄，通过 `readStorage('indent')` 读取偏好，生成文本后返回 `copied` 句柄；宿主在权限校验通过后写入一次。

缩进只接受 **2** 或 **4**，默认 **2**；工作台由宿主读取 `indent` 偏好，插件后台命令通过只读 `readStorage('indent')` 读取同一键，无效或缺失值回退到 2。本示例由宿主管理缩进偏好，插件不调用 `writeStorage`。正文、公式与结果不写入数据库。

宿主负责正文与版本、焦点、滚动、模式菜单、快捷键、IME 组词期间不计算、UTF-16 选区与颜色段校验、300 ms 防抖、过期响应丢弃、隐藏恢复、重载、独立窗口会话，以及打开期间的 Context 变化同步。输入与结果高亮都在组合输入期间降级；超过 65,536 个 UTF-16 单元、4,096 个词法 token 或 64 KiB 控制消息预算时自动降级为纯文本而不改变正文或计算结果。格式化和布局字段全部来自 Manifest 与 handler 回复，Rust 宿主没有 JSON 专用分支。

## 查询示例

以 `{"users":[{"name":"Ada","age":30},{"name":"林","age":20}]}` 为例：

| 模式 / 输入内容（不写前缀） | 右侧结果 |
| --- | --- |
| JavaScript 或 JSONPath / 留空 | 完整格式化文档，保留原始 JSON token |
| JSONPath / `.users[0].name` | `"Ada"` |
| JSONPath / `.users[*].name` | `["Ada", "林"]` |
| JSONPath / `.users[?(@.age >= 25)].name` | `"Ada"` |
| JSONPath / `.missing` | `[]`，标题显示 0 matches |
| JavaScript / `.users.map(x => x.name)` | `["Ada", "林"]` |
| JavaScript / `.users.filter(x => x.age > 25)` | Ada 的对象组成的数组 |
| JavaScript / `.users.reduce((sum, x) => sum + x.age, 0)` | `50` |
| JavaScript / `.users.map(x => x.name).join(", ")` | `"Ada, 林"` |

公式留空或只写根时，右侧直接展示完整格式化文档，复制保留数字精度、重复键和转义。单个匹配直接展示 JSON 值，多个匹配组成数组；零匹配与匹配一个空数组通过 `count` 区分。重复键按最后一个值选择；选择整个对象时仍保留其原始重复键。

输入与输出上限各为 **1 MiB**，嵌套最多 128 层；查询最多处理 50,000 个 JSON 值、10,000 个匹配、200,000 次访问，路径最多 1,024 字符，JSONPath AST 最多 256 节点。超限明确报错、不截断；查询引擎只保留已格式化文本和一条已编译查询，不跨调用缓存 JSON 语法树或对象树，简单 JSONPath 按需流式提取，复杂查询与 JavaScript 再临时构建无原型数据。

格式化和结果提取保留整数精度、指数、原始转义、重复键和键顺序。源文档存在无法精确往返转换的数字时，数值过滤和 JavaScript 数值比较会被拒绝；JSONPath 仍可按路径提取。JavaScript 与 JSONPath 公式也会拒绝无法精确往返的十进制字面量。大整数 ID 建议使用字符串。纯逻辑模块统一使用 `text.mjs` 的 `utf8Length`，不依赖浏览器 `TextEncoder`，可在 QuickJS 中运行。

## JavaScript 的范围

支持同步计算表达式，包括属性 / 索引、算术、条件、模板字符串、箭头函数，以及 `map` / `filter` / `reduce` / `find` / `some` / `every` / `slice` / `sort` / `reverse` / `join` 等常用数组方法、基础字符串方法、`Math`、数值转换和 `Object.keys` / `values` / `entries`。每次计算使用分离的 JSON 副本，排序不会修改源文档。

公式通过 Acorn 检查后交给 SandboxJS 解释执行，不使用原生 `eval` / `Function`，不接入 window / DOM、网络、文件、剪贴板或宿主 API。只支持表达式和表达式形式的箭头函数，不支持声明、赋值、循环、函数块、`new`、`async`、正则、BigInt、动态代码或导入。单式最多 256 个 AST 节点、48 层和 20,000 个执行 tick；结果必须是 JSON 数据或顶层 `undefined`，非有限数值、函数等不会被静默改写。JavaScript 使用常规 JS 数值，不保留原始数字拼写与重复键；需要保真时使用 JSONPath 或空公式。

## JSON 复制 Actions

工作台输入操作中的三个复制变体与 Launcher 后台命令共用同一套转换：

| Action | 行为 |
| --- | --- |
| Copy Formatted JSON | 复制整个源文档的格式化文本，使用保存的 2 / 4 缩进偏好 |
| Copy Minified JSON | 复制整个源文档的无多余空白版本 |
| Copy Escaped JSON | 先压缩，再编码为一个带外层双引号的合法 JSON 字符串 |

这些动作与 `copy-result` 都返回 `copied` 文本句柄，由宿主统一检查权限并写入剪贴板；重复点击、拒绝授权或隐藏撤销时不会部分写入，也不会把失败报告为成功。复制输出超过 1 MiB 时明确拒绝。

支持 `"{\"a\":1}"` 和 `{\"a\":1}` 等转义形式；自动匹配仍只接受对象 / 数组，原始编码文本最多 16 KiB、解码后嵌套最多 128 层、最多解开 4 层。普通 JSON 字符串内的合法转义不被替换。后台命令不创建工具页或 WebView；工作台也不创建 WebView。

## 验证与限制

`npm test` 覆盖无 `TextEncoder` 的 UTF-8 计数、格式化 / 精度 / 转义 / 重复键、错误类别与行列、格式化与公式失败并存、UTF-16 选区映射、高亮分类与降级、15,000 个双字段对象的对象密集查询（含光标映射与 JavaScript）、查询与 JavaScript 预算、resolver 与三个后台命令、缩进偏好 2 / 4，以及原生入口的处理函数、静态 Manifest 和真实 SDK `__anywhereDispatch` 信封 / 句柄。

这些自动化测试与 `native_sdk_conformance` 使用合成宿主与剪贴板；**macOS / Windows 实机 UI、中文 IME、焦点、无障碍、性能与资源收益仍需按桌面验收单独完成**。查询库固定为 [jsonpath-js 0.3.1](https://github.com/ashphy/jsonpath-js)，计算使用 SandboxJS 0.9.7 与 Acorn 8.19.0，依赖许可证随包复制。

协议与生命周期见 [插件开发指南](../../../docs/plugin-development.md) 与 [原生桥接 schema](../../../resources/native-plugin-bridge.schema.json)。更小的通用双栏示例见 [Text Transform](../native-text-transform/README.md)。
