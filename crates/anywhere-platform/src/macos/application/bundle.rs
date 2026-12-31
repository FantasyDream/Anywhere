use super::super::aliases::well_known_aliases;
use super::names::names_for_languages;
use crate::BundleApplication;
use anyhow::{bail, Result};
use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSBundle, NSDictionary, NSFileManager, NSLocale, NSString};
use std::collections::HashSet;
use std::path::Path;

pub(super) fn read_bundle(path: &Path) -> Result<Option<BundleApplication>> {
    let path_string = path.to_string_lossy().into_owned();
    if path_string.contains('\0') {
        bail!("application bundle path contains interior NUL");
    }
    autoreleasepool(|_| Ok(read_bundle_inner(&path_string)))
}

fn read_bundle_inner(path_string: &str) -> Option<BundleApplication> {
    let path = NSString::from_str(path_string);
    let bundle = NSBundle::bundleWithPath(&path)?;
    let identifier = bundle.bundleIdentifier()?;
    let bundle_id = identifier.to_string();
    if bundle_id.is_empty() {
        return None;
    }

    let file_name = NSFileManager::defaultManager().displayNameAtPath(&path);
    let raw_info = bundle.infoDictionary();
    let raw_display_name = dictionary_string(raw_info.as_deref(), "CFBundleDisplayName");
    let raw_bundle_name = dictionary_string(raw_info.as_deref(), "CFBundleName");

    let localized = info_string(&bundle, "CFBundleDisplayName")
        .or_else(|| info_string(&bundle, "CFBundleName"));
    let mut name = {
        let name = strip_app_extension(&file_name.to_string());
        (!name.is_empty()).then_some(name)
    }
    .or_else(|| localized.clone())
    .unwrap_or_else(|| path_file_stem(path_string));

    let preferred_languages = NSLocale::preferredLanguages()
        .iter()
        .map(|language| language.to_string())
        .collect::<Vec<_>>();
    let preferred_names = names_for_languages(&bundle, &preferred_languages);
    if let Some(preferred) = preferred_names.first() {
        name = preferred.clone();
    }

    let en_name = names_for_languages(&bundle, &["en".to_owned()])
        .into_iter()
        .next()
        .or_else(|| {
            [
                raw_display_name.clone(),
                raw_bundle_name.clone(),
                Some(path_file_stem(path_string)),
            ]
            .into_iter()
            .flatten()
            .find(|candidate| !candidate.is_empty())
        });
    let zh_name = names_for_languages(&bundle, &["zh-Hans".to_owned()])
        .into_iter()
        .next();

    let mut seen = HashSet::new();
    seen.insert(name.clone());
    let mut aliases = Vec::new();
    for candidate in [
        localized.as_ref(),
        raw_display_name.as_ref(),
        raw_bundle_name.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if seen.insert(candidate.clone()) {
            aliases.push(candidate.clone());
        }
    }
    for candidate in &preferred_names {
        if seen.insert(candidate.clone()) {
            aliases.push(candidate.clone());
        }
    }
    aliases.extend(
        well_known_aliases(&bundle_id)
            .iter()
            .map(|alias| (*alias).to_owned()),
    );
    aliases.retain(|alias| !alias.eq_ignore_ascii_case(&name));

    let resolved_bundle_path = bundle.bundlePath().to_string();
    let bundle_path = if resolved_bundle_path.is_empty() {
        path_string.to_owned()
    } else {
        resolved_bundle_path
    };
    let localized_names = [("en", en_name), ("zh", zh_name)]
        .into_iter()
        .filter_map(|(language, value)| value.map(|value| (language.to_owned(), value)))
        .collect();

    Some(BundleApplication {
        aliases,
        localized_names,
        bundle_id,
        canonical_bundle_id: None,
        name,
        path: Some(bundle_path),
        icon: None,
    })
}

pub(super) fn application_version(bundle_id: &str) -> Option<String> {
    if bundle_id.is_empty() || bundle_id.contains('\0') {
        return None;
    }
    autoreleasepool(|_| {
        let identifier = NSString::from_str(bundle_id);
        let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&identifier)
            .firstObject()?;
        let url = running.bundleURL()?;
        let plist_component = NSString::from_str("Contents/Info.plist");
        let plist_url = url.URLByAppendingPathComponent(&plist_component)?;
        #[allow(deprecated)]
        // SAFETY: `plist_url` is a file URL obtained from the running app's
        // bundle. Malformed, missing, or non-dictionary plists yield nil.
        let info =
            unsafe { NSDictionary::<NSString, AnyObject>::dictionaryWithContentsOfURL(&plist_url) };
        let info = info.or_else(|| NSBundle::bundleWithURL(&url)?.infoDictionary());
        dictionary_string(info.as_deref(), "CFBundleShortVersionString")
            .or_else(|| dictionary_string(info.as_deref(), "CFBundleVersion"))
    })
}

fn dictionary_string(
    info: Option<&objc2_foundation::NSDictionary<NSString, AnyObject>>,
    key: &str,
) -> Option<String> {
    let info = info?;
    let key = NSString::from_str(key);
    let value = info.objectForKey(&key)?;
    value
        .downcast::<NSString>()
        .ok()
        .map(|value| value.to_string())
        .filter(|value| !value.is_empty())
}

fn info_string(bundle: &NSBundle, key: &str) -> Option<String> {
    let key = NSString::from_str(key);
    let value = bundle.objectForInfoDictionaryKey(&key)?;
    value
        .downcast::<NSString>()
        .ok()
        .map(|value| value.to_string())
        .filter(|value| !value.is_empty())
}

fn strip_app_extension(name: &str) -> String {
    if name.to_lowercase().ends_with(".app") && name.len() > 4 {
        name[..name.len() - 4].to_owned()
    } else {
        name.to_owned()
    }
}

fn path_file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned())
}
