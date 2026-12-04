# 第三方插件开发指南

插件可以是 Web 界面，也可以是无需界面的后台 JavaScript。你只负责 TypeScript / JavaScript 业务；Anywhere 负责容器、默认样式、权限、Context 调度和资源释放。界面可使用普通 HTML，也可以使用 React、Vue、Svelte。

**当前范围为 macOS 与 Windows 可信本地包开发预览。** 下述 API 描述当前源码；历史发布包不一定具备这些能力。SDK 尚未发布到 npm，使用导出的 `.tgz` 安装。开发、验证和打包需要 Node.js 22+。已批准的插件由 Anywhere 运行。

## 1. 从模板开始

取得 SDK 安装包后，执行：

```sh
npm exec --package=/绝对路径/anywhere-sdk-0.1.0.tgz -- anywhere-plugin init my-tool
cd my-tool
npm install --ignore-scripts
npm run build
npm test
npm run validate
npm run pack
```

默认创建 JavaScript 界面项目，也可选 `--ts`、`--background` 或 `--hybrid`。
`npm run dev` 启动浏览器 Mock 或运行后台 Mock。浏览器调试面板提供合成选区、两种平台和语言、主题、隐藏恢复、撤销及超限场景。

得到 `output/my-tool.awplugin`。模板可以输入文字、转成大写、请求复制，也能接收本次 Action 的文本输入。创建器不会覆盖已有目录。

**开始开发只需修改 `src/main.js` 的业务逻辑。** 需要调整内容布局时编辑标准 `index.html`；Manifest 中改名称、ID、命令和实际需要的权限。窗口、玻璃背景、字体、按钮、输入框、启动握手、隐藏恢复和未完成请求清理由宿主 / SDK 提供，不必再写。

SDK 自动保存在 `vendor/plugin-sdk/`，项目可独立移动。提交源码、Manifest、构建文件、npm 锁文件和 `vendor/`；忽略 `node_modules/`、`dist/`、`output/`。以后用 `npm ci --ignore-scripts` 重装构建依赖。使用自己的正式插件 ID，例如 `dev.yourname.my-tool`，不要发布模板的 `dev.example` ID。

## 2. 安装并试用

1. 打开 Anywhere → **Settings → Features → Web tools → Import**。
2. 选择 `.awplugin`。也可拖到设置页、对 Launcher 文件结果执行“审查 Anywhere 插件”，或由系统用 Anywhere 打开。
3. 核对来源、摘要、命令与权限范围后批准。安装后可在该页立即打开支持空输入的界面命令。
4. 在 Global Search 搜索 **My Tool**，回车打开。
5. 输入文字，点 Uppercase；点 Copy text 后，在安装时批准的权限内直接复制；失败时由 SDK 报告。

修改后重新执行 `npm run build`、`npm run pack`，再导入更新。Reload 重新加载已批准的安装内容。浏览器 Mock 从开发服务器读取本地构建产物。

## 3. 开发时改哪里

```text
my-tool/
├─ manifest.json       身份、入口、Action 和权限
├─ src/main.js         业务逻辑
├─ index.html          标准 HTML 内容布局
├─ build.mjs           已配置好的构建入口
├─ package.json
├─ vendor/plugin-sdk/  SDK 快照，无原仓库依赖
├─ dist/               构建后的网页资源
└─ output/             可导入的 .awplugin
```

