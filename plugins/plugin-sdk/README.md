# @anywhere/sdk（开发中）

插件 SDK 提供两条入口：新原生插件使用 `@anywhere/sdk/native` 与 `@anywhere/sdk/native-builder`，由宿主 GPUI 提供通用原生工作台，不创建 WebView；既有 WebView 与按需后台任务继续使用 `@anywhere/sdk`。两条路径运行时不启动 Node，也不把宿主身份或权限交给插件自报。当前仍是本地开发预览，完整安全 / 跨平台验收尚未完成。

**第一次开发插件：** 阅读仓库中的 [第三方插件开发指南](https://github.com/FantasyDream/Anywhere/blob/main/docs/plugin-development.md)。SDK `.tgz` 自带四种 API 2 模板和 Node.js 22+ CLI，可在独立目录使用。

导出包包含 `dist/`、类型、公共 CSS、模板、打包工具、本说明和 MIT 许可证。业务通过 `@anywhere/sdk` / `@anywhere/sdk/styles/controls.css` 标准导入，不引用仓库源文件。模板的 `npm run build` 构建网页，`npm run pack` 生成 `.awplugin`；`vendor/` 中保留 SDK 包后，不再依赖原仓库位置。

`anywhere-plugin` 支持 `init`、`validate --built`、`pack --output <file.awplugin>` 和 `test`。
从模板运行 `npm run dev` 可试用浏览器 Mock 或后台 Mock。普通 Web 代码使用
`definePlugin`，后台命令使用 `anywhere-background` 构建条件，自动解析器使用
`defineResolver`，返回 `{typeId, value}` 组成的数组。

## 原生插件入口（新体系）

新插件优先使用 `@anywhere/sdk/native` 声明业务，用 `@anywhere/sdk/native-builder` 静态生成 Manifest 并打包。原生插件不包含 WebView、HTML、CSS、Preact 或 i18next；模式菜单、公式栏、双栏输入 / 只读结果、IME、UTF-16 选区与高亮、复制反馈、隐藏恢复及独立窗口均由宿主的通用工作台提供，宿主不匹配 JSON 插件 ID 或业务动作名。

```ts
import {
  command,
  definePlugin,
  readText,
  resolver,
  workspace,
  writeText,
} from '@anywhere/sdk/native';

const COUNT = 'plugin.dev.example.upper.count';

export default definePlugin({
  id: 'dev.example.upper',
  name: 'Uppercase',
  permissions: ['context.read', 'clipboard.writeText'],
  contextTypes: ['core.text', COUNT],
  resolvers: [
    resolver('count', 'core.text', [COUNT], input =>
      input.text
        ? [{typeId: COUNT, value: {length: readText(input.text).length}}]
        : [],
    ),
  ],
  commands: [
    workspace('open', {
      title: 'Uppercase',
      localizedTitles: {en: 'Uppercase', zh: '转大写'},
      accepts: ['core.text'],
      inputPolicy: 'optional',
      modes: [{id: 'upper', title: 'UPPERCASE', prefix: ''}],
      actions: [
        {id: 'copy-upper', title: 'Copy uppercase', kind: 'plugin'},
        {id: 'copy-result', title: 'Copy result', kind: 'copyResult'},
      ],
      debounceMs: 300,
      onCompute: event => ({
        output: writeText(readText(event.request.source).toUpperCase()),
        spans: [],
      }),
      onAction: event => ({
        copied: writeText(readText(event.source).toUpperCase()),
      }),
    }),
    command('copy-upper', {
      title: 'Copy uppercase',
      accepts: ['core.text'],
      inputPolicy: 'required',
      handler: input => ({
        copied: writeText(
          input.text ? readText(input.text).toUpperCase() : '',
        ),
      }),
    }),
  ],
});
```

### API 与句柄桥

- `definePlugin({id, name, permissions, contextTypes?, storageKeys?, resolvers?, commands?})` 返回元数据与唯一的 `__anywhereDispatch(event)`；宿主只调用这个入口。
- `resolver(id, accepts, produces, handler)` 声明无副作用派生 Context，返回 `{typeId, value}` 数组（最多 16 项）。
- `workspace(id, config)` 声明最多一个工作台：`title` / `localizedTitles` / `keywords` / `accepts` / `inputPolicy` / `modes` / `actions` / `debounceMs` 及 `onOpen` / `onPaste` / `onCompute` / `onAction`。
- `command(id, config)` 声明后台命令：`title` / `localizedTitles` / `keywords` / `accepts` / `inputPolicy` / `handler`。
- `inputPolicy` 对工作台和后台命令都必填：`none` 只允许空白 / 全局入口且 `accepts` 必须为空；`optional` 允许空白或匹配 `accepts`；`required` 只接受匹配 `accepts`。`optional` 与 `required` 必须声明非空 `accepts`。
- `readText(handle)`、`writeText(text)` 分别通过 QuickJS 全局 `__anywhereNativeRead` / `__anywhereNativeWrite` 读写绑定当前会话的文本句柄。`readStorage<T>(key)` 异步调用 `storage.get`，只读访问 Manifest 获批的键；当前不提供写存储 API。
- handler 可以同步或异步。`compute` / `action` / `command` 返回的对象直接成为回复结果；大文本必须用 `writeText` 返回 `TextHandle`，不能塞进控制消息。`compute` 的 `spans` 对应格式化后的输入文本，`outputSpans` 对应结果文本；两者都由宿主校验范围，并在超预算时自动降级为纯文本。复制通过 `{copied: TextHandle}` 交宿主在重新校验权限后执行，插件不直接调用剪贴板。
- `NativeEvent` 携带 `event` 与 `requestId`，SDK 返回具有同名 `response` 和相同 `requestId` 的 `NativeResponse`。事件映射固定：`resolve` → resolver，`open` / `contextChanged` → `onOpen`，`paste` → `onPaste`，`compute` → `onCompute`，`action` → `onAction`，`command` → 命令 `handler`；`dispose` 由宿主管理，不依赖插件回调完成清理。
- 工作台打开期间，宿主会在当前 Context 变化且草稿未被用户编辑/清空或占用时发送 `contextChanged`。权限按事件强制：resolver 与 paste 不能访问存储，open / compute 只能读存储，仅 action / command 可以按 Manifest 的键声明写存储；剪贴板写入始终由宿主在重新校验授权后执行。

完整类型与信道定义见 [原生桥接 schema](https://github.com/FantasyDream/Anywhere/blob/main/resources/native-plugin-bridge.schema.json)。

### 静态 Manifest 与单文件构建

业务声明由 Node 构建器静态解析，**导入或执行插件不会用于发现权限**。`buildNativePlugin` 分析 `definePlugin(...)` 的字符串 / 数组 / 对象字面量与顶层 `const`，handler 可引用函数标识符且不会被调用；Manifest 静态字段无法解析时明确报错。生成物写入 `manifest.json` 和单一 `dist/plugin.js`：

```ts
import {buildNativePlugin} from '@anywhere/sdk/native-builder';

await buildNativePlugin({
  entry: 'src/main.ts',
  outDir: 'dist',
  manifestPath: 'manifest.json',
  version: '0.1.0',
});
```

`entry` 必填，路径按当前工作目录解析；`outDir` 默认 `dist`。构建器也可单独导出 `parseNativeEntry(source, filename)`。esbuild 以 `bundle`、`format: esm`、`platform: neutral`、`target: esnext`、压缩与尾部许可证注释输出单文件。

Manifest 固定包含 `schemaVersion: 1`、`apiVersion: "1"`、默认平台 `["macos", "windows"]` 与 `entry: "dist/plugin.js"`；`permissions`、`contextTypes`、`storageKeys` 合成 `context.read` / `storage.local` 权限，resolver、命令、工作台模式与动作只写入静态元数据。Manifest 不含 handler 源码、handler 函数名或绝对路径。字段约束见 [Manifest schema](https://github.com/FantasyDream/Anywhere/blob/main/resources/native-plugin-manifest.schema.json) 和 [编辑器用 Manifest schema](https://github.com/FantasyDream/Anywhere/blob/main/resources/native-plugin-manifest-editor.schema.json)。SDK 的 `readManifest()` 与 Rust 宿主校验规则一致：resolver / command / mode / action ID 唯一，模式 1–4 个、动作最多 16 个且最多一个 `copyResult`，模式前缀不超过 64 个 UTF-8 字节且不含控制字符；可选项省略或为 `null` 时按未提供处理。

原生限制：单个 `dist/plugin.js` ≤ **512 KiB**；每个文本句柄与输入 / 格式化输出 / 结果 / 复制文本 ≤ **1 MiB** UTF-8；控制事件 ≤ 64 KiB；公式 ≤ 1,024 个 UTF-16 单元；每次事件按需创建受限 QuickJS（Resolver 250 ms、工作台/后台交互 750 ms Release / 2 s Debug、32 MiB 内存、1 MiB Release / 4 MiB Debug 栈、最多 1,024 次宿主调用）。工作台正文未变化时宿主会在后续计算中传入 `sourceFormatted: true` 提示复用已格式化正文。工作台由宿主持有状态与版本，隐藏、恢复、重载、独立窗口和过期响应按会话隔离。

协议、生命周期与预算详见 [插件开发指南](https://github.com/FantasyDream/Anywhere/blob/main/docs/plugin-development.md)。示例见 [JSON Workspace](https://github.com/FantasyDream/Anywhere/tree/main/plugins/examples/json-workspace) 与 [Text Transform](https://github.com/FantasyDream/Anywhere/tree/main/plugins/examples/native-text-transform)。

## Web SDK（既有 WebView / 后台任务）

以下 API、CSS、模板与 Mock 属于既有 Web SDK，仓库中的 Web 示例继续保留用于兼容与迁移；新原生插件不要使用 Web UI、HTML、CSS、Preact 或 i18next。

Web 和显式后台 Action 可使用 `url.open`、`resources.stat` 和 `resources.readText`。
外链由宿主逐次确认，文本读取只接受本次启动原始单文件句柄。WebView 还提供
`window.back`、`window.close` 和 `preview.open`。如需显示平台键帽和匹配键盘事件，
两处使用同一规格，例如 `environment.formatShortcut('Mod+Enter')` 与
`environment.matchesShortcut(event, 'Mod+Enter')`。

## 统一业务 API

```ts
import {anywhere} from '@anywhere/sdk';
const context = await anywhere.context.get();
const input = await anywhere.input.get();
await anywhere.input.set('hello');
const stop = anywhere.context.onChange(context => { /* update business UI */ });
stop();
await anywhere.clipboard.readText();
await anywhere.clipboard.writeText('hello');
await anywhere.storage.set('indent', 2);  // storage.local，同一插件的 UI / 后台命令共享
const indent = await anywhere.storage.get<number>('indent');
await anywhere.app.getSource();     // 唤醒前冻结的来源应用
await anywhere.app.getFrontmost();  // 实时前台应用
```

接口使用 Promise，事件订阅返回取消函数。`context.read`、`input.read`、`input.write`、`context.currentApp`、`app.frontmost`、剪贴板及 `storage.local` 权限由 Rust 校验，插件不能指定宿主身份。Context/Input 初始化快照后按变化推送，不自行轮询。`definePlugin()` 后可以立即注册订阅；SDK 保存取消句柄，但实际 `state.subscribe` 等到 `lifecycle.ready` 成功后才发出，恢复时也先重新 ready。只使用这些 API 时不需要启动代码；需要启动输入和自定义错误处理时继续使用 `definePlugin`，它也返回 `anywhere`。

创建后台模板时在 `init my-tool` 后添加 `--background`。模板把 TypeScript 构建为单个 ES module，并设置 `anywhere-background` 导出条件，同样导入 `@anywhere/sdk`。后台解析器仅返回自身 `plugin.<插件 id>.*` Context，自动解析无副作用；显式后台 Action 沿用宿主确认。没有常驻后台监听，订阅仅属于这次有限调用。WebView 与 QuickJS 不直接通信。


## 默认入口：只写业务

```sh
npm exec --package=/绝对路径/anywhere-sdk-0.1.0.tgz -- anywhere-plugin init my-tool
cd my-tool
npm install --ignore-scripts
npm run build
npm run pack
```

创建器复制独立 SDK 快照到 `vendor/plugin-sdk/`，生成普通 HTML / JS 项目并拒绝覆盖现有目录；不依赖原仓库，也不要求安装 Rust 或 GPUI 工具链。

```js
import {definePlugin} from '@anywhere/sdk';
const plugin = definePlugin({
  onLaunch({input}) { /* 只处理本次输入；不在恢复后重复执行 */ },
  // onError(error) 可选：缺省使用共享样式的错误提示。
});
// 在业务按钮中调用，处理取消 / 失败后再提示结果。
await plugin.anywhere.clipboard.writeText('hello');
```

页面渲染后调用。启动就绪、首次输入、隐藏时撤销待处理请求、恢复后的新连接、退出释放均自动完成；`plugin.anywhere` 是稳定门面，旧按钮处理器在恢复后也能使用新连接。`plugin.ready` 在首次启动处理结束后完成，错误通过 `onError` 报告；`plugin.dispose()` 幂等，可在前端框架卸载时调用。`onLaunch(invocation, {signal})` 的 signal 在页面销毁时中止；异步业务自行检查，避免卸载后更新状态。`onDispose` 用来清理业务资源。

背景、默认控件样式自动注入，无需 CSS 导入；模板的 `aw-tool` 提供标准工具栏、可伸展编辑区和状态栏。可使用任意标准 HTML / 前端框架，自定义业务布局；这里没有新增 UI DSL。底层 API 继续兼容，只有进阶集成才需自行管理它们。

## SDK 自身的开发与检查

以下命令仅在仓库的 `plugins/plugin-sdk` 源码目录执行；导出包不包含 SDK 源码、测试或锁文件。插件作者在生成的项目中使用前面的 `npm run build` / `npm run pack` 即可。

要求 Node.js 22+；TypeScript 版本在锁文件固定，仅用于构建。

```sh
npm ci --ignore-scripts
npm run check
npm run build
npm test
```

完整 Rust / SDK 互通测试从仓库根执行：

```sh
scripts/check-web-sdk.sh
```

此脚本使用 `web_sdk_conformance` Rust 示例。它只有合成剪贴板与内存 SQLite，不访问真实系统剪贴板、用户文件或网络。单独执行 `npm test` 时，未设置测试宿主路径的 3 项互通测试会明确跳过；完整工程检查必须运行这些测试。

原生静态解析、Manifest 生成、句柄桥与 SDK 分派测试同样包含在 `npm test`。从仓库根执行 `scripts/check-native-examples.sh` 可构建并检查 JSON Workspace 与 Text Transform 原生包、核对内置 JSON 包，再运行 `native_sdk_conformance`；这些自动化检查不等同于 macOS / Windows 实机 IME、无障碍或性能验收。

## 插件调用

### 自动匹配输入

命令可在 Manifest 声明 `"accepts": ["core.text"], "inputMatchers": ["json"]`，并申请 `context.read` 的 `core.text` 类型。宿主在用户输入、选中文本或 15 秒内的新剪贴板内容中识别严格 JSON 对象 / 数组，匹配时只展示 Action；执行后通过 `host.invocation.get()` 传入原文。插件无需写识别代码，匹配期间不创建 WebView、不执行 JS。

`json` 自动识别上限 16 KiB、128 层；不匹配标量、注释、尾随逗号或不完整 JSON。超限 / 无匹配时保持原唤醒规则；默认仍可搜索插件名称打开空工作区后手动输入。匹配结果仅在当前识别过程复用，不保存正文。未声明匹配器的包保持原行为；插件停用、卸载或撤销后停止自动匹配。普通搜索关键词仍不会当作插件输入。

匹配器是宿主提供的有限格式规则，不接受插件 JS、正则或自定义 DSL；以后新增格式沿用同一声明入口。修改 Manifest 后需重新构建、导入并核对批准新的包摘要，宿主不会修改已批准安装内容。

也可声明 `json_escaped`。它匹配带 / 不带外层引号的转义 JSON 容器，最多解开 4 层；编码原文仍受 16 KiB、解码容器受 128 层限制。它不匹配普通字符串 / 标量或已是正常 JSON 的对象，Invocation 保留编码原文。解码、格式化、复制仍由业务插件处理，Host 识别不执行插件代码。

必须有匹配内容才能使用的命令可声明 `"requireInputMatch": true`（默认为 `false`），且必须设置 `inputMatchers`（若改用 `background.resolvers` 派生自定义类型，则在命令上声明 `"requireContext": true`；原生命令使用 `accepts` 与 `inputPolicy`，见上方原生章节）。此类命令不会提供无对象的名称搜索或快捷键入口；捕获内容不匹配时隐藏，执行前再次验证。

### 原始 API（进阶集成，自行管理生命周期）

```ts
import { host } from '@anywhere/sdk';

// 页面先渲染，只有第一次有效 ready 记录一次入口 Usage。
await host.ready();
const invocation = await host.invocation.get();

const app = await host.app.getSource();
const prefs = await host.storage.get('preferences');
await host.storage.set('preferences', { indent: 2 });
await host.clipboard.writeText('Text to copy');
const clipboard = await host.clipboard.readText();
```

- `context.read` 只允许本次调用中声明的类型，不包含完整 Context Graph；文件只给显示名称与不透明句柄。
- `context.currentApp` 是唤醒前冻结的 ID / 名称，需要单独批准。
- 剪贴板读写分别需要安装时批准对应权限；GPUI Host 不再逐次确认。网页不能用 `approved`、`userGesture` 或自报 pluginId 获得资格。SDK Promise 等待 Host 的最终响应，不会自动重试副作用。
- `storage.local` 只能使用当前插件及来源绑定的键空间，不接受 namespace。值是 JSON；`get` 返回值或 `null`。
- 支持 `AbortSignal`。隐藏、重载、返回、撤销时 Host 负责撤销 Rust 文档资格并释放旧客户端；`createHost(transport)` 提供的实例也有 `dispose()`。
- 没有通用 `invoke`、Shell、后台监控、历史剪贴板、任意文件或网络 API。

## 协议与限额

仓库中的 `src/contract.ts` 来自 Rust 的请求 / DTO / 错误 schema 与配额常量，不手改；生成与漂移检查：

```sh
cargo run -p anywhere-protocol --features web-schema --example generate_web_sdk_contract --locked
```

帧 ≤ 64 KiB；8 个进行中请求、16 个排队请求；单文档最多 4,096 个请求 ID。普通调用 5 秒，`url.open` 确认等待 30 秒；首次 ready 最多 10 秒。取消或超时无法撤回已经开始的 OS I/O，错误不承诺可以安全重试。

复制文本原始 UTF-8 ≤ 1 MiB；大文本每块 ≤ 4 KiB 原始字节，编码后 ≤ 32 KiB。结果 JSON 采用单个下载缓冲，编码后总量 ≤ 2 MiB，超过返回 `TOO_LARGE`，不静默截断。缓冲 5 秒过期，后台每秒清理；隐藏 / 销毁立即释放。SDK 按 UTF-8 边界切分，保留中文、表情和 BOM。

KV 每个命名空间的值合计 ≤ 1 MiB、最多 256 个键，单键值 JSON ≤ 64 KiB；调用仍受帧上限约束。配额检查与更新在同一个 SQLite 事务内，失败保留旧值。

Host 通过 `HostTransport` 注入一条只传字符串帧的消息连接。原生来源 / 主 frame / Runtime / 文档 epoch 由 Host 另行交给 Rust，不进入 SDK 请求正文。生命周期事件已接入；主题由 Host 注入 CSS tokens。WebView 可通过 `window.back()` / `window.close()` 申请返回或关闭当前窗口，底层操作仍由 Host 按文档与请求身份校验后执行；`runBackgroundMock` 需以 Node `--experimental-vm-modules` 运行（`anywhere-plugin test` 会自动注入该参数）。

安装更新、禁用或撤销会失效旧调用，当前没有延迟替换编辑页的模式。卸载会清理该安装的私有 KV；没有保留数据选项。Host 的本地安装身份不等于已验证发布者，Action ID 与使用记录 / 快捷键也不提供跨发布者身份隔离。

详细边界见 [插件开发指南](https://github.com/FantasyDream/Anywhere/blob/main/docs/plugin-development.md)。


## 生产 Host 预览

macOS 页面在加载包之前注入默认 transport，业务可直接导入 `host`。Host 通过原生 main-frame / origin 回调提供身份，JS 不携带授权票据。隐藏立即使未完成请求失效；`lifecycle.onVisibility` 可监听展示事件，自行恢复时再次 `host.ready()`；使用 `definePlugin` 的普通插件无需处理。事件本身不会延长调用资格。

页面挂载在 GPUI 统一的工具页容器中，主题使用 `--aw-text` / `--aw-secondary` / `--aw-surface` / `--aw-border` / `--aw-accent` CSS tokens。Host 会按当前原生玻璃表面更新这些语义变量；普通控件和操作菜单继承当前 `color-scheme`。带按钮和选择器的浮层可使用 `.aw-action-popover`。固定深色的 dialog / tooltip 局部指定 `dark` 并使用 `--aw-on-dark-*` 字色与边界。自建固定深色面板也必须重映射这些局部语义变量，不能只给父元素设置 `color`。Esc 和 ⌘K 由 Host 管理，插件不注册这两个全局键。导航返回与重载当前由 Host 按钮 / 菜单提供，没有通用 invoke、插件声明的原生 UI DSL 或第三方任意导航。

原生与 Web 两类插件的入口见 [插件开发指南](https://github.com/FantasyDream/Anywhere/blob/main/docs/plugin-development.md)。

## 背景自动适配（Host 基础能力）

**插件不需要编写背景适配代码，不需要导入 CSS、注册背景事件、调用 API 或声明额外权限。** Host 对所有 Web 工具执行同一套加载 / 恢复流程，与插件 ID 和前端框架无关。

- 玻璃与窗口底色由宿主提供；原生 WebView 画布支持时透明，Reduce Transparency 或平台不支持时使用不透明深色回退。
- Host 自动设置 `html`、`body` 以及常见挂载根 `#app` / `#root` / `#__next` 的背景和默认文字颜色，覆盖前端模板自带的页面底色（包括加载时的内联背景）。
- 插件负责内容布局和局部组件。页面根节点属于宿主画布，不用再给它们配置背景或 `color-scheme`；普通卡片、图表等子组件仍可使用自己的业务颜色。
- 加载、重载与隐藏后恢复都会应用背景；过时的异步响应不修改已隐藏或替换的页面。没有轮询或整页 DOM 监听。

这属于样式契约，不是安全隔离：插件不要在加载后用脚本反复覆盖宿主保留的根节点样式。SDK 的公共控件 CSS 是可选的，**是否导入它不影响页面背景适配**。

## 统一样式

GPUI 与 Web 的设计参数来自同一份 [`resources/design-tokens.json`](https://github.com/FantasyDream/Anywhere/blob/main/resources/design-tokens.json)。Host 在插件 HTML 之前自动注入默认控件 CSS：普通 button / input / textarea / select / checkbox / radio / label / kbd 均使用共享字体、字号、字重、尺寸、圆角、边界和交互状态，无需插件导入 CSS。SDK 静态 CSS 的根节点保留深色默认值供独立预览；生产 Host 会按材质外观覆盖当前文档的 `color-scheme` 与语义变量，不提供由插件读取的公开主题状态 API。

React、Vue 和 Svelte 渲染的标准 HTML 控件会自动获得宿主样式。使用默认类名前缀的 Ant Design 6（React）和 Element Plus 2（Vue）同样自动适配，覆盖按钮、输入框、多行输入、选择器、下拉菜单、复选框、单选框和开关。卡片、折叠面板、分段选择、表格、对话框、提示和通知也会继承对应的宿主颜色与表面。插件按组件库的常规方式打包组件和基础样式即可，默认主题无需 Theme Provider、自定义 CSS 或弹层挂载配置。样式对照使用 Ant Design 6.7.2 和 Element Plus 2.14.9。

工具页面和布局容器露出宿主的原生材质。下拉、对话框和提示使用宿主控件对应的弹层表面。下拉选中项继承中性选中底、短标记和适配主题的文字颜色。

宿主和 `npm run dev` 的 Mock 都自动加载与 GPUI 相同的 Noto Sans SC 和 Fira Mono。普通 HTML 和框架组件共用当前明暗主题、字号、圆角、颜色及选中状态。宿主切换外观或阅读字号时，已打开的插件会同步更新。独立站点预览可以直接导入 SDK 提供的资源：

```js
import '@anywhere/sdk/styles/fonts.css';
import '@anywhere/sdk/styles/tokens.css';
import '@anywhere/sdk/styles/controls.css';
```

```html
<main class="aw-tool">
  <nav class="aw-toolbar">
    <div class="aw-actions">
      <button class="aw-button--primary">Run</button>
      <button disabled>Copy</button>
    </div>
  </nav>
  <article class="aw-card"><textarea placeholder="Input"></textarea></article>
  <p class="aw-muted" role="status">Ready</p>
</main>
```

生产插件的普通 HTML 默认继承主题，不需要导入样式，也不需要 `aw-ui` 包装。`button`、`input`、`select`、`textarea`、标题、链接、`hr` 和 `pre` / `code` 已有默认样式。页面 CSS 只负责布局或确实需要的局部例外。

按钮、输入框、下拉框、键帽、卡片、焦点 / 悬停 / 禁用状态均使用 Host 的 `--aw-*` 参数。既有 Web 示例（例如无框架 Text Pad）使用这份 CSS；原生 JSON Workspace 不创建 WebView，也不加载 Web CSS。公共卡片内的编辑器自动继承单层表面，无需业务 CSS 再写透明背景。支持时页面保持透明，玻璃由原生窗口提供，不添加第二层模糊；不支持时使用同一套深色回退。

编辑 / 查询工具可直接使用 `aw-workspace` → `aw-workspace-toolbar` / `aw-workspace-panes`，以及 `aw-pane`、`aw-pane-header`、`aw-pane-body`、`aw-editor`。这些类提供与 File Search 一致的轻量工具栏、左宽右窄分栏、分隔线、代码字体 / 背景及留白；`aw-tabs` / `aw-tab` 的选中状态用 `aria-pressed` 表达。标题、返回、Esc 和宿主 Actions 仍由 Host 负责，工具选项在页头，不在插件里再绘制。工作区不设固定页脚；主要操作放在工具栏或对应编辑区标题，反馈就近显示。

在 `aw-workspace-toolbar` 中，用 `aw-workspace-select` 包住原生 `select` 和装饰图标 `aw-icon aw-icon--chevron-down`，可显示透明的模式下拉。工具栏的 `aw-input-group` 使用单条底线及共享焦点和错误色。提交动作使用 `aw-button--primary`，次要动作使用 `aw-button--ghost`。工作区内联反馈使用 `aw-workspace-notice`，设置 `data-kind="error"` 和 `role="alert"` 可显示并播报错误。

使用组件库自定义前缀、Shadow DOM 或设计自己的绘制层时，使用标准 HTML 控件或直接消费 `--aw-*` 语义变量接入同一外观。图表和业务内容可使用自己的数据样式。

固定前缀输入使用共享组合控件，无需另外编写边框、字体或焦点样式：

```html
<div class="aw-input-group">
  <span class="aw-input-prefix aw-code">this</span>
  <input class="aw-code" aria-label="Expression" placeholder=".users.length">
</div>
```

无效输入在组合容器上设置 `data-invalid="true"`，普通 UI 文字不加 `aw-code`；代码内容才使用等宽字体。类名只决定呈现，输入处理由插件业务负责。

常用图标无需导入库或编写 SVG：

```html
<button><span class="aw-icon aw-icon--copy" aria-hidden="true"></span>复制</button>
```

Host 提供 `copy`、`paste`、`run`、`clear`、`format`、`minify`、`escape`、`unescape`、`check`、`chevron-down`，使用 `aw-icon aw-icon--名称`。图标继承文字颜色、统一尺寸与禁用态；保留按钮文字，纯图标按钮需提供 `aria-label`。图标属于呈现资源，不增加桥接 API、权限或运行时依赖。

维护 SDK 公共样式时，在仓库根运行（普通插件开发无需执行）：

```sh
python3 scripts/generate-design-tokens.py
python3 scripts/generate-design-tokens.py --check
```

通用控件规则来自 [`resources/web-controls.css`](https://github.com/FantasyDream/Anywhere/blob/main/resources/web-controls.css)，第三方库适配来自 [`resources/web-framework-controls.css`](https://github.com/FantasyDream/Anywhere/blob/main/resources/web-framework-controls.css)。生成脚本把两者合并到同一份 SDK 控件样式，生产 Host 和 Mock 使用同一份生成物。组件库保留组件结构和操作行为，SDK 负责上述控件的视觉样式。`scripts/check.sh` 检查同步与透明度转换，并运行 GPUI / SDK / 示例回归测试。主题只属于呈现层，Rust 继续负责权限、生命周期和调用执行。

画布透明度由 GPUI WebView 适配层控制；当前 `gpui-webview 1.0.0` 使用 `wry 0.57.3`，运行时 `.with_transparent(true)` 在材质可用时关闭 WKWebView 自身背景并露出透明画布，不可用时切换到公共不透明深色 fallback。Web 文档通过 Rust 校验的自定义协议和固定 bootstrap 注入静态默认主题，再由绑定当前文档句柄的运行时脚本同步外观语义变量与 `color-scheme`，不重载页面。WebKit API、焦点和关闭时释放必须在真实窗口验收。

宿主 macOS 回复通过经过完整 JSON 转义的字符串帧直传 SDK（传输层同时保留受限 UTF-8 `ArrayBuffer` 兼容解码）。插件的 API 与输入处理代码不变；单帧仍为 64 KiB，非法 UTF-8 / 超限帧不交付。该适配不开放通用二进制或流接口。

SDK 实现分为 `client.ts`（具体能力、队列与分块）、`lifecycle.ts`（展示事件）、`plugin.ts`（默认连接寿命），公开入口仅重导出；业务插件不需要依赖这些内部路径。


## UI language

`environment.language` returns the Host's resolved `en` or `zh` language. Use
`environment.onLanguageChange(listener)` for live changes and call its returned
unsubscribe function when the page is disposed. Keep translated resources inside
the package; any normal Web translation library can be used by existing Web
plugins. Native plugins declare static bilingual `localizedTitles` in their
generated Manifest and do not use i18next. This metadata needs no permission,
conveys no native identity, and does not change Invocation input, grants, command
IDs or stored data. Old hosts without the metadata default to English; old
plugins keep their existing UI.

低频命令和设置可用标准 `<details class="aw-disclosure"><summary>更多操作</summary><div class="aw-disclosure-body">…</div></details>` 在原位置展开；Host 自动提供箭头、焦点与间距，浏览器负责键盘和展开语义，不需要自定义菜单框架。主要操作继续直接显示。
