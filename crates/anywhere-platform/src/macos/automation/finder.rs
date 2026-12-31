use super::{
    check_capacity, element_at, property_specifier, tag, Client, Desc, FSRef, Failure,
    ERR_AE_COERCION_FAIL, TYPE_ALIAS, TYPE_CHAR, TYPE_FILE_URL, TYPE_FS_REF, TYPE_OBJECT_SPECIFIER,
    TYPE_UNICODE_TEXT, TYPE_UTF8_TEXT,
};
use crate::ApplicationInfo;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{ns_string, NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask};
use std::{os::raw::c_long, time::Duration};

const FINDER_BUNDLE_ID: &str = "com.apple.finder";
const CLASS_WINDOW: u32 = tag(b"cwin");
const PROP_TARGET: u32 = tag(b"fvtg");
const PROP_SELECTION: u32 = tag(b"sele");
const PROP_URL: u32 = tag(b"pURL");

pub(crate) fn application_directory(
    application: &ApplicationInfo,
    timeout: Duration,
    capacity: u32,
) -> anyhow::Result<String> {
    let application = resolved_application(application).map_err(Failure::into_anyhow)?;
    let client = Client::new(&application, timeout).map_err(Failure::into_anyhow)?;
    application_directory_with_client(&client, capacity).map_err(Failure::into_anyhow)
}

fn application_directory_with_client(
    client: &Client<'_>,
    capacity: u32,
) -> Result<String, Failure> {
    if client.element_count(CLASS_WINDOW, None)? == 0 {
        let desktop = desktop_directory()?;
        check_capacity(&desktop, capacity)?;
        return Ok(format!("{desktop}\n"));
    }
    let window = element_at(CLASS_WINDOW, None, 1)?;
    let target_specifier = property_specifier(Some(&window), PROP_TARGET)?;
    let reply = match client.get(&target_specifier) {
        Ok(reply) => reply,
        Err(error) if error.is_missing_object() => return Ok("\n".to_owned()),
        Err(error) => return Err(error),
    };
    let Some(target) = reply.direct_object()? else {
        return Ok("\n".to_owned());
    };
    let path = match value_to_path(client, &target, 0) {
        Ok(Some(path)) => path,
        Ok(None) => return Ok("\n".to_owned()),
        Err(error) if error.is_missing_object() => return Ok("\n".to_owned()),
        Err(error) => return Err(error),
    };
    check_capacity(&path, capacity)?;
    Ok(format!("{path}\n"))
}

pub(crate) fn selected_paths(
    application: &ApplicationInfo,
    timeout: Duration,
    capacity: u32,
    max_items: usize,
) -> anyhow::Result<String> {
    let application = resolved_application(application).map_err(Failure::into_anyhow)?;
    let client = Client::new(&application, timeout).map_err(Failure::into_anyhow)?;
    selected_paths_with_client(&client, capacity, max_items).map_err(Failure::into_anyhow)
}

fn selected_paths_with_client(
    client: &Client<'_>,
    capacity: u32,
    max_items: usize,
) -> Result<String, Failure> {
    let selection_specifier = property_specifier(None, PROP_SELECTION)?;
    let reply = client.get(&selection_specifier)?;
    let items = match reply.direct_object()? {
        Some(value) => value.into_list_items_limited(max_items)?,
        None => Vec::new(),
    };
    let mut output = items.len().to_string();
    for item in &items {
        let Some(path) = value_to_path(client, item, 0)? else {
            return Err(Failure::Status(ERR_AE_COERCION_FAIL));
        };
        if path.contains('\0') {
            return Err(Failure::Status(ERR_AE_COERCION_FAIL));
        }
        output.push('\0');
        output.push_str(&path);
    }
    check_capacity(&output, capacity)?;
    output.push('\n');
    Ok(output)
}

