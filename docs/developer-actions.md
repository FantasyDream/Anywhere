# Git 与开发项目动作

适用于 macOS 与 Windows 开发预览。目录、仓库、项目 Context 复用现有 Current App / 领域 Scope、Ranking、快捷键与执行，不创建 IDE 专用 Launcher。

## 目录来源

Finder / Explorer 当前目录与选中项、已存在的输入路径、macOS 与 Windows 上支持的 IDEA 项目窗口、以及安装并激活了 [Anywhere Editor Companion](../packages/editor-companion/README.md) 的 VS Code / VS Code Insiders / Cursor / Windsurf / VSCodium 本地编辑器窗口都可以产生 Directory。IDEA 仅在窗口标题明确包含真实目录且存在 `.idea` 时接受；Companion 桥接仅在 `editor-context/sessions/` 私有目录的存活报告与本次冻结 PID / 应用身份匹配、焦点处于活跃或极短失焦过渡窗且非远端工作区时接受，多根目录工作区仅当当前打开文件唯一定位到其中一个已声明根目录时才产生该目录。

缺少路径、虚拟位置、远端 SSH/WSL 工作区、无当前文件命中的多根工作区、不可读目录、窗口变化或旧 `.ipr` 形式均不猜测项目根目录，也不会从单文件父目录反推仓库。未安装 Companion 扩展的编辑器、Cursor 独立 Agents 聊天窗及 ChatGPT / Codex 当前聊天目录仍不作自动猜测。

未来 Companion Bridge 的 workspace / worktree / conversation 区分保存在 [历史调研](research/editor-agent-bridge.md)，不是当前能力。

## Git

Provider 有界向上检查 `.git` 目录或指向文件，支持已有仓库 / linked worktree 语义，识别不运行 Git。动作执行才运行固定、只读 Git 命令或复制数据。

| 动作 | 行为 |
|---|---|
| Git Status / Log / Diff | 状态、提交记录、未暂存差异 |
| Git Staged Diff | 暂存差异，空时明确提示 |
| Git Branches | 本地分支列表 |
| Copy Branch Name | 当前命名分支，去掉 refs/heads/ 前缀 |
| Copy Commit Hash / Short Commit Hash | HEAD 完整 / Git 配置化短哈希 |
| Copy Repository Path | 仓库根目录，不是选中子目录 |
| Copy Remote URL | origin fetch 地址；没有 origin 时仅接受唯一 remote |

复制成功关闭 Launcher，报告在既有输出页展示。支持中文别名和持久 Action 快捷键；新增复制 / 报告不扩大默认推荐密度。

macOS 的 Git 动作在受限进程中运行固定 argv。系统限制阻止子进程与网络访问，仓库配置的过滤器无法启动。需要外部过滤器才能完成的查询会按 Git 的配置失败或回退；状态与差异报告显示子模块提交变化，忽略子模块内部未提交内容。受限执行不可用时，Git 命令动作报告不可用。执行清除仓库定位环境变量并使用 Context 根，时间和输出均有界。

| 边界 | 行为 |
|---|---|
| 尚无提交 | 可复制命名分支；哈希报错，剪贴板不改 |
| detached HEAD | 分支名报错；哈希仍可用 |
| 无 remote | 保持剪贴板并提示 |
| 多 remote 且无 origin | 不猜测地址 |
| origin 多 URL | 使用 Git 默认第一条 fetch URL，遵循 insteadOf；不请求远端 |
| Git 不可用 | Git 命令动作禁用，复制仓库路径仍可用 |
| 剪贴板已有仓库根 | 隐藏 Copy Repository Path；分支 / 哈希不预读 |

没有切分支、提交、拉取、推送等写入动作。成功记业务 Usage，失败不记；分支 / 哈希不持久保存。

Windows 使用本机 Git 可执行文件与 Job Object 的活动进程限制执行固定的只读
命令。macOS 的系统网络沙箱属于 macOS 适配。Windows 的实机 Git 和任务
复验见 [Windows 桌面验收](test-acceptance-windows.md#应用历史git-与任务)。

Windows 的 Node 包管理器解析先接受真实 `.exe` / `.com`，再检查相邻的
`npm.cmd`、`pnpm.cmd` 或 `yarn.cmd`。确认同目录存在 `node.exe` 后，产品直接
运行 npm CLI 或 Corepack 的 JavaScript 入口，不把脚本参数拼进 `cmd.exe`。
这条路径保留批处理包装器的项目兼容性，同时避免额外的命令行参数插值。

## 项目动作

| 类型 | 识别与动作 |
|---|---|
| Rust | Cargo 项目标记；Check / Test；Run 按明确 package / binary 目标生成，携带该 bin 声明的 required-features |
| Maven | pom.xml；Test / Package，优先 mvnw |
| Gradle | Gradle 标记；Build / Test，优先 gradlew |
| Node | package.json 声明 scripts；按 packageManager / 锁文件选择 npm、pnpm、yarn |
| Spring Boot | 项目明确声明插件能力时，提供对应 Maven / Gradle Run |

Provider 只做标记与有界元数据读取，动态 Action 工厂基于已识别 Context 生成明确目标。执行重新检查目录、项目标记、工具和候选资格，不能把未知 shell 文本当作命令。

清单入口完成字段和数量检查后，Node 包管理器保持为枚举。内部快照只携带动作生成所需的包管理器 / 脚本名或 package / binary 标识，不复制执行时会重新读取的路径与 feature 列表。通用 Context 的字符串属性仍需要编解码，但内部元数据解码只还原类型，不重复检查同一批脚本名、数量或能力标记；这份快照不持久化，不单独维护版本字段。

Cargo Run 在执行时重新读取目标清单，将 `required-features` 解析为字符串列表，再以 `--features` 启用这些 feature，保留 Cargo 默认 feature 行为；未声明时使用原有运行参数。

开发任务进入 ExecutionSessionManager。启动成功后新建或复用 Running Tasks，
并选中本次 `execution_session_id`；菜单栏或 Windows 托盘的任务入口查看状态、stdout / stderr、
退出码、停止和输出复制。关闭窗口或 Launcher 不停止已启动任务，退出应用会
停止任务。Windows 可解析项目的 `.cmd` / `.bat` 包装器，并通过 Job Object 管理进程树。当前提供后台进程会话，PTY、交互式终端和应用重启后任务恢复尚未接入。

## 模块与验证

Git 与开发项目属于编译内功能模块，可在 Settings → Features 关闭；识别器、动作、快捷键资格一起撤销。模块静态声明所需能力，命令经 HostServices 检查该声明和 Host 允许列表；不走第三方插件的安装批准 / 热加载流程。操作系统调用留在 Platform。

回归包含临时 Git 仓库、worktree、remote 歧义 / 地址重写、失败不复制 / 不计 Usage、项目识别 / 动态目标、排队失效、进程取消与有界输出。真实 Maven / Gradle / Node / Cargo 工具的历史验收见 [V0.5 收尾](archive/v0.5-closeout.md)；不能据此标记新包的全部 GUI 与工具矩阵已验证。
