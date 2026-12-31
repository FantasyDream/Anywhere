use objc2::available;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSBundle, NSCharacterSet, NSDictionary, NSLocale, NSString};

const NAME_KEYS: [&str; 2] = ["CFBundleDisplayName", "CFBundleName"];
const MISSING_NAME: &str = "__anywhere_missing_bundle_name__";

pub(super) fn names_for_languages(bundle: &NSBundle, languages: &[String]) -> Vec<String> {
    let use_modern_lookup = available!(macos = 15.4);
    names_for_languages_with_mode(bundle, languages, use_modern_lookup)
}

fn names_for_languages_with_mode(
    bundle: &NSBundle,
    languages: &[String],
    use_modern_lookup: bool,
) -> Vec<String> {
    let keys = NAME_KEYS.map(NSString::from_str);
    let table = NSString::from_str("InfoPlist");
    let missing = NSString::from_str(MISSING_NAME);
    let whitespace = NSCharacterSet::whitespaceAndNewlineCharacterSet();
    let mut names = Vec::new();

    for language in languages {
        let raw_preference = NSString::from_str(language);
        let preference = raw_preference.stringByTrimmingCharactersInSet(&whitespace);
        if preference.length() == 0 {
            continue;
        }

        if use_modern_lookup && available!(macos = 15.4) {
            let localizations = NSArray::from_retained_slice(std::slice::from_ref(&preference));
            for key in &keys {
                let name = bundle.localizedStringForKey_value_table_localizations(
                    key,
                    Some(&missing),
                    Some(&table),
                    &localizations,
                );
                if name.to_string() != MISSING_NAME {
                    push_unique(&mut names, &name);
                }
            }
            continue;
        }

        let preferences = NSArray::from_retained_slice(std::slice::from_ref(&preference));
        let localizations = bundle.localizations();
        let matches = NSBundle::preferredLocalizationsFromArray_forPreferences(
            &localizations,
            Some(&preferences),
        );
        let requested = language_code(&preference);
        for localization in matches.iter() {
            let selected = language_code(&localization);
            let english_fallback =
                requested.as_deref() == Some("en") && localization.to_string() == "English";
            if requested != selected && !english_fallback {
                continue;
            }

            let resource = NSString::from_str("InfoPlist");
            let extension = NSString::from_str("strings");
            let Some(url) = bundle.URLForResource_withExtension_subdirectory_localization(
                Some(&resource),
                Some(&extension),
                None,
                Some(&localization),
            ) else {
                continue;
            };
            #[allow(deprecated)]
            // SAFETY: `url` is a valid file URL and the returned dictionary is
            // retained by objc2; malformed or missing property lists yield nil.
            let Some(entries) =
                (unsafe { NSDictionary::<NSString, AnyObject>::dictionaryWithContentsOfURL(&url) })
            else {
                continue;
            };
            for key in &keys {
                let Some(candidate) = entries.objectForKey(key) else {
                    continue;
                };
                if let Ok(name) = candidate.downcast::<NSString>() {
                    push_unique(&mut names, &name);
                }
            }
        }
    }

    names
}

fn push_unique(names: &mut Vec<String>, name: &NSString) {
    let value = name.to_string();
    if value.is_empty() || names.iter().any(|item| item == &value) {
        return;
    }
    names.push(value);
}

