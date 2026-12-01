# 调研资料

这里保存日期明确的来源检查与后续方案，以各文档自己的核验日期为准。资料不证明对应库已经使用，也不把作者性能数字或推断当作 Anywhere 同机测量。

| 文档 | 内容 |
|---|---|
| [Anywhere 产品发展调研](product-direction-2026-11-18.md) | 2026-11-18，启动器对照、首批用户与工作流、macOS 试用及后续投入条件 |
| [外部评审与后续排期复核](roadmap-review-2026-10-23.md) | 2026-10-23，逐项核对已有能力、真实缺口、过度设计及建议排期；后续顺序统一维护在产品路线图 |
| [全功能开源库复用清单](open-source-reuse-audit.md) | 2026-10-17 的功能快照、可替换边界、接入成本与优先级；后续已采用 / 未采用结果见复用归档 |
| [R2 SQLite 临时排序对照](result-store-r2.md) | 2026-10-18 同机原型、顺序 / 取消 / 失败回归及资源测量；保留现有生产后端 |
| [R3 文字匹配对照](matcher-r3.md) | 2026-10-18 同机候选 / 等级 / 性能比较；去除原生热路径分配，nucleo 未采用，实验代码与专用依赖已清理 |
| [FSearch 评估](fsearch-evaluation.md) | 同名项目、macOS fork / Rust 实现、集成成本与索引取舍 |
| [搜索库补充](file-search-libraries.md) | zlob、ignore / walkdir / jwalk、fff-search 等候选与验证建议 |
| [文件预览](file-preview.md) | Raycast / Alfred / Spotlight 行为和公开 Quick Look 能力 |
| [编辑器 / Agent Bridge](editor-agent-bridge.md) | 当时可观察的 IDEA / VS Code / Agent 来源与后续 Companion 协议 |
| [原生模块 / Web 插件改造](plugin-architecture-native-web.md) | 2026-10-14 历史方案；第一方 runtime 与原排期已废弃，Web 新方案见下文 |
| [内置功能模块架构](builtin-feature-modules.md) | 已实施方案：取消第一方热加载；历史设计与现行架构分开阅读 |
| [浏览器工作台 B0 评估](browser-workbench-b0.md) | Chrome / Edge 跨平台 Tabs、Bookmarks、History 能力、安全与降级矩阵 |
| [Web 插件 HTTP 与系统凭据评估](web-plugin-http-credentials.md) | 定域 HTTP (`http.request`) 与盲代换 OS Keychain / Credential Manager 设计评估（未实现） |

当前生产文件搜索使用 Spotlight + 完整遍历，文件与剪贴板按需使用 macOS Quick Look；详见 [文件搜索](../file-search.md)。当前项目目录来源与未实现部分见 [开发动作](../developer-actions.md)。

研究结论若转为实现，更新当前专题、代码与验收；新的外部版本或性能结论需要另有验证记录。

[第三方 Web 插件设计](../web-plugin-design.md)维护当前实现边界，P1–P6 已接入 macOS 本地开发预览；Terminal 延后，目录 watch / HMR 与 Windows 宿主尚未实现；第三方 Context 使用按需 QuickJS 与统一能力代理。早期 P0 探针已退役。旧研究的代码与排期说明不能当作现状。

- [第三方 Context 注册与运行方案](third-party-context-providers.md)：2026-10-20，历史设计；当前按需 QuickJS Context / Action 已接入，现行边界见 Web 插件设计。

- [中英国际化与拼音开源选型](i18n-pinyin.md)：历史选型、Rust pinyin 与当前 typed resource 边界。
