# Anywhere 插件开发指南

本指南对应当前仓库中的 SDK、示例与宿主实现。原生插件是新的首选入口，既有 WebView 插件继续使用 API 2 SDK。当前范围为 macOS 与 Windows 的可信本地安装包开发预览，SDK 尚未发布到 npm。开发、构建与打包需要 Node.js 22+。

## 选择运行方式

| 方式 | SDK 入口 | 适用场景 | 运行方式 |
|---|---|---|---|
| 原生插件 | `@anywhere/sdk/native` | 文本处理、结构化结果、只读解析器、轻量命令 | 宿主提供 GPUI 工作台，不创建 WebView，事件在 QuickJS 中执行 |
| WebView 插件 | `@anywhere/sdk` | 需要自定义交互页面的工具 | 离线 HTML 页面通过受限桥接调用宿主 |
| 后台任务与原生列表 | `@anywhere/sdk`，构建时选择 `anywhere-background` | 自动识别 Context、无界面命令、宿主渲染的搜索列表 | 按需启动 QuickJS，不创建页面 |

SDK 位于仓库的 `plugins/plugin-sdk`，包名为 `@anywhere/sdk`，当前版本 `0.1.0`，使用 ESM。原生声明来自 `@anywhere/sdk/native`，构建器来自 `@anywhere/sdk/native-builder`，命令行工具为 `anywhere-plugin`。根导出的后台条件提供 `defineResolver` 与 `defineListCommand`。

仓库可用 `scripts/package-plugin-sdk.sh` 导出带校验文件的 `.tgz`。`.awplugin` 是安装包 ZIP，应使用 CLI 生成，不要直接压缩或重命名项目目录。

## 原生插件

原生插件只编写 TypeScript 或 JavaScript。工作台的双栏、模式菜单、输入法处理、选区、防抖、错误显示与窗口由宿主提供。插件没有 DOM、HTML、CSS、文件系统、网络或系统进程接口。

### 完整示例

[Text Transform 源码](../plugins/examples/native-text-transform/src/native-entry.mjs)演示如何读取初始文本、按模式转换大小写并交给宿主复制。[JSON Workspace](../plugins/examples/json-workspace/README.md)展示带解析器和多个命令的工作台。

文本正文通过 `TextHandle` 传递。`readText` 与 `writeText` 是同步句柄操作，返回值中的正文也应使用 `writeText` 包装，不要把大段文本塞进 JSON 或控制结果。`readStorage` 是异步读取，只读取已声明的键。

### 构建与打包

原生 Manifest 由构建器静态生成，不导入或执行插件模块。`definePlugin` 的参数必须是静态对象、标量、顶层 `const` 与具名函数引用。不要使用 spread、动态计算字段或运行时生成的权限。

安装 `@anywhere/sdk` 与 `esbuild` 后，参考[构建脚本](../plugins/examples/native-text-transform/build.mjs)指定入口文件、输出目录和版本。清单字段见[原生插件 schema](../resources/native-plugin-manifest.schema.json)。

构建器输出 `dist/plugin.js` 与 `manifest.json`。默认平台为 macOS 和 Windows，版本默认 `0.1.0`。仓库示例使用 `file:../../plugin-sdk`，外部项目应安装导出的 SDK 包。

```sh
node build.mjs
npx --no-install anywhere-plugin validate . --built
npx --no-install anywhere-plugin pack . --output output/text-transform.awplugin
```

若项目在本地安装 SDK，可使用 `npm exec anywhere-plugin …`。`buildNativePlugin` 负责生成产物，正式打包前还要通过 CLI 或宿主的完整 Manifest 校验。

### 声明与权限

`definePlugin` 接受 `id`、`name`、`permissions`、`contextTypes`、`storageKeys`、`resolvers` 与 `commands`。当前只有三项原生权限：

- `context.read` 读取 `contextTypes` 中获准的类型。
- `clipboard.writeText` 请求宿主写入系统剪贴板。
- `storage.local` 读取 `storageKeys` 中获准的键。

解析器与工作台自动计算应保持只读和无副作用。剪贴板写入只能通过显式动作或命令返回 `copied` 句柄，宿主重新核验输入版本与授权后执行。SDK 当前只暴露存储读取，偏好写入由宿主管理。`onOpen`、`contextChanged` 与 `compute` 不使用剪贴板结果。