fn language_code(identifier: &NSString) -> Option<String> {
    let locale = NSLocale::localeWithLocaleIdentifier(identifier);
    Some(locale.languageCode().to_string()).filter(|language| !language.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct TempApplication {
        _root: tempfile::TempDir,
        path: PathBuf,
    }

    impl TempApplication {
        fn localized() -> Self {
            let root = tempfile::tempdir().expect("temporary application directory");
            let path = root.path().join("Test.app");
            let contents = path.join("Contents");
            for locale in ["en", "zh-Hans"] {
                let directory = contents.join(format!("Resources/{locale}.lproj"));
                fs::create_dir_all(&directory).expect("create localization fixture");
                let (display, name) = if locale == "en" {
                    ("Test Application", "Test")
                } else {
                    ("测试应用", "测试")
                };
                write_plist(
                    &directory.join("InfoPlist.strings"),
                    &[("CFBundleDisplayName", display), ("CFBundleName", name)],
                );
            }
            write_plist(
                &contents.join("Info.plist"),
                &[
                    ("CFBundleIdentifier", "test.anywhere.localized-names"),
                    ("CFBundleName", "Test"),
                    ("CFBundlePackageType", "APPL"),
                ],
            );
            Self { _root: root, path }
        }
    }

    fn write_plist(path: &Path, entries: &[(&str, &str)]) {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\"><dict>\n",
        );
        for (key, value) in entries {
            xml.push_str(&format!("<key>{key}</key><string>{value}</string>\n"));
        }
        xml.push_str("</dict></plist>\n");
        fs::write(path, xml).expect("write plist fixture");
    }

    fn fixture_names(path: &Path, languages: &str, modern: bool) -> Vec<String> {
        let path = NSString::from_str(&path.to_string_lossy());
        let Some(bundle) = NSBundle::bundleWithPath(&path) else {
            return Vec::new();
        };
        let languages = languages.split(',').map(str::to_owned).collect::<Vec<_>>();
        names_for_languages_with_mode(&bundle, &languages, modern)
    }

    #[test]
    fn reads_all_requested_languages_in_order() {
        let fixture = TempApplication::localized();
        for modern in [false, true] {
            assert_eq!(
                fixture_names(&fixture.path, "zh-Hans-CN", modern)
                    .first()
                    .map(String::as_str),
                Some("测试应用")
            );
            assert_eq!(
                fixture_names(&fixture.path, "en", modern)
                    .first()
                    .map(String::as_str),
                Some("Test Application")
            );
            let both = fixture_names(&fixture.path, "zh-Hans,en", modern);
            assert!(both.iter().any(|name| name == "测试应用"));
            assert!(both.iter().any(|name| name == "Test Application"));
            assert_eq!(
                fixture_names(&fixture.path, "en,zh-Hans", modern)
                    .first()
                    .map(String::as_str),
                Some("Test Application")
            );
            assert!(fixture_names(Path::new("/nonexistent/Anywhere.app"), "zh", modern).is_empty());
        }
    }

    #[test]
    fn bundle_metadata_exposes_localized_names_and_path() {
        let fixture = TempApplication::localized();
        let application = super::super::bundle::read_bundle(&fixture.path)
            .expect("read bundle")
            .expect("bundle metadata");
        assert_eq!(
            application.localized_names.get("zh").map(String::as_str),
            Some("测试应用")
        );
        assert_eq!(
            application.localized_names.get("en").map(String::as_str),
            Some("Test Application")
        );
        assert_eq!(
            fs::canonicalize(application.path.expect("bundle path")).unwrap(),
            fixture.path.canonicalize().unwrap()
        );
    }

    #[test]
    fn modern_lookup_reads_system_application_metadata_when_available() {
        if !available!(macos = 15.4) {
            return;
        }
        let applications = [
            ("/System/Applications/Reminders.app", "提醒事项"),
            (
                "/System/Applications/Utilities/Activity Monitor.app",
                "活动监视器",
            ),
            ("/System/Applications/Calculator.app", "计算器"),
        ];
        for (path, expected_zh) in applications {
            if !Path::new(path).exists() {
                continue;
            }
            let names = fixture_names(Path::new(path), "zh-Hans", true);
            assert_eq!(names.first().map(String::as_str), Some(expected_zh));
            let application = super::super::bundle::read_bundle(Path::new(path))
                .expect("read system bundle")
                .expect("system bundle metadata");
            assert_eq!(
                application.localized_names.get("zh").map(String::as_str),
                Some(expected_zh)
            );
            assert!(application
                .localized_names
                .get("en")
                .is_some_and(|name| !name.is_empty()));
        }
    }
}