fn resolved_application(application: &ApplicationInfo) -> Result<ApplicationInfo, Failure> {
    if application.pid != 0 || application.instance_id.is_some() {
        return Ok(application.clone());
    }
    if application.bundle_id != FINDER_BUNDLE_ID {
        return Err(Failure::Unavailable);
    }
    autoreleasepool(|_| {
        let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            ns_string!("com.apple.finder"),
        );
        if applications.count() != 1 {
            return Err(Failure::Unavailable);
        }
        let running = applications.firstObject().ok_or(Failure::Unavailable)?;
        let pid = running.processIdentifier();
        let instance = super::identity::instance(pid).ok_or(Failure::Unavailable)?;
        Ok(ApplicationInfo {
            pid,
            instance_id: Some(instance),
            ..application.clone()
        })
    })
}

fn desktop_directory() -> Result<String, Failure> {
    autoreleasepool(|_| {
        let manager = NSFileManager::defaultManager();
        let url = manager
            .URLForDirectory_inDomain_appropriateForURL_create_error(
                NSSearchPathDirectory::DesktopDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                None,
                false,
            )
            .map_err(|_| Failure::Unavailable)?;
        url.path()
            .map(|path| path.to_string())
            .ok_or(Failure::Unavailable)
    })
}

fn value_to_path(
    client: &Client<'_>,
    value: &Desc,
    depth: usize,
) -> Result<Option<String>, Failure> {
    if depth > 2 || value.is_missing()? {
        return Ok(None);
    }
    match value.kind() {
        TYPE_FILE_URL => file_url_descriptor_path(value),
        TYPE_FS_REF => fsref_descriptor_path(value),
        TYPE_ALIAS => alias_descriptor_path(value),
        TYPE_OBJECT_SPECIFIER => {
            let Some(property_value) = client.read_property(Some(value), PROP_URL)? else {
                return Ok(None);
            };
            if property_value.kind() == TYPE_OBJECT_SPECIFIER {
                return Ok(None);
            }
            value_to_path(client, &property_value, depth + 1)
        }
        TYPE_UTF8_TEXT | TYPE_UNICODE_TEXT | TYPE_CHAR => {
            let Some(text) = value.to_text_opt()? else {
                return Ok(None);
            };
            text_to_path(&text)
        }
        _ => {
            if let Ok(url) = value.coerce(TYPE_FILE_URL) {
                if let Ok(Some(path)) = file_url_descriptor_path(&url) {
                    return Ok(Some(path));
                }
            }
            if let Ok(text) = value.coerce(TYPE_UTF8_TEXT) {
                if let Some(text) = text.to_text_opt()? {
                    return text_to_path(&text);
                }
            }
            Ok(None)
        }
    }
}

fn text_to_path(text: &str) -> Result<Option<String>, Failure> {
    if text.is_empty() || text == "missing value" {
        return Ok(None);
    }
    if text.starts_with('/') {
        return Ok(Some(text.to_owned()));
    }
    match url::Url::parse(text) {
        Ok(url) if url.scheme().eq_ignore_ascii_case("file") => url_to_path(&url),
        _ => Ok(None),
    }
}

fn file_url_descriptor_path(value: &Desc) -> Result<Option<String>, Failure> {
    let bytes = value.bytes()?;
    let text = std::str::from_utf8(&bytes).map_err(|_| Failure::Status(ERR_AE_COERCION_FAIL))?;
    match url::Url::parse(text) {
        Ok(url) if url.scheme().eq_ignore_ascii_case("file") => url_to_path(&url),
        _ => Ok(None),
    }
}

fn url_to_path(url: &url::Url) -> Result<Option<String>, Failure> {
    let path = url
        .to_file_path()
        .map_err(|_| Failure::Status(ERR_AE_COERCION_FAIL))?;
    path.into_os_string()
        .into_string()
        .map(Some)
        .map_err(|_| Failure::Status(ERR_AE_COERCION_FAIL))
}

fn fsref_descriptor_path(value: &Desc) -> Result<Option<String>, Failure> {
    let bytes = value.bytes()?;
    if bytes.len() < 80 {
        return Ok(None);
    }
    let mut hidden = [0u8; 80];
    hidden.copy_from_slice(&bytes[..80]);
    fsref_bytes_to_path(&hidden)
}