工作台通过 `workspace(id, config)` 声明。每个原生包最多一个工作台，包含 1–6 个模式。每个模式需要 `id`、`title` 与不超过 64 个 UTF-8 字节的 `prefix`。动作数量为 0–16，`kind` 为 `plugin` 或 `copyResult`，后者最多一个且不调用 `onAction`。`debounceMs` 范围为 0–5000，默认 300。

`inputPolicy` 必须显式设置。`none` 要求 `accepts` 为空，仅作为工具打开且不接收 Context。`optional` 允许空白打开，也可接收匹配输入。`required` 只接收匹配输入。后两者必须有非空的 `accepts`。

常用事件如下：

| 事件 | 处理器 | 结果 |
|---|---|---|
| 打开或 Context 改变 | `onOpen(event)` | 返回 `{}`，或包含 `source`、`mode`、`formula`、`indentation` 等初始文稿字段 |
| 文稿、模式或配置改变 | `onCompute(event)` | 可返回 `formatted`、`output`、`spans`、`diagnostics` 等 |
| 执行插件动作 | `onAction(event)` | 返回 `{copied?, message?}` |
| `paste` | `onPaste(event)` | 可选，用于整文档粘贴，返回 `{consumed, replacement?}` |
| `resolve` | 解析器处理器 | 返回 0–16 个 `{typeId, value}` 派生 Context |

后台原生命令用 `command(id, {title, inputPolicy, accepts?, handler})` 声明，处理器接收一个 `NativeContext` 并返回 `{copied?, message?}`。解析器用 `resolver(id, accepts, produces, handler)` 声明，`produces` 只能使用 `plugin.<本包 id>.*`。解析阶段不具备存储或剪贴板能力。

每个事件都会新建 QuickJS 虚拟机并重新加载打包文件。可以使用 `async/await` 完成当前事件内的异步调用，不能依赖跨事件模块变量、定时器或后台监听器。运行限制包括：打包文件不超过 512 KiB，单文本句柄不超过 1 MiB，控制输入与输出各不超过 64 KiB，虚拟机内存 32 MiB。解析器 CPU 预算为 250 ms，工作台、动作与命令为 Release 750 ms。超限会失败或降级，不应把正文藏在控制 JSON 中。

复杂参考位于 `plugins/examples/json-workspace`，它组合了只读解析器、存储读取、工作台、复制动作与后台命令。最小示例位于 `plugins/examples/native-text-transform`。

### 安装与更新

在 Anywhere 中打开“设置 → 功能 → 原生插件 → 管理…”，进入“原生插件”页并选择“导入本地原生插件”。核对来源、摘要、版本、命令和权限后批准。管理页支持启用、停用、更新、回滚与卸载。更新仍需重新审查和批准，禁用、更新或卸载会立即作废旧任务。卸载会清除该安装的私有存储。

## 既有 WebView 插件与兼容构建

默认发行的桌面应用严格采用无 WebView 构建（默认关闭 `legacy-webview` cargo feature），不包含 WebKit / WebView2 运行时依赖。日常文本笔记可直接由第一方内置 **文本草稿**（Text Pad）完成，无界面命令、自动解析器与宿主样式搜索列表则直接运行在内置 QuickJS 与原生 GPUI 界面上；仅传统 `runtime: "webview"` 网页插件页面需要显式启用兼容构建（`cargo build -p anywhere-gpui --features legacy-webview` 或 `ANYWHERE_LEGACY_WEBVIEW=1 scripts/build-gpui.sh`），未启用时宿主会在动作和调度前拦截并返回降级提示。

WebView 插件仍使用 `@anywhere/sdk` 与 Manifest `apiVersion: "2"`。`anywhere-plugin init` 只创建 Web 项目，可用 `--ts`、`--background` 或 `--hybrid`，不会创建原生项目。创建器会复制 SDK 并拒绝覆盖已有目录。

```sh
npm exec --package=/绝对路径/anywhere-sdk-0.1.0.tgz -- anywhere-plugin init my-tool
cd my-tool
npm install --ignore-scripts
npm run build
npm test
npm run validate
npm run pack
```

