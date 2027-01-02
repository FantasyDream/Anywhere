//! Cross-platform well-known application search aliases shared by macOS and Windows.
pub(crate) fn well_known_aliases(bundle_id: &str) -> &'static [&'static str] {
    match bundle_id {
        "com.apple.finder" => &["访达"],
        "com.microsoft.Explorer" => &["资源管理器", "文件资源管理器", "Explorer"],
        "com.apple.Safari" => &["浏览器"],
        "com.google.Chrome" => &["谷歌浏览器", "Chrome"],
        "com.google.Chrome.canary" => &["谷歌浏览器"],
        "com.microsoft.edgemac" => &["Edge", "微软浏览器", "浏览器"],
        "org.mozilla.firefox" => &["火狐浏览器", "Firefox"],
        "com.brave.Browser" => &["Brave", "浏览器"],
        "com.apple.Terminal" | "com.googlecode.iterm2" => &["终端"],
        "com.microsoft.WindowsTerminal" => &["终端", "Windows Terminal", "WT"],
        "com.microsoft.PowerShell" => &["终端", "PowerShell"],
        "com.microsoft.VSCode" => &["代码", "VSCode"],
        "com.microsoft.VSCodeInsiders" => &["代码", "VSCode Insiders"],
        "com.todesktop.230313mzl4w4u92" => &["Cursor", "代码"],
        "com.exafunction.windsurf" => &["Windsurf", "代码"],
        "md.obsidian" => &["Obsidian", "笔记"],
        "com.apple.Notes" => &["备忘录"],
        "com.microsoft.Notepad" => &["记事本", "Notepad"],
        "com.apple.mail" => &["邮件"],
        "com.apple.iCal" => &["日历"],
        "com.apple.Preview" => &["预览"],
        "com.apple.Music" => &["音乐"],
        "com.apple.Photos" => &["照片"],
        "com.apple.MobileSMS" => &["信息"],
        "com.apple.calculator" | "com.microsoft.Calculator" => &["计算器", "Calculator"],
        "com.apple.Maps" => &["地图"],
        "com.apple.AppStore" => &["应用商店"],
        "com.apple.systempreferences" | "com.apple.systemsettings" => &["系统设置", "系统偏好设置"],
        "com.apple.TextEdit" => &["文本编辑"],
        "com.tencent.xinWeChat" => &["微信", "WeChat"],
        "com.tencent.qq" => &["QQ"],
        "com.alibaba.DingTalkMac" => &["钉钉", "DingTalk"],
        "com.larksuite.ingee" | "com.electron.lark" | "com.lark.suite" => &["飞书", "Lark"],
        "ru.keepcoder.Telegram" => &["电报", "Telegram"],
        "com.tinyspeck.slackmacgap" => &["Slack"],
        "com.apple.dt.Xcode" => &["Xcode"],
        "com.apple.iWork.Pages" => &["文稿"],
        "com.apple.iWork.Numbers" => &["表格"],
        "com.apple.iWork.Keynote" => &["演示"],
        "com.microsoft.Word" => &["Word", "文档"],
        "com.microsoft.Excel" => &["Excel", "表格"],
        "com.microsoft.Powerpoint" => &["PPT", "PowerPoint", "演示"],
        "us.zoom.xos" => &["Zoom"],
        "notion.id" => &["Notion", "笔记"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_localized_search_aliases_are_preserved() {
        assert!(well_known_aliases("com.apple.finder").contains(&"访达"));
        assert!(well_known_aliases("com.google.Chrome").contains(&"谷歌浏览器"));
        assert!(well_known_aliases("com.microsoft.edgemac").contains(&"Edge"));
        assert!(well_known_aliases("com.microsoft.WindowsTerminal").contains(&"终端"));
        assert!(well_known_aliases("com.lark.suite").contains(&"飞书"));
        assert!(well_known_aliases("test.unknown").is_empty());
    }
}
