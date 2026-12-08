# 桌面开发包与发布检查

当前发布覆盖 macOS 15+ Apple Silicon / Intel 与 Windows 11 x64。GitHub Release
只发布正常安装程序、对应 SHA-256 和 provenance。macOS 正式包生成安装到
`/Applications` 的签名 `.pkg` 和拖放式 `.dmg`，Windows 生成 MSI。测试 ZIP
内置桌面验收工具、数据生成器、测量程序、插件 SDK、隔离启动器和来源清单，
只保留在本地构建与 Actions 产物中。Windows x64 的构建和运行状态见
[Windows 指南](windows.md#构建与打包)和 [Windows 功能进度](windows-progress.md)。

没有公信签名凭据时，只发布标明签名状态的安装程序开发预览。两个安装程序入口
均通过显式 `--development-preview` 生成独立的 `Anywhere-preview-*` 产物，
不改变正式入口的默认签名要求。macOS App / DMG 使用持久开发签名，PKG 未签名，
均未公证；Windows MSI 未做 Authenticode 签名。测试 ZIP 继续供本地验收使用，
不进入 GitHub Release。

## 1. 确认范围与版本

- 核对 PR / commit、工作树和目标分支；不要混入未审查的本机修改。
- 更新 [CHANGELOG](../CHANGELOG.md) 以及[当前验收](mvp-gpui.md)中的范围、证据
  和未验证项。
- Cargo workspace 版本与 `crates/anywhere-gpui/macos/Info.plist` 的
  `CFBundleShortVersionString` 必须一致；构建号必须是十进制字符串。
- 产品身份固定为：

```text
Name:       Anywhere
Bundle ID:  dev.anywhere.launcher
Executable: Contents/MacOS/Anywhere
Minimum OS: macOS 15.0
```

```bash
python3 scripts/check-versions.py
scripts/check-gpui.sh
scripts/check.sh
```

只有所有必需检查通过后才构建。工程检查不能替代 IME、Accessibility、VoiceOver、
Quick Look、WebView 或性能验收。

## 2. 构建、签名与打包

```bash
ANYWHERE_APP_OUTPUT="$PWD/build/Anywhere-dev.app" scripts/build-macos.sh
scripts/package-plugin-sdk.sh
ANYWHERE_TEST_PLUGIN_SDK_DIR="$PWD/build/plugin-sdk" \
  scripts/package-macos-test.sh build/Anywhere-dev.app
```

构建默认使用 `Anywhere Local Code Signing`，也可通过
`ANYWHERE_CODESIGN_IDENTITY` 指定已有身份。本机签名不是 Developer ID，也不能
代替公证。首次建立身份见[开发指南](development.md#本机构建)。

构建流程：

1. 检查本地化、设计 tokens、entitlements 和 Info.plist。
2. 编译 workspace 版本 `anywhere-gpui` release 二进制。
3. 复制二进制、图标、原生文案与许可证。
4. 写入版本和构建号，签名并执行 deep strict 验证。macOS Release 的 `.app.dSYM`
   放在 App 旁边；用 `dwarfdump --uuid` 核对它与主程序的 UUID。

`scripts/package-macos-test.sh` 生成 `Anywhere-test.app` 和
`Anywhere-test-macos-<arch>.zip`。它在签名前加入 `QA/`，记录测试包标记、源码
来源和嵌入资源。`QA/run-app.sh` 使用独立数据与插件目录启动，`QA/self_test.py`
检查签名、manifest、验收脚本和夹具生成器。示例：

```bash
cd build
shasum -a 256 -c Anywhere-test-macos-arm64.zip.sha256
python3 Anywhere-test.app/Contents/Resources/QA/self_test.py
```

`scripts/package-macos-release.sh` 只接受 Developer ID Application 签名、启用
Hardened Runtime 并带安全时间戳的 App，并要求
`ANYWHERE_INSTALLER_SIGN_IDENTITY`。它生成 Developer ID Installer 签名的
`.pkg` 和签名的 `.dmg`。正式候选流程先公证并装订 App，再制作 PKG / DMG，
分别公证两个产物并装订票据，最后用 `spctl` 验证 Gatekeeper，再生成 provenance
与校验和。示例：

```bash
export ANYWHERE_CODESIGN_IDENTITY='Developer ID Application: <name> (<team>)'
export ANYWHERE_INSTALLER_SIGN_IDENTITY='Developer ID Installer: <name> (<team>)'
ANYWHERE_MACOS_DISTRIBUTION=developer-id scripts/build-macos.sh
scripts/notarize-macos.sh build/Anywhere.app build/app-notarization.json
scripts/package-macos-release.sh build/Anywhere.app
scripts/notarize-macos.sh build/Anywhere-macos-arm64.pkg \
  build/installer-notarization.json
scripts/notarize-macos.sh build/Anywhere-macos-arm64.dmg \
  build/disk-image-notarization.json
# 公证后重新生成校验和；发布时使用下文的正式候选工作流。
cd build
shasum -a 256 -c Anywhere-macos-arm64.pkg.sha256
shasum -a 256 -c Anywhere-macos-arm64.dmg.sha256
```

Intel 机器使用实际生成的文件名。当前脚本构建本机架构，不保证 universal binary。
PKG 固定安装到 `/Applications/Anywhere.app` 并整体替换旧 Bundle，不查找或更新其他
目录中的测试副本。正式入口拒绝带测试标记或 QA 资源的 App。

安装程序开发预览使用同一普通 App，不包含 QA 资源：

```bash
scripts/build-macos.sh
scripts/package-macos-release.sh build/Anywhere.app --development-preview
```

输出为 `Anywhere-preview-macos-<arch>.pkg` / `.dmg` 与对应校验和。
Windows 在原 MSI 命令后加 `--development-preview`，输出到 `build/windows-preview/`。
这两种预览只允许作为 GitHub pre-release 发布。

## 3. 包结构检查

```bash
codesign --verify --deep --strict build/Anywhere-preview.app
plutil -lint build/Anywhere-preview.app/Contents/Info.plist
otool -L build/Anywhere-preview.app/Contents/MacOS/Anywhere
```

另外检查：

- `CFBundleIdentifier` 是 `dev.anywhere.launcher`；
- `CFBundleExecutable` 是 `Anywhere`；
- `LSMinimumSystemVersion` 是 `15.0`；
- App 中不存在其他 UI framework、跨语言桥接动态库或旧产品可执行文件；
- 签名身份在重复构建间保持稳定；
- `Contents/Resources/Licenses/` 包含项目 MIT 文本；
- 数据目录仍解析到 `~/Library/Application Support/Anywhere/`。

## 4. 物理桌验

正常退出旧 App，再启动指定新 App，确认实际运行版本。至少执行
[物理桌验矩阵](mvp-gpui.md#物理桌验矩阵)：

- 中文 IME 中文字符、候选窗、Enter、Esc 与方向键；
- 菜单栏搜索图标、全局热键和主窗口隐藏 / 恢复；
- 独立 Clipboard Shelf 的复用、关闭、失焦与置顶；
- Quick Look 打开、关闭、唤醒与输入焦点恢复；
- WebView 固定 origin、IPC、ack、替换与 teardown；
- Accessibility 权限缺失与授予后的菜单行为；
- 登录项注册、批准与关闭；
- 材质、Reduce Transparency、主题、缩放和布局；
- VoiceOver 按 UI-011 验收。开发预览可记录缺口，正式分发需完成辅助技术矩阵。

记录设备、macOS、架构、构建号、数据目录、真实输入与未验证项。只使用脱敏材料；
不要让自动化意外执行真实业务动作。未执行项按清单记录为 Pending 或 Blocked。

## 插件 SDK 资产

从同一工作树运行 `scripts/package-plugin-sdk.sh`，该命令核对 `npm pack --json`
列出的内容并生成 SHA-256。macOS Checks 工作流上传 `Anywhere-plugin-sdk-<commit>`
产物。发布 API 2 宿主时，从该提交的 Actions 产物下载 SDK，将 `.tgz` 与
`.tgz.sha256` 一起提供给本地插件开发者。SDK 不附到 GitHub Release。发行流程
仍从同一提交的 Actions 产物读取 SDK，并重跑
[仓库外模板检查](../scripts/check-plugin-starter.sh)。将下载路径设置为 `ANYWHERE_SDK_ARCHIVE`。

## 5. GitHub 打包

Actions 中手动运行 **macOS checks**，或：

```bash
gh workflow run macos.yml --ref main
```

PR / push 只执行 macOS 检查。手动运行在完整检查通过后分别构建 Apple Silicon 与
Intel 测试包，默认上传 `Anywhere-Test-macOS-*`、ZIP、SHA-256、QA 内容和独立
`.app.dSYM`，同时包含独立命名的安装程序开发预览和 `channel=preview` provenance。
设置 `release_candidate=true` 后上传 `Anywhere-RC-macOS-*`、
Developer ID 签名并公证的 PKG / DMG、SHA-256 和 provenance。Windows ZIP 与
SHA-256 由 **Cross-platform compilation** 工作流生成。

仓库 Secrets 需要 `ANYWHERE_CI_SIGNING_P12` 与
`ANYWHERE_CI_SIGNING_PASSWORD`。工作流使用临时 keychain 中的独立
**Anywhere CI Development** 自签身份，运行后清理。CI 开发签名不是
Developer ID / 公证。

Actions 中的测试 ZIP 使用 `Anywhere CI Development` 签名；安装程序开发预览另行生成，并在发布阶段排除测试 ZIP。正式包必须同时
具有 Developer ID Application 与 Developer ID Installer 身份，不允许退化为
未签名 PKG。

## 正式候选包

在 GitHub Actions 的 `macos-release` 与 `windows-release` 环境中配置各自的
发布凭据，并将环境的部署范围限制到受信任的主分支或发布标签。使用同一受测提交
运行两个工作流，在 **Actions** 下载含完整源码 SHA 的 `Anywhere-RC-*` 产物。
[GitHub 环境配置](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments)

### macOS Developer ID 与公证

- `macos-release` 的 Secrets 为 `ANYWHERE_DEVELOPER_ID_P12`（base64 编码的
  Developer ID Application 证书、私钥和所需证书链）、
  `ANYWHERE_DEVELOPER_ID_PASSWORD`、`ANYWHERE_DEVELOPER_ID_INSTALLER_P12`
  （Developer ID Installer 证书、私钥和证书链）、
  `ANYWHERE_DEVELOPER_ID_INSTALLER_PASSWORD`、
  `ANYWHERE_NOTARY_KEY`（base64 编码的 App Store Connect 团队 API 私钥 .p8）、
  `ANYWHERE_NOTARY_KEY_ID` 和 `ANYWHERE_NOTARY_ISSUER`。
- 手动运行 **macOS checks**，将 `release_candidate` 设为 `true`。工作流在两种架构
  的 runner 上启用 Hardened Runtime 和安全时间戳，生成并签名 PKG / DMG，
  App、PKG、DMG 分别提交 Apple 公证并装订票据。provenance 记录三个公证提交 ID。安装
  provenance 中的 PKG 前先核对 SHA-256 和 Gatekeeper 评估。
  [Apple 公证流程](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow/)

### Windows Authenticode 与 MSI

- `windows-release` 使用 Azure Artifact Signing 的 Public Trust 证书配置文件。
  配置 `AZURE_CLIENT_ID` Secret 和 `AZURE_TENANT_ID`、`AZURE_SUBSCRIPTION_ID`、
  `ANYWHERE_SIGNING_ENDPOINT`、`ANYWHERE_SIGNING_ACCOUNT` 和 `ANYWHERE_SIGNING_PROFILE`
  Variables。将 **Artifact Signing Certificate Profile Signer** 角色授予 OIDC
  身份，并将默认的联邦 subject 绑定到
  `repo:FantasyDream/Anywhere:environment:windows-release`。
  [Artifact Signing OIDC](https://github.com/Azure/artifact-signing-action/blob/main/docs/OIDC.md)
- 手动运行 **Cross-platform compilation**，将 `release_candidate` 设为 `true`。
  正式产物只包含使用已签名 EXE 的 MSI、SHA-256 与 provenance。默认开发模式
  单独上传带 QA 工具的测试 ZIP。
  MSI 使用 WiX 6.0.2，支持当前用户安装和 Windows Installer 的升级失败回退。
- 使用其他 Authenticode 签名服务时，可在 Windows 构建机上先签署 Release EXE，再生成
  MSI。签署 MSI 后运行验证脚本。签名时为 EXE 和 MSI 都提供 RFC 3161 时间戳。
  [SignTool 指南](https://learn.microsoft.com/en-us/windows/win32/seccrypto/using-signtool-to-sign-a-file)

```powershell
dotnet tool install wix --version 6.0.2 --tool-path build/wix
./build/wix/wix.exe extension add -g WixToolset.UI.wixext/6.0.2
python scripts/package-windows-release.py target/x86_64-pc-windows-msvc/release/anywhere-gpui.exe --wix build/wix/wix.exe
# 签署 build/windows-release/Anywhere-windows-x64.msi 后执行
./scripts/verify-windows-release.ps1 -Executable target/x86_64-pc-windows-msvc/release/anywhere-gpui.exe
```

正式发行前，先在 Actions 候选包上完成对应平台的干净机器安装、保留数据升级、
失败回退、卸载和其他桌面验收。
[macOS 桌验](test-acceptance-macos.md) · [Windows 桌验](test-acceptance-windows.md)

## 6. Release

开发预览记录：

| 版本 | 日期 | 状态 | 资产 |
|---|---|---|---|
| [`v0.15.1`](https://github.com/FantasyDream/Anywhere/releases/tag/v0.15.1) | 2026-12-08 | 安装程序开发预览；macOS 15+ 与 Windows 11 x64 | PKG / DMG / MSI、SHA-256、provenance |
| [`v0.15.0`](https://github.com/FantasyDream/Anywhere/releases/tag/v0.15.0) | 2026-11-29 | GitHub 草稿，保留原标签 | 原草稿资产保持不变 |
| [`v0.14.1`](https://github.com/FantasyDream/Anywhere/releases/tag/v0.14.1) | 2026-11-24 | Pre-release；macOS 15+ arm64 | `Anywhere-macos-arm64.zip`、SHA-256、`package-provenance.json` |
| [`v0.14.0`](https://github.com/FantasyDream/Anywhere/releases/tag/v0.14.0) | 2026-11-18 | Pre-release；macOS 15+ arm64 | `Anywhere-macos-arm64.zip`、SHA-256、`package-provenance.json` |

`v0.14.1` 使用 annotated tag 固定最终源码，未替换历史 `latest`。现存 `latest`
仍是 2026-09-18 的 V0.3 历史预览，不包含当前 GPUI 产品；保留旧 tag 和资产，
不用其数据证明当前 macOS 或 Windows 支持。

上传新版时使用包含语义版本的不可变 annotated tag；构建号保留在 Info.plist
和 provenance 中。tag 一旦发布就不得移动或重写，并保留：

- 对应源码 commit；
- 本机架构；
- 开发预览或正式版的 PKG / DMG / MSI；
- SHA-256；
- 已知限制和物理桌验结果；
- Developer ID / 公证状态的明确说明。

开发预览标为 pre-release。不要上传真实日志、剪贴板数据库、用户路径、签名私钥
或完整 Context。公开正式分发仍需 Developer ID 签名、公证、安装升级、权限身份
和发布安全矩阵；`SECURITY.md` 的私密报告与分支保护也需在 GitHub 设置中启用。

使用已合并到 `main`、且与 `main` 源码树一致的受测提交，以及该提交上通过的 macOS
手动打包和跨平台检查运行。标签可以指向保留在主分支历史中的受测 PR 提交，
不必为只有提交元数据变化的合并提交重复构建。创建 annotated tag 和
pre-release 草稿，然后用两个 Actions run ID 暂存资产：

```bash
VERSION=vX.Y.Z
RELEASE_COMMIT=<tested-commit-merged-into-main>
git fetch origin main
git merge-base --is-ancestor "$RELEASE_COMMIT" origin/main
git diff --exit-code "$RELEASE_COMMIT" origin/main
git tag -a "$VERSION" "$RELEASE_COMMIT" \
  -m "Anywhere $VERSION development preview"
git push origin "$VERSION"
gh release create "$VERSION" --verify-tag --draft \
  --title "Anywhere $VERSION — 多平台开发预览" \
  --notes-file "build/release-notes-$VERSION.md" \
  --prerelease
gh workflow run release-assets.yml --ref "$VERSION" \
  -f macos_run="$MACOS_RUN_ID" -f portable_run="$PORTABLE_RUN_ID"
```

预览暂存流程会在内部校验测试 ZIP、QA manifest、来源提交和 SDK 哈希，但只把安装程序、校验和及 provenance
上传到草稿。流程会重新下载 Release 资产逐字节核对，再用 Actions 下载的 SDK 运行仓库外模板检查。需要用更新后的暂存流程重试已有草稿时，使用 `--ref main` 和
`-f release_tag="$VERSION"`；资产和模板仍按发布标签对应的源码核对。流程通过后发布草稿：

```bash
gh release edit "$VERSION" --draft=false --prerelease --latest=false
```

可从公开发布再次核对任一 macOS 安装程序和签名。以下以 Apple Silicon 为例：

```bash
gh release download "$VERSION" --dir /tmp/anywhere-release \
  --pattern 'Anywhere-*-macos-arm64.*'
cd /tmp/anywhere-release
shasum -a 256 -c Anywhere-preview-macos-arm64.pkg.sha256
shasum -a 256 -c Anywhere-preview-macos-arm64.dmg.sha256
codesign --verify --strict Anywhere-preview-macos-arm64.dmg
```

测试 ZIP 的 QA manifest 与 `channel=test` provenance 只在 Actions 内部核对。
安装程序开发预览使用 `channel=preview`，
独立记录安装程序摘要、未签名状态与匹配普通 EXE 的摘要。稳定 provenance 使用 `channel=release`，
核对 `installer_sha256`、`disk_image_sha256`、Developer ID 签名以及
App / PKG / DMG 三个公证 ID。

### 正式版草稿与资产

验收通过后，创建指向候选提交的版本标签和正式版草稿。在 **Stage release assets**
中选择 `release_kind=stable` 和已通过验收的 `platforms`（`all`、`macos` 或
`windows`）。提供同一提交的 `macos_run`，以及选择 Windows 时的
`portable_run`。仅发布 Windows 时，`macos_run` 可以使用同一提交上只运行检查
的 macOS 工作流，供流程内部取得并校验 SDK 模板。仅发布 macOS 时可留空 `portable_run`。

```bash
gh workflow run release-assets.yml --ref "$VERSION" \
  -f release_kind=stable -f platforms=all \
  -f macos_run="$MACOS_RUN_ID" -f portable_run="$PORTABLE_RUN_ID"
```

工作流按标签核对应用版本和源码提交，检查已选平台的签名状态记录与 SHA-256，
逐字节比较安装程序附件，并在内部验证下载后的 SDK 模板。Release 出现测试 ZIP、
SDK 或其他非安装程序资产时流程会失败。已有同名附件时必须内容一致，工作流会
补传缺失件。改用 `--ref main -f release_tag="$VERSION"` 可以重试已存在的草稿。
验收结论和暂存记录齐备后，手动发布草稿并将正式版设为 GitHub 上的最新发行版。