模板已配置 SDK、Mock、打包与校验。`npm run dev` 启动浏览器 Mock 或后台 Mock。`npm test` 运行项目测试，`npm run pack` 生成 `output/my-tool.awplugin`。页面资源、脚本与样式必须随包构建，插件页面离线运行。

Web Manifest 声明 `schemaVersion: 1`、`apiVersion: "2"`、唯一 `id`、`name`、`version`、`platforms`、`permissions` 与 `commands`。模板默认只列 `macos`，支持 Windows 时需加入 `windows` 并实际复验。命令的 `accepts` 声明可接收的 Context，`entrypoint` 可复用同一页面。后台或列表命令的非空 `accepts` 默认必须匹配输入。相同分数下按 Manifest 命令顺序排列。`inputMatchers` 当前支持严格 JSON 对象或数组及其转义形式，不匹配标量、注释或不完整文本。

页面入口调用 `definePlugin`：

```js
import {definePlugin} from '@anywhere/sdk';

const input = document.querySelector('textarea');
const plugin = definePlugin({
  onLaunch({input: initial}) {
    if (initial.kind === 'text') input.value = initial.text;
  },
});

// 在按钮处理函数中调用，并自行处理失败与取消。
await plugin.anywhere.clipboard.writeText(input.value);
```

`onLaunch` 对每个页面实例只执行一次，隐藏恢复不会重置文稿。返回、重载、关闭或卸载后旧页面与未完成请求失效。`plugin.dispose()` 可主动释放连接，适合 React、Vue 等组件卸载时调用。订阅函数返回取消函数。SDK 管理握手、文本分块、主题与控件样式，不自动重试剪贴板等副作用。异步处理器应使用 `{signal}` 判断页面失效，并在取消后恢复界面状态。

主要宿主 API 与权限如下：

| 能力 | SDK 调用 | Manifest 权限 |
|---|---|---|
| 当前获准的 Context | `anywhere.context.get()`、`onChange(fn)` | `context.read` 对应 `types` |
| 唤醒前来源应用 | `anywhere.app.getSource()` | `context.currentApp` |
| 此刻前台应用 | `anywhere.app.getFrontmost()` | `app.frontmost` |
| 读取或监听输入 | `anywhere.input.get()`、`onChange(fn)` | `input.read` |
| 修改输入 | `anywhere.input.set(text)` | `input.write` |
| 剪贴板文本 | `anywhere.clipboard.readText()`、`writeText(text)` | `clipboard.readText` 或 `clipboard.writeText` |
| 私有 JSON 存储 | `anywhere.storage.get/set/remove` | `storage.local` |
| 打开外部网址 | `anywhere.url.open(url)` | `url.open`，精确 HTTP(S) origin 或 `["*"]`，每次由宿主确认 |
| 文件元数据或 UTF-8 | `anywhere.resources.stat`、`readText` | `resources.read`、`context.read(core.file)`，命令还需接收 `core.file` |
| 原生预览 | `anywhere.preview.open(handle)` | `preview.open`、`context.read(core.file)`，命令还需接收 `core.file` |

`context.get()` 只返回一个获准投影或空结果。输入可能是 `text`、`url`、`resources`、插件自有 `data` 或 `empty`。搜索词并非正文，按工具名打开时可能没有输入。文件投影提供元数据与不透明句柄，路径保留在宿主。控制器只授权正规的单文件选择，目录、多选和链接不能当作单文件授权。可读正文上限 1 MiB，预览使用最多 16 MiB 的宿主快照。

Web 存储通过 SDK 读写小型 JSON，同一安装的页面与后台共享命名空间。键最长 128 字节，仅允许 ASCII 字母、数字、点、下划线和连字符，容量 1 MiB、最多 256 键，单个 JSON 值不超过 64 KiB。不要用它保存用户正文或日志。

页面使用普通 HTML 即可。宿主自动注入基础控件样式与主题变量，SDK 工具栏和分栏类名只是可选的样式约定。不要重复绘制窗口标题栏或页脚，确保按钮、标签、键盘焦点与状态提示具备可访问语义。`environment` 提供语言、平台及快捷键匹配工具，不提供公开的主题状态读取接口。