fn fsref_bytes_to_path(hidden: &[u8; 80]) -> Result<Option<String>, Failure> {
    let fsref = FSRef { hidden: *hidden };
    let mut buffer = [0u8; 4096];
    // SAFETY: `fsref` is a valid 80-byte FSRef and `buffer` is a writable buffer
    // whose full length is passed to FSRefMakePath.
    let status = unsafe { super::FSRefMakePath(&fsref, buffer.as_mut_ptr(), buffer.len() as u32) };
    if status != 0 {
        return Ok(None);
    }
    let end = buffer
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(buffer.len());
    String::from_utf8(buffer[..end].to_vec())
        .map(Some)
        .map_err(|_| Failure::Status(ERR_AE_COERCION_FAIL))
}

fn alias_descriptor_path(value: &Desc) -> Result<Option<String>, Failure> {
    if let Ok(url) = value.coerce(TYPE_FILE_URL) {
        if let Ok(Some(path)) = file_url_descriptor_path(&url) {
            return Ok(Some(path));
        }
    }
    if let Ok(fsref) = value.coerce(TYPE_FS_REF) {
        if let Ok(Some(path)) = fsref_descriptor_path(&fsref) {
            return Ok(Some(path));
        }
    }

    let bytes = value.bytes()?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let byte_count = c_long::try_from(bytes.len()).map_err(|_| Failure::Unavailable)?;
    // SAFETY: NewHandle allocates a relocatable handle of exactly `byte_count`
    // bytes and returns null on allocation failure.
    let handle = unsafe { super::NewHandle(byte_count) };
    if handle.is_null() {
        return Ok(None);
    }
    struct HandleGuard(*mut *mut std::ffi::c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            // SAFETY: the guard owns the non-null handle returned by NewHandle.
            unsafe {
                super::DisposeHandle(self.0);
            }
        }
    }
    let _guard = HandleGuard(handle);
    // SAFETY: the handle owns `byte_count` writable bytes and is non-null.
    let data = unsafe { *handle };
    if data.is_null() {
        return Ok(None);
    }
    // SAFETY: `data` points to at least `bytes.len()` writable bytes and does
    // not overlap the Rust-owned alias descriptor buffer.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len());
    }
    let mut target = FSRef { hidden: [0; 80] };
    let mut changed = 0u8;
    // SAFETY: `handle` is a valid AliasHandle whose bytes contain the alias
    // record. The target FSRef and changed flag are valid writable outputs, and
    // the guard disposes the handle even if FSResolveAlias relocates its block.
    let status =
        unsafe { super::FSResolveAlias(std::ptr::null(), handle, &mut target, &mut changed) };
    if status != 0 {
        return Ok(None);
    }
    fsref_bytes_to_path(&target.hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_file_urls_and_absolute_text_paths() {
        let url = Desc::from_bytes(
            TYPE_FILE_URL,
            "file:///Users/%E7%94%A8%E6%88%B7/a%20b".as_bytes(),
        )
        .unwrap();
        assert_eq!(
            file_url_descriptor_path(&url).unwrap().as_deref(),
            Some("/Users/用户/a b")
        );
        assert_eq!(
            text_to_path("/Users/u/line\nname").unwrap().as_deref(),
            Some("/Users/u/line\nname")
        );
        assert_eq!(text_to_path("missing value").unwrap(), None);
    }

    #[test]
    fn missing_descriptors_do_not_become_paths() {
        assert!(Desc::empty().is_missing().unwrap());
        let missing =
            Desc::from_tag(super::super::TYPE_TYPE, super::super::TYPE_MISSING_VALUE).unwrap();
        assert_eq!(missing.to_text_opt().unwrap(), None);
    }

    #[test]
    fn missing_object_errors_are_not_confused_with_permission_failures() {
        assert!(Failure::Status(super::super::ERR_AE_NO_SUCH_OBJECT).is_missing_object());
        assert!(Failure::Status(super::super::ERR_AE_COERCION_FAIL).is_missing_object());
        assert!(!Failure::Status(super::super::ERR_AE_DESC_NOT_FOUND).is_missing_object());
    }
}