宿主与 SDK Mock 自动加载统一的控件样式和字体。React、Vue、Svelte 可以直接渲染标准 HTML 控件，也可以使用已适配的 Ant Design 6 或 Element Plus 2 常用组件。按钮、输入、下拉、复选、单选和开关使用宿主当前主题与阅读字号。卡片、对话框和提示继承宿主的表面颜色。按组件库的常规方式打包组件及其基础样式即可，使用默认类名前缀时无需单独配置主题或弹层容器。所有网页依赖应构建进包内，从本地加载。详见 [SDK 统一样式](../packages/plugin-sdk/README.md#统一样式)。

### Manifest 常用字段

| 字段 | 用途 |
|---|---|
| `id` | 换成自己的唯一 ID，如 `dev.yourname.text-transform`；发布后保持稳定 |
| `name`、`version` | 显示名称与版本；更新时递增版本，如 `0.1.1` |
| `entry` | 本地 HTML 入口，模板为 `dist/index.html` |
| `permissions` | 只声明实际使用的宿主能力 |
| `commands[].id` | 稳定的 Action ID；不要随显示名称一起改动 |
| `commands[].title`、`localizedTitles`、`subtitle`、`icon`、`keywords` | 标题、本地化标题、说明、白名单图标与搜索关键词 |
| `commands[].accepts` | 接受的 Context 类型，如 `core.text` |
| `commands[].entrypoint` | 传给同一网页的路由参数；多个 Action 可复用一个页面 |

同一个插件在匹配和使用记录分数相同时，按 Manifest 的命令顺序排列，建议把默认入口放在第一项。

模板声明 `schemaVersion: 1`、`apiVersion: "2"` 和 `platforms: ["macos"]`。面向 Windows 时将 `windows` 加入实际支持的平台列表，并使用 WebView2 复验包。内置 JSON Workspace、Text Pad 与 JSON Summary 声明两个平台。见 [最小模板](../packages/plugin-sdk/templates/minimal/manifest.json)和 [Windows 桌面验收](test-acceptance-windows.md#webview2-与插件)。

## 4. 接收输入与调用宿主

页面渲染后调用 `definePlugin`，业务只处理输入和操作：

```js
import {definePlugin} from '@anywhere/sdk';

const input = document.querySelector('textarea');
const plugin = definePlugin({
  onLaunch({input: initial}) {
    if (initial.kind === 'text') input.value = initial.text;
  },
});

// 在按钮处理器里调用；成功后再提示已复制。
await plugin.anywhere.clipboard.writeText(input.value);
```

`onLaunch` 每个页面实例只执行一次，隐藏后恢复不会覆盖文稿。返回 / 重载时 SDK 自动释放连接；React / Vue 卸载组件时也可以调用 `plugin.dispose()`。如有异步业务，可用 `onLaunch(invocation, {signal})` 的信号判断页面是否已销毁。

不传 `onError` 时显示默认错误提示；需要业务提示时传入 `onError(error)`。业务按钮自身的异步操作仍应捕获失败、恢复按钮状态，取消复制后不能显示成功。SDK 自动处理协议和分块，不自动重试副作用。

宿主提供返回、重载和工具选项。插件也可通过 `anywhere.window.back()` 或 `anywhere.window.close()` 请求当前 Web 窗口操作。主题和背景由宿主注入。

输入可能是 `text`、`url`、`resources`、插件自有的 `data` 或 `empty`。按工具名称打开时可以没有输入，不要把搜索关键词当成正文。`empty.reason` 会说明没有对象、未授权或超限等原因。

只需要宿主能力时，无需初始化桥接，直接导入：

```ts
import {anywhere} from '@anywhere/sdk';
const context = await anywhere.context.get();
const stop = anywhere.input.onChange(text => console.log(text));
// 不再使用订阅时调用；页面销毁也会自动释放。
stop();
```

| 功能 | SDK 调用 | Manifest 权限 |
|---|---|---|
| 当前获准的输入对象 | `anywhere.context.get()`、`context.onChange(fn)` | `context.read` 的对应 `types` |
| 搜索框内容 | `anywhere.input.get()`、`input.onChange(fn)` | `input.read` |
| 修改搜索框 | `anywhere.input.set(text)` | `input.write` |
| 唤醒前的来源应用 | `anywhere.app.getSource()` | `context.currentApp` |
| 此刻真正的前台应用 | `anywhere.app.getFrontmost()` | `app.frontmost` |
| 读取剪贴板文本 | `anywhere.clipboard.readText()` | `clipboard.readText` |
| 复制文本 | `anywhere.clipboard.writeText(text)` | `clipboard.writeText` |
| 私有小型设置（界面 / 后台命令共用） | `anywhere.storage.get(key)`、`set(key, value)`、`remove(key)` | `storage.local` |
| 经宿主确认打开外部站点 | `anywhere.url.open(url)` | `url.open`，精确 origin 或 `["*"]` |
| 单文件元数据或 UTF-8 内容 | `anywhere.resources.stat(handle)`、`readText(handle, {maxBytes})` | `resources.read` 与 `context.read(core.file)` |
| 原生预览 | `anywhere.preview.open(handle)` | `preview.open` 与 `context.read(core.file)` |

所有异步调用返回 Promise，订阅返回取消函数。Context 和 Input 使用初始快照与变化推送；旧版本事件不会覆盖新快照。`context.get()` 返回获准的单个对象，绝不返回完整原生图。无 Context 授权时得到 `empty`；缺少 Input / 应用权限时读写调用失败，订阅不推送未授权的内容。来源应用在唤醒前冻结，实时前台应用可能是 Anywhere 自身，二者不可混用。

`definePlugin()` 返回后可以立即注册订阅。SDK 会同步保存取消句柄，但实际绑定到 Host 的
`state.subscribe` 会等到 `lifecycle.ready` 成功后再发出；恢复时也按 ready → 订阅 → invocation
的顺序重连。这样不会把快照读取和就绪确认并发到同一个新文档。页面隐藏后注册仍立即抛出
`INACTIVE`，不会在恢复时补注册。

大状态通知只携带版本时，SDK 合并在途同步并追到已知最新版本；只读同步遇到 `BUSY` 会在请求预算内重试，销毁客户端会取消等待。`await input.set(text)` 成功后，后续读取会重新确认权威快照，不依赖推送先于写入响应到达；写入本身不自动重试，读回失败也不会把已经成功的写入改报为失败。

有限后台任务遵守相同的写入结果语义：没有 Context / Input 订阅者时，写入只使快照缓存失效，下次 getter 再读取；有订阅者时尝试同步并通知，读回失败不拒绝已确认的写入，也不缓存失败的 Promise。后续显式读取仍可能因任务额度或生命周期失效而失败，不承诺恢复已经耗尽的预算。

`definePlugin()` 仍适用于需要 `onLaunch` 或 `onError` 的页面，返回的 `plugin.anywhere` 提供同一套业务 API。

当前 V0.14 GPUI Host 中，剪贴板读写只需安装时批准相应权限，运行时不再逐次
弹窗。缺少权限、隐藏 / 撤销或失效的实例仍被拒绝；成功后才显示“已复制”，
不要自动重试写入。历史 Host 的逐次确认流程不属于当前 SDK 契约。

`context.read` 也支持 `core.url`、`core.file`、`core.directory`、`core.file_selection`，需要同时加入 `accepts`。文件投影提供名称、类型和不透明句柄。获准的单个 Finder / Explorer 普通文件可读取 UTF-8 内容，最多 1 MiB。预览使用独立权限和最多 16 MiB 的私有快照，文件路径留在宿主。用 `readable` 与 `previewable` 决定是否显示操作。

外链每次都需要宿主确认，可用于打开经批准站点中的工单。插件 WebView 保持离线，外部浏览器接收已确认的 URL。

### 自动匹配 JSON

给需要自动匹配的命令增加以下字段，并保留 `context.read` 的 `core.text` 权限：

```json
{
  "accepts": ["core.text"],
  "inputMatchers": ["json", "json_escaped"]
}
```

Host 会识别输入、选中文本和 15 秒内新复制内容中的 JSON，展示对应 Action；用户执行后才将原文传入页面，插件不用编写识别器。

若命令必须依赖有效内容（例如复制格式化 JSON），再声明 `"requireInputMatch": true`。此时必须提供 `inputMatchers`，无匹配内容时连名称搜索与无对象快捷键入口也不显示，执行前再次复验。默认值为 `false`，适合仍可空白打开的工作区。

若依赖的是自定义 Context 而非框架静态格式，声明 `"requireContext": true` 和非空 `accepts`；无对应对象时，命令不会成为可空白打开的全局入口，执行前也会检查对象类型。后台命令在有 `accepts` 时默认要求 Context；Web 命令默认仍可从名称空白打开。JSON 混合示例的三个复制命令使用这一规则，Workspace 保留空白入口。所有命令接受同一个 `plugin.dev.anywhere.json-workspace.json`；其后台解析器先解开外层转义，再发布保留原始数字 / 重复键的 JSON 文本值，不再单独注册转义类型或 Unescape 动作。

`json` 识别严格 JSON **对象 / 数组**；`json_escaped` 识别经过字符串编码的对象 / 数组（允许省略外层引号，最多 4 层）。自动识别最多 16 KiB 原文、解码后 128 层；标量、不完整内容、注释和尾随逗号不匹配。识别期间不启动 WebView，Invocation 保留原文，具体解码由插件实现。不要另写监听剪贴板的代码。

### 后台 Context 与 Action

```sh
npm exec --package=/绝对路径/anywhere-sdk-0.1.0.tgz -- anywhere-plugin init my-parser --background
```

模板已配置 TypeScript 转译、SDK 的 `anywhere-background` 构建条件和打包命令。只改 `src/main.ts` 的业务。构建结果是单个 ES module；运行时不依赖浏览器、Node、TypeScript 编译器或网络加载器。

Manifest 的 `background.entry` 指向构建出的 `.js`，`background.resolvers` 静态声明解析函数和输入 / 输出类型。输出必须属于 `plugin.<插件 id>.<类型>`；只允许 Manifest 中声明的类型。示例：

```ts
import {defineResolver} from '@anywhere/sdk';
export const resolve = defineResolver(async ({context}) => {
  const input = await context.get();
  if (input.kind !== 'text') return [];
  return [{typeId: 'plugin.dev.example.my-parser.summary', value: {length: input.text.length}}];
});
```

对应 Manifest 需有 `context.read(core.text)`，解析器 `accepts: ["core.text"]`、`produces: ["plugin.dev.example.my-parser.summary"]`、`entrypoint: "resolve"`。它通过现有 Context Graph 调度，不能伪造 `core.file` 等第一方类型，也不能把输出变成原生文件权限。未匹配时返回 `[]`。

无界面命令在 `commands[]` 声明 `runtime: "background"`，`entrypoint` 为导出的函数名。接受 Context 的后台命令只在匹配对象存在时出现；`accepts: []` 可定义无对象的全局命令。普通 Web 命令省略 `runtime` 即可，继续使用 HTML `entry` 和路由 `entrypoint`。仅后台包可省略 HTML `entry`。

自动解析器只能读取获准的 Context / Input / 应用快照，不得弹确认、改输入或读写剪贴板。显式后台 Action 可以调用获准的宿主能力，剪贴板操作不再逐次确认。后台命令可返回空值或 `{message?, closeWindow?}`。消息为最多 512 个 UTF-8 字节的纯文本。带消息的成功结果默认留在搜索页；空消息默认关闭。失败或取消保留窗口。成功后记录一次 Usage，失败分类可在 Web 工具页查看。后台任务是有限调用，无常驻监听；订阅提供本任务初始状态及自身输入修改后的状态，任务结束一起释放。不是后台守护程序。

第三方文本解析器经安装授权并启用后，也参与现有的默认输入识别；这是显式命令执行前的只读 QuickJS 调用，不同于 Web 命令不执行 JS 的宿主 `inputMatchers`。预填识别单任务采用 75 ms JS 预算，整轮在 150 ms 后不再启动额外识别器，避免大量插件拖慢唤醒。识别之后仍由正常 Context Graph 解析，不把预填探测直接当作执行资格。

QuickJS 每次按需创建，32 MiB 内存、256 KiB 栈、250 ms JS 执行预算，等待宿主 I/O 的时间不计入 JS 预算；每任务最多 128 次业务宿主调用，文本分块传输不占业务次数，但包含分块在内总计最多 1024 次宿主调用。脚本包不超过 256 KiB，单次解析最多 16 个 Context，安装目录总计最多 64 个第三方解析器。输出 JSON 不超过 256 KiB，先核对 VM 管理的 UTF-8 字节数再解析，不先复制整串到 Rust。取消、禁用、更新、关闭会使旧任务失效。纯界面包不会启动 QuickJS；后台命令不会创建 WebView。

混合示例：[JSON Workspace](../plugins/examples/json-workspace/README.md) 使用后台解析 / 复制和 Web 编辑器，共享私有缩进设置。自动解析器仍是只读环境，不能写设置或剪贴板。完整后台示例：[JSON Summary 后台插件](../plugins/examples/background-context/README.md)；界面示例：[Text Pad](../plugins/examples/web-text/README.md)。当前后台执行仍在主程序的受限 worker 中，并非操作系统进程隔离；不要把 JS 引擎限制视为完整 OS 沙箱。

## 5. 界面与生命周期

- **背景自动适配**：无需权限、API 或背景 CSS。不要给根节点设置不透明背景或覆盖 Host 的 `color-scheme`。普通控件和操作菜单会继承当前 scheme；若自建固定深色 dialog / tooltip，局部声明 `color-scheme: dark`，并把 `--aw-text`、Primary / Secondary / Muted、边界和交互表面映射到 `--aw-on-dark-*`。
- **窗口由 Host 提供**：不用再画标题栏、关闭按钮、搜索框或返回按钮。
- **默认控件样式**：普通 HTML 自动继承 Host 的字体、颜色和控件外观，无需样式导入或 `aw-ui` 包装。模板的 `aw-tool` 提供页面留白；组合输入和分栏复用 [SDK 公共类](../packages/plugin-sdk/README.md#统一样式)，局部 CSS 只负责业务布局或例外。
- 编辑器 / 查询工具可用 `aw-workspace`、`aw-workspace-toolbar`、`aw-workspace-panes`、`aw-pane` 和 `aw-editor`；分栏与代码区域跟随 File Search 的共享设计，不用再画两张独立大卡片。完整类名见 SDK README。
- 自定义局部组件时使用 `--aw-text`、`--aw-secondary`、`--aw-surface`、`--aw-border`、`--aw-accent` 等 CSS 变量。
- 常用图标也由 Host 提供，例如 `<button><span class="aw-icon aw-icon--copy" aria-hidden="true"></span>复制</button>`。无需图标依赖或样式代码；保留文字标签，仅图标按钮须提供 `aria-label`。完整列表见 SDK README。
- 使用标准 HTML 控件并为输入框提供标签；宿主负责 macOS 嵌入视图的无障碍连接与生命周期，无需插件注册原生节点或修改框架。实际 VoiceOver 可操作性仍需验收，不能用样式一致或单元测试代替。
- 用 `environment.formatShortcut` 和 `environment.matchesShortcut` 共用同一规格，例如 `Mod+Shift+C`。`Mod` 在 macOS 对应 ⌘，在 Windows 对应 Ctrl。组合输入、AltGr 和重复键由 SDK 跳过。

隐藏后页面最多保留 15 秒，未完成宿主请求会失效。`definePlugin` 自动取消待处理请求，恢复时重新就绪并保留文稿；插件无需监听可见性或重复读取输入。`onDispose` 可用于释放业务自己的计时器等资源。

隐藏期间新注册 Context / Input 订阅会抛出 `INACTIVE`，失败订阅不会在恢复后被补注册。前台与后台 SDK 都隔离每个订阅回调的异常，其他监听器继续收到更新；回调异常不会把已经完成的输入修改报告为失败。

超过保留时间、返回或重载后，页面可能重新创建。Storage 适合保存偏好，不要默认持久化用户正文。

导入批准新版本、禁用或撤销会立即失效旧调用，不提供“先保留旧编辑页、稍后更新”的模式。更新前保存需要保留的内容。卸载会清理该安装的私有 KV；目前没有保留数据选项。包的 ID / 名称不是发布者证明，同 ID 的本地更新仍需自行核对来源和全部权限。

## 6. 打包与排错

`npm run pack` 使用 SDK 自带打包器，只收集根目录的 `manifest.json` 和 `dist/`，不会打包源码、依赖和 SDK 安装包。`.awplugin` 是 ZIP，不要直接压缩整个项目目录后改名。

先把 HTML、JavaScript、图标和其他运行资源构建进 `dist/`。以下命令可直接运行 SDK 的 Node CLI。

```sh
npx --no-install anywhere-plugin validate --built
npx --no-install anywhere-plugin pack --output output/my-tool.awplugin
```

CLI 检测重复 JSON 键，打包前剥离编辑器用的顶层 `$schema`，以 UTF-8 和 LF 保存归档 Manifest。
宿主导入时验证版本、归档、内容摘要和授权；API 1 包需使用当前 SDK 重新构建。

页面可按相对路径加载包内图片和 WOFF / WOFF2 / TTF / OTF 字体，ICO 可作为页面图片资源；Manifest 的工具图标仍只接受 PNG。资源需先通过包校验和当前文档身份检查，页面仍只有一个 `.html` 入口，不能通过附加 HTML 文档或字体资源扩大能力。

| 问题 | 检查方式 |
|---|---|
| 浏览器里显示 `HOST_UNAVAILABLE` | 用 `npm run dev` 加载 Mock，或在 Anywhere 导入验证真实宿主 |
| 搜不到 Action | 确认插件已启用，搜索标题 / 关键词，先回到 Global Search |
| 输入为空 | 检查 `accepts` 和 `context.read`；按名称打开时无输入是正常情况 |
| `PERMISSION_DENIED` | 修改权限后需重新打包、导入批准 |
| `INACTIVE` / `UNTRUSTED_DOCUMENT` | 页面已隐藏、返回或更新；停止旧请求，恢复后发起新操作 |
| `TOO_LARGE` | 单次文本上限 1 MiB；控制帧上限 64 KiB，文本分块由 SDK 处理；Storage 只存小型设置 |
| 修改后仍是旧页面 | 重新 build → pack → Import；仅 Reload 不会更新安装内容 |

Storage 合计最多 1 MiB / 256 个键，单值最多 64 KiB，实际请求还受控制帧限制。业务操作应捕获错误；默认 `anywhere` API 和 `definePlugin` 门面均转发 `{signal: abortController.signal}`。Web 调用支持排队 / 在途取消；有限后台任务在每次宿主调用前检查信号，宿主侧取消仍由任务与文档生命周期控制，已完成的副作用不回滚。

## 维护者：导出 SDK

以下命令仅用于在 Anywhere 仓库中导出 SDK，插件作者不需要安装整个仓库：

```sh
npm --prefix packages/plugin-sdk ci --ignore-scripts
scripts/package-plugin-sdk.sh
```

插件和宿主都不显示固定页脚。主要操作放到工具栏或对应内容区标题，成功 / 失败反馈就近显示；宿主负责页头返回、Esc 和工具选项，插件不用重复实现。

SDK 包含编译接口、公共 CSS、编辑器与归档 schema、Mock、模板、Node CLI 和开发 Skill。校验和随 SDK 写入 `build/plugin-sdk/`。更多信息：[SDK 说明](../packages/plugin-sdk/README.md)、[JSON 示例](../plugins/examples/json-workspace/README.md)、[平台设计](web-plugin-design.md)。

## 7. 进阶用法

保留原始 `host` / `createHost` / `lifecycle` API，供已有集成或需要自主管理生命周期的框架使用；普通插件优先用 `definePlugin`，不要混用两套连接。完整 API 与共享布局类见 [SDK 说明](../packages/plugin-sdk/README.md)。这些是普通 Web API 与 CSS 工具类，不是插件 UI DSL。


## 跟随宿主语言

宿主设置支持跟随系统 / 简体中文 / English。SDK 的 `environment.language` 提供解析后的 `en` / `zh`，`environment.onLanguageChange` 订阅变化并返回取消函数；组件销毁时取消订阅。无需增加权限或调用 Rust，语言只属于呈现信息，不能用来验证调用者身份。资源随包发布，不增加联网加载器。

JSON 示例使用 i18next，语言切换只重绘文案，保留输入、公式和输出。插件可自行选择常规 Web 国际化库；旧插件不接入仍可运行。宿主不翻译用户正文、公式、命令输出或第三方包未提供的文案。
