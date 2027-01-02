# Text Transform

第二个通用原生双栏示例，用于验证同一套宿主工作台和原生 SDK 不依赖 JSON 业务。包 ID 为 `dev.example.native-text-transform`，版本 `0.1.0`。它只依赖 `@anywhere/sdk` 的原生入口与构建器，不包含 WebView、HTML、CSS、Preact、i18next、resolver、存储或第三方运行时库。

## 功能

工作台接受 `core.text`，允许空白打开，声明五个模式：

| 模式 | 前缀 | 结果 |
| --- | --- | --- |
| `upper`（UPPERCASE） | 空 | 将源文本转为大写 |
| `lower`（lowercase） | 空 | 将源文本转为小写 |
| `title` | 空 | 将单词首字母转为大写 |
| `reverse` | 空 | 逐行反转文字 |
| `clean` | 空 | 去除空白行 |

动作包括插件动作 `copy-upper`（复制大写结果，`kind: "plugin"`）和宿主动作 `copy-result`（复制当前结果，`kind: "copyResult"`）。`debounceMs` 为 300。

`src/native-entry.mjs` 通过 `definePlugin`、`workspace`、`readText` 和 `writeText` 声明业务：

- `onOpen` 从输入 Context 读取文本并写回 `source` 句柄；无输入时返回 `{}`。
- `onCompute` 从 `request.source` 读取文本，按模式转换并通过 `writeText` 返回 `output` 句柄。
- `onAction` 对 `copy-upper` 转换源句柄文本，其他动作复制当前输出，返回 `{copied: TextHandle}`；宿主负责权限校验与剪贴板写入。
- Manifest 中的模式、动作和中英标题由静态解析 `definePlugin` 生成，不含 handler 源码、函数名或绝对路径；`src/native-entry.mjs` 的 handler 不会在构建时执行。

## 构建与测试

在示例目录执行：

```sh
npm install
npm test
npm run build
```

`build.mjs` 调用 `buildNativePlugin`，生成单一 `dist/plugin.js` 和 `manifest.json`。`npm test` 覆盖静态 Manifest（权限、模式、动作、防抖和隐藏 handler 字段）以及用模拟文本句柄调用 `plugin.__anywhereDispatch` 的 `open` / `compute` / `action` 信封。

在仓库根执行 `python3 scripts/build-web-examples.py` 会统一构建全部原生示例包（JSON Workspace、Text Transform、Web Text）与 API 2 示例包，产物为 `build/native-examples/dev.example.native-text-transform.awplugin`。`scripts/check-native-examples.sh` 还会检查包内容并运行 Rust / QuickJS 一致性检查。

当前自动化验证使用合成宿主；macOS / Windows 实机 UI、IME、焦点、无障碍及性能验收仍待单独完成。更多约定见 [第三方插件开发指南](../../../docs/plugin-development.md)和 [原生桥接 schema](../../../resources/native-plugin-bridge.schema.json)；完整业务场景见 [JSON Workspace](../json-workspace/README.md)。
