# @anywhere/sdk（开发中）

插件 SDK 提供两条无 WebView 入口：API 1 原生插件使用 `@anywhere/sdk/native` 与 `@anywhere/sdk/native-builder`，由宿主 GPUI 提供原生工作台与声明式结果组件；API 2 后台任务、自动解析器与宿主搜索列表使用 `@anywhere/sdk`（`anywhere-background` 构建条件）。两条路径运行时不启动 Node，也不把宿主身份或权限交给插件自报。当前仍是本地开发预览，完整安全 / 跨平台验收尚未完成。

**第一次开发插件：** 阅读仓库中的 [第三方插件开发指南](https://github.com/FantasyDream/Anywhere/blob/main/docs/plugin-development.md)。SDK `.tgz` 自带原生 API 1 工作台模板、API 2 列表与后台模板以及 Node.js 22+ CLI，可在独立目录使用。

使用 `anywhere-plugin init my-tool`（默认原生模板）创建原生工作台，或用 `anywhere-plugin init my-list --template list` 创建可搜索的宿主列表、`--background` 创建后台任务。进入项目后执行 `npm install`、`npm run build` 和 `npm run pack`。

导出包包含 `dist/`、类型、Schema、模板、打包工具、本说明和 MIT 许可证。业务通过 `@anywhere/sdk/native` 或 `@anywhere/sdk` 标准导入，不引用仓库源文件。模板的 `npm run build` 构建插件，`npm run pack` 生成 `.awplugin`；`vendor/` 中保留 SDK 包后，不再依赖原仓库位置。

`anywhere-plugin` 支持 `init`、`validate --built`、`pack --output <file.awplugin>` 和 `test`。
原生插件使用 `@anywhere/sdk/native` 的 `definePlugin`、`workspace`、`command`、`resolver`、`readStorage`/`writeStorage`/`removeStorage` 与 `startHttps`/`waitHttps`/`cancelHttps`/`requestHttps`；
API 2 后台与列表插件使用 `anywhere-background` 构建条件，导出 `defineResolver` 或 `defineListCommand`。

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
- `readText(handle)`、`writeText(text)` 分别通过 QuickJS 全局 `__anywhereNativeRead` / `__anywhereNativeWrite` 读写绑定当前会话的文本句柄。`readStorage<T>(key)` 异步调用 `storage.get`，读取 Manifest 获批的键。插件动作和显式后台命令可用 `await writeStorage(key, value)` 保存 JSON 设置。单值上限 4 KiB，每个安装最多 16 个键、64 KiB。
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

Manifest 固定包含 `schemaVersion: 1`、`apiVersion: "1"`、默认平台 `["macos", "windows"]` 与 `entry: "dist/plugin.js"`；`permissions`、`contextTypes`、`storageKeys` 合成 `context.read` / `storage.local` 权限，resolver、命令、工作台模式与动作只写入静态元数据。Manifest 不含 handler 源码、handler 函数名或绝对路径。字段约束见 [Manifest schema](https://github.com/FantasyDream/Anywhere/blob/main/resources/native-plugin-manifest.schema.json) 和 [编辑器用 Manifest schema](https://github.com/FantasyDream/Anywhere/blob/main/resources/native-plugin-manifest-editor.schema.json)。SDK 的 `readManifest()` 与 Rust 宿主校验规则一致：resolver / command / mode / action ID 唯一，模式 1–6 个、动作最多 16 个且最多一个 `copyResult`，模式前缀不超过 64 个 UTF-8 字节且不含控制字符；可选项省略或为 `null` 时按未提供处理。

原生限制：单个 `dist/plugin.js` ≤ **512 KiB**；每个文本句柄与输入 / 格式化输出 / 结果 / 复制文本 ≤ **1 MiB** UTF-8；控制事件 ≤ 64 KiB；公式 ≤ 1,024 个 UTF-16 单元；每次事件按需创建受限 QuickJS（Resolver 250 ms、工作台/后台交互 750 ms Release / 2 s Debug、32 MiB 内存、1 MiB Release / 4 MiB Debug 栈、最多 1,024 次宿主调用）。工作台正文未变化时宿主会在后续计算中传入 `sourceFormatted: true` 提示复用已格式化正文。工作台由宿主持有状态与版本，隐藏、恢复、重载、独立窗口和过期响应按会话隔离。

协议、生命周期与预算详见 [插件开发指南](https://github.com/FantasyDream/Anywhere/blob/main/docs/plugin-development.md)。示例见 [JSON Workspace](https://github.com/FantasyDream/Anywhere/tree/main/plugins/examples/json-workspace) 与 [Text Transform](https://github.com/FantasyDream/Anywhere/tree/main/plugins/examples/native-text-transform)。

## 原生声明式组件与扩展宿主能力

原生工作台的 `onCompute` 除 `formatted` / `output` 外，还可返回声明式 GPUI `blocks` 数组（支持 `metrics`、`key_value`、`table`、`callout`、`badges`、`text`），由宿主直接渲染为原生界面，无需编写 HTML 或 CSS。

原生插件在 Manifest 中声明权限后可使用以下宿主能力：

- `storage.local`（配合 `storageKeys`）：在动作或命令中使用 `readStorage`、`writeStorage` 与 `removeStorage`。
- `network.https`（配合 `networkDomains`）：通过 `startHttps`、`waitHttps`、`cancelHttps` 或便捷封装 `requestHttps` 发起受限 HTTPS 请求；宿主强制域名白名单并拦截私网、回环及跨白名单重定向。

## API 2 后台任务、解析器与宿主列表

旧版 `legacy-webview` 与浏览器控件样式已彻底移除。API 2 插件专注于在受限 QuickJS 中运行的后台命令、自动解析器与宿主渲染列表（`WebList`），构建时使用 `anywhere-background` 导出条件：

- `anywhere-plugin init my-list --template list` 创建宿主搜索列表（`defineListCommand({query, action})`）。
- `anywhere-plugin init my-job --background` 创建后台命令与自动解析器（`defineResolver`）。

显式后台与列表动作可按需申请 `context.read`、`context.currentApp`、`app.frontmost`、`input.read`、`input.write`、`clipboard.readText`、`clipboard.writeText`、`storage.local`、`url.open`（外链由宿主逐次确认）与 `resources.read`（仅接受本次启动原始单文件句柄）。没有常驻后台监听，每次调用按需创建 QuickJS 并在结束后释放。

## 多语言元数据

原生插件在静态生成的 Manifest 中声明 `localizedTitles` 双语标题，无需引入外部前端国际化库；未声明时回退到默认标题。
