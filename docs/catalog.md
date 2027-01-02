# 源码索引

由 [生成脚本](../scripts/generate-docs.py) 生成，请勿手工编辑。

## 工作区直接依赖

| 包 | 运行时依赖的工作区包（含平台条件） |
| --- | --- |
| [anywhere-core](../crates/anywhere-core/Cargo.toml) | anywhere-platform, anywhere-plugin, anywhere-protocol, anywhere-search |
| [anywhere-gpui](../crates/anywhere-gpui/Cargo.toml) | anywhere-core, anywhere-platform, anywhere-protocol |
| [anywhere-platform](../crates/anywhere-platform/Cargo.toml) | 无 |
| [anywhere-plugin](../crates/anywhere-plugin/Cargo.toml) | anywhere-protocol |
| [anywhere-protocol](../crates/anywhere-protocol/Cargo.toml) | 无 |
| [anywhere-search](../crates/anywhere-search/Cargo.toml) | anywhere-protocol |

## 通过 registration.rs 注册的功能

- [application_history](../crates/anywhere-core/src/features/application_history/registration.rs)
- [browser](../crates/anywhere-core/src/features/browser/registration.rs)
- [calculator](../crates/anywhere-core/src/features/calculator/registration.rs)
- [clipboard](../crates/anywhere-core/src/features/clipboard/registration.rs)
- [developer](../crates/anywhere-core/src/features/developer/registration.rs)
- [git](../crates/anywhere-core/src/features/git/registration.rs)
- [saved_directories](../crates/anywhere-core/src/features/saved_directories/registration.rs)
- [snippets](../crates/anywhere-core/src/features/snippets/registration.rs)
- [system_commands](../crates/anywhere-core/src/features/system_commands/registration.rs)
- [text_pad](../crates/anywhere-core/src/features/text_pad/registration.rs)
- [url](../crates/anywhere-core/src/features/url/registration.rs)

## 应用历史来源

| 应用 | 来源 ID |
| --- | --- |
| [Android Studio](../crates/anywhere-core/resources/application-history/android_studio/source.json) | `android_studio` |
| [CLion](../crates/anywhere-core/resources/application-history/clion/source.json) | `clion` |
| [Cursor](../crates/anywhere-core/resources/application-history/cursor/source.json) | `cursor` |
| [DataGrip](../crates/anywhere-core/resources/application-history/datagrip/source.json) | `datagrip` |
| [GoLand](../crates/anywhere-core/resources/application-history/goland/source.json) | `goland` |
| [IntelliJ IDEA](../crates/anywhere-core/resources/application-history/idea/source.json) | `idea` |
| [Obsidian](../crates/anywhere-core/resources/application-history/obsidian/source.json) | `obsidian` |
| [PhpStorm](../crates/anywhere-core/resources/application-history/phpstorm/source.json) | `phpstorm` |
| [PyCharm](../crates/anywhere-core/resources/application-history/pycharm/source.json) | `pycharm` |
| [Rider](../crates/anywhere-core/resources/application-history/rider/source.json) | `rider` |
| [RubyMine](../crates/anywhere-core/resources/application-history/rubymine/source.json) | `rubymine` |
| [RustRover](../crates/anywhere-core/resources/application-history/rustrover/source.json) | `rustrover` |
| [Sublime Text](../crates/anywhere-core/resources/application-history/sublime/source.json) | `sublime` |
| [Visual Studio Code](../crates/anywhere-core/resources/application-history/vscode/source.json) | `vscode` |
| [VS Code Insiders](../crates/anywhere-core/resources/application-history/vscode_insiders/source.json) | `vscode_insiders` |
| [VSCodium](../crates/anywhere-core/resources/application-history/vscodium/source.json) | `vscodium` |
| [WebStorm](../crates/anywhere-core/resources/application-history/webstorm/source.json) | `webstorm` |
| [Windsurf](../crates/anywhere-core/resources/application-history/windsurf/source.json) | `windsurf` |
