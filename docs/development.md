# 开发与构建

在仓库根目录运行命令。使用 rustup 安装 [rust-toolchain.toml](../rust-toolchain.toml) 指定的 Rust、rustfmt 和 Clippy。脚本需要 Python 3.10+，SDK 和示例需要 Node.js 22+ 与 npm。首次运行代码规范检查前执行 `scripts/setup-code-style.sh`，详见[代码规范](code-style.md)。当前产品能力与平台差异见[当前实现](current-implementation.md)。

## macOS

安装 Xcode 命令行工具。默认签名身份为 Anywhere Local Code Signing，首次配置可运行 `scripts/setup-local-signing.sh`，已有签名身份可通过 `ANYWHERE_CODESIGN_IDENTITY` 指定。

```sh
scripts/build-macos.sh
# 本地打包并覆盖安装到 /Applications/Anywhere.app（同时清理 build 目录的重复 LaunchServices 注册）
scripts/install-macos.sh
open /Applications/Anywhere.app
```

[构建脚本](../scripts/build-gpui.sh)编译 release 二进制，复制资源并校验 App 签名。测试包使用 `scripts/package-macos-test.sh build/Anywhere.app`。PKG 和 DMG 由 [安装包脚本](../scripts/package-macos-release.sh)生成，签名和公证条件见脚本及[公证工具](../scripts/notarize-macos.sh)。本地开发签名不能证明公证状态。

### 体积与常驻内存检查

桌面端和 SDK 使用系统字体。macOS 与 Windows 打包时会检查可执行文件是否重新嵌入旧版 Noto Sans SC 或 Fira Mono。使用 `python3 scripts/check_fonts.py <可执行文件路径>` 可单独复查。

使用 [采样脚本](../scripts/macos-memory-sampler.py) 记录同一进程的 physical footprint、历史峰值、RSS 和 CPU。先用活动监视器确认目标 PID，再按场景分别取样。

```sh
python3 scripts/macos-memory-sampler.py --pid 12345 --count 10 --interval 1 --scenario hidden-60s > build/hidden.json
python3 scripts/macos-memory-sampler.py --launch-app build/Anywhere.app --scenario idle-startup --count 3 --interval 1 --warmup 2 --budget scripts/memory-budget.json --output build/macos-memory-report.json
```

对比相同机器、构建配置和操作顺序下的首页、工具打开、隐藏 5 秒及隐藏 60 秒。峰值从进程启动开始累计。`--launch-app` 使用临时隔离的 `ANYWHERE_DATA_DIR` 自动拉起并清理应用；`--budget` 对照 [内存预算](../scripts/memory-budget.json) 判退并在超限时返回非零状态。macOS 工作流会在构建完成后执行该回归门禁。

### macOS 桌面工具

桌面验收、截图和图标生成使用独立的 [Rust 工具包](../scripts/macos-tools/Cargo.toml)。源码目录下的 Python 入口会构建所需工具。测试包自带签名的 `Contents/Helpers/mac-desktop`。正式包不包含这些工具。

```sh
cargo run --locked --manifest-path scripts/macos-tools/Cargo.toml --bin generate-icon -- build/icon_1024.png
python3 scripts/ui-screenshots/capture.py --app build/Anywhere.app --theme light
```

## Windows x64

使用 MSVC 工具链和 Windows SDK，安装 Rust 的 x86_64-pc-windows-msvc 目标。构建命令如下。

```powershell
cargo build -p anywhere-gpui --release --target x86_64-pc-windows-msvc --locked
```

[测试包脚本](../scripts/package-windows-test.py)还需要示例工具目录。[MSI 脚本](../scripts/package-windows-release.py)使用 WiX。完整参数与工具安装见[跨平台工作流](../.github/workflows/portable.yml)。

## 检查

```sh
python3 scripts/generate-docs.py --check
python3 scripts/check-docs.py
cargo test -p anywhere-core --locked
scripts/check-gpui.sh
scripts/check.sh
```

最后两项在 macOS 上运行。GPUI 检查覆盖资源、格式、测试和 Clippy。完整检查还覆盖打包脚本、工作区、插件 SDK 和示例。macOS 桌面自动化入口是 [run.py](../scripts/desktop-acceptance/run.py)，可用 `python3 scripts/desktop-acceptance/run.py list` 查看已实现的场景。在专用交互桌面执行 `python3 scripts/desktop-acceptance/run.py run --all --app /Applications/Anywhere.app --sha256 <64位SHA-256>` 可批量运行脚本场景；运行前会保存并临时切换到 ABC 输入法，结束后恢复原输入法与剪贴板，并在 `build/desktop-acceptance-*` 下输出 `report.json` 与 `report.md`。`run --all` 的通过状态仅覆盖列出的脚本。Windows 测试包提供隔离启动、样例生成和包自检。实机输入法、辅助功能授权与拒绝、前台应用切换、真实菜单执行、Finder/Explorer 选区、浏览器隐私窗口与标签页重排/关闭、窗口焦点及截图权限需要在对应桌面单独验证。

### 单独运行工具集成测试

默认忽略的用例使用真实工具或大目录。先准备 Ripgrep、Node.js、npm、Corepack、Maven 和 Gradle。Spring Boot 与 Gradle 需要适配的 JDK，可在测试终端将 `JAVA_HOME` 指向 JDK 25，并将其 bin 目录放在 PATH 首位。若 Gradle 不在 PATH，可设 `ANYWHERE_TEST_GRADLE_EXECUTABLE` 为其可执行文件的绝对路径。首次运行可能下载依赖。

```sh
cargo test --locked -p anywhere-platform --lib -- --ignored
cargo test --locked -p anywhere-core --lib -- --ignored
cargo test --locked -p anywhere-core --test mvp -- --ignored --test-threads=1
```

## 更新生成文件

| 修改来源 | 更新方式 |
| --- | --- |
| 工作区依赖、功能注册、应用历史来源 | `python3 scripts/generate-docs.py` 刷新[源码索引](catalog.md) |
| 功能注册 | `cargo run -p anywhere-core --example generate_feature_catalog --locked` |
| 设计变量、文件类型、运行策略 | 分别运行 scripts 下的 generate-design-tokens.py、generate-file-types.py、generate-runtime-policies.py |
| resources/localization | 运行 generate-native-localizations.py 和 generate-gpui-localizations.py |
| 插件协议 | 按 [check.sh](../scripts/check.sh) 中的 `generate_web_plugin_schema`、`generate_native_plugin_schema`、`generate_web_path_folding` 和两个 SDK contract 命令生成，更新时去掉末尾的 `-- --check` |
| 内置 JSON Workspace | `python3 scripts/build-web-examples.py --sync-builtin`，再执行 `scripts/check-native-examples.sh` |

编译时嵌入的插件包、协议文件和资源需要随源码保留。Cargo 输出在 target，安装包与临时验证文件在 build。清理前先保存需要留存的本地数据。