Web 工具在“设置 → 功能 → Web 工具 → 管理…”中导入、审查和更新。更新后需重新批准，仅重新加载页面不会更新安装内容。

## 后台任务、解析器与原生列表

后台代码仍从 `@anywhere/sdk` 导入，必须用 `anywhere-background` 导出条件构建，使打包器选择后台入口。推荐配置为 `format: "esm"`、`platform: "neutral"`、`target: "es2022"`、`bundle: true`、`conditions: ["anywhere-background"]`。后台产物不超过 256 KiB，不能依赖 DOM、动态加载或 Node 接口。模板与 `plugins/examples/background-context` 已配置该构建方式。

Manifest 的 `background` 字段声明 `entry` 与可选 `resolvers`。每个解析器有 `id`、`accepts`、`produces` 和 `entrypoint`。后台命令在 `commands` 中设置 `runtime: "background"` 与同名导出 `entrypoint`。也支持省略 HTML 入口的纯后台包，以及同时包含页面与后台的混合包。

`defineResolver(async ({context, input, app}) => …)` 返回 `{typeId, value}` 数组，最多 16 项，`produces` 必须位于本插件命名空间 `plugin.<打包 id>.*`。解析器只读，可读取获准的 Context、输入与来源应用，不可写存储、剪贴板或输入。宿主可在动作前用声明接收 `core.text` 的解析器自动识别输入，单次识别预算 75 ms，常见解析预算 250 ms。返回空数组表示无匹配。

显式后台命令可调用安装时获批的宿主 API，返回 `{message?, closeWindow?}`。消息最长 512 个 UTF-8 字节，可控制提示与窗口行为。每次执行按需创建 QuickJS，不保留监听器或跨任务状态。

需要宿主样式搜索列表时使用 `defineListCommand({query, action})`，并在 Manifest 命令中设置 `runtime: "list"`。`query` 返回 `{placeholder?, emptyTitle?, emptySubtitle?, items}`。每项包含稳定 `id`、`title` 与可选 `subtitle`、`badge`、`icon`、`keywords`、`actions`，最多 64 项，每项最多 8 个动作。图标只允许 `code`、`copy`、`file`、`globe`、`search`、`clipboard`。`action` 接收 `{query, itemId, actionId}` 与宿主对象，可执行获批能力并返回反馈。`plugins/examples/quick-snippets` 是列表示例，`plugins/examples/issue-link` 与 `plugins/examples/web-text` 展示 Web 包。

后台任务通常分配 32 MiB 内存、256 KiB 栈和 250 ms CPU 时间，等待宿主 I/O 不计入 CPU 时间。单任务业务宿主调用上限为 128 次，含文本分块的传输调用总计 1024 次。输出为不超过 256 KiB 的 JSON。QuickJS 限制用于约束插件脚本，不等同于独立操作系统进程隔离。

## 生命周期与排错

宿主负责安装目录、版本、摘要与权限验证。插件 ID 和显示名不能证明发布者身份，同 ID 更新仍需核对来源与新增权限。批准后的包内容不会原地改变，修改代码后要重新构建、打包并导入。禁用、撤销、更新、关闭页面或超时会使旧任务和旧请求失效。

常见问题可按错误判断处理方向：

| 现象 | 处理 |
|---|---|
| `HOST_UNAVAILABLE` | 在 Anywhere 中运行，或使用模板的浏览器、后台 Mock |
| `PERMISSION_DENIED` | 补齐 Manifest 权限，重新打包并批准 |
| `INACTIVE` 或 `UNTRUSTED_DOCUMENT` | 页面或任务已失效，不要继续使用旧实例 |
| `TOO_LARGE` 或 `QUOTA_EXCEEDED` | 缩小正文、结果、存储或包体积 |
| `CANCELLED` | 用户或宿主已取消，恢复本地界面状态，不提示成功 |
| `TIMEOUT` | 缩短单次计算，避免等待不受控的外部操作 |

普通按钮异步操作由插件自行捕获并恢复按钮状态。自动解析器只做识别，真正的副作用放在显式命令或用户动作中。不要监听剪贴板或重建宿主选择逻辑，应声明 Context、输入匹配与权限，让运行时提供受控输入。
