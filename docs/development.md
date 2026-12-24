# 开发与构建

在仓库根目录运行命令。使用 rustup 安装 [rust-toolchain.toml](../rust-toolchain.toml) 指定的 Rust、rustfmt 和 Clippy。脚本需要 Python 3.10+，SDK 和示例需要 Node.js 22+ 与 npm。首次运行代码规范检查前执行 `scripts/setup-code-style.sh`，详见[代码规范](code-style.md)。

## macOS

安装 Xcode 命令行工具。默认签名身份为 Anywhere Local Code Signing，首次配置可运行 `scripts/setup-local-signing.sh`，已有签名身份可通过 `ANYWHERE_CODESIGN_IDENTITY` 指定。

```sh
scripts/build-macos.sh
open build/Anywhere.app
```

[构建脚本](../scripts/build-gpui.sh)编译 release 二进制，复制资源并校验 App 签名。测试包使用 `scripts/package-macos-test.sh build/Anywhere.app`。PKG 和 DMG 由 [安装包脚本](../scripts/package-macos-release.sh)生成，签名和公证条件见脚本及[公证工具](../scripts/notarize-macos.sh)。本地开发签名不能证明公证状态。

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

最后两项在 macOS 上运行。GPUI 检查覆盖资源、格式、测试和 Clippy。完整检查还覆盖打包脚本、工作区、插件 SDK 和示例。macOS 桌面自动化入口是 [run.py](../scripts/desktop-acceptance/run.py)，可用 `python3 scripts/desktop-acceptance/run.py list` 查看已实现的场景。在专用交互桌面执行 `python3 scripts/desktop-acceptance/run.py run --all --app /Applications/Anywhere.app --sha256 <64位SHA-256>` 可批量运行脚本场景；运行前会保存并临时切换到 ABC 输入法，结束后恢复原输入法与剪贴板，并在 `build/desktop-acceptance-*` 下输出 `report.json` 与 `report.md`。`run --all` 的通过状态仅覆盖列出的脚本。Windows 测试包提供隔离启动、样例生成和包自检。实机输入法、系统权限和窗口焦点需要在对应桌面验证。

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
| 插件协议 | 按 [check.sh](../scripts/check.sh) 中的 generate_web_plugin_schema、generate_native_plugin_schema 和两个 SDK contract 命令生成，更新时去掉末尾的 `-- --check` |
| 内置 JSON Workspace | `python3 scripts/build-web-examples.py --sync-builtin`，再执行 `scripts/check-native-examples.sh` |

编译时嵌入的插件包、协议文件和资源需要随源码保留。Cargo 输出在 target，安装包与临时验证文件在 build。清理前先保存需要留存的本地数据。
