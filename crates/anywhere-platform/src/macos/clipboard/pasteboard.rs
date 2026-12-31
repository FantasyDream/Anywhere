use std::panic::AssertUnwindSafe;
use std::ptr::NonNull;

use objc2::rc::autoreleasepool;
use objc2::{runtime::NSObjectProtocol, sel};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSProcessInfo, NSString, NSUTF8StringEncoding};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClipboardError {
    Unavailable,
    TooLarge,
    PermissionDenied,
}

struct TextSnapshot {
    utf16_len: usize,
    utf8_len: usize,
}

enum DataSnapshot {
    Denied,
    Missing,
    TooLarge,
    Unavailable,
    Bytes(Vec<u8>),
}

trait PasteboardAccess {
    fn access_behavior(&self) -> isize;
    fn change_count(&self) -> isize;
    fn string(&self, capacity: usize) -> Option<TextSnapshot>;
    fn has_string_type(&self) -> bool;
    fn item_count(&self) -> usize;
    fn data(&self, format: &str, capacity: usize) -> DataSnapshot;
}

struct CocoaPasteboard<'a>(&'a NSPasteboard);

impl PasteboardAccess for CocoaPasteboard<'_> {
    fn access_behavior(&self) -> isize {
        let version = NSProcessInfo::processInfo().operatingSystemVersion();
        let responds = self.0.respondsToSelector(sel!(accessBehavior));
        resolve_access_behavior(version.majorVersion, version.minorVersion, responds, || {
            self.0.accessBehavior().0
        })
    }

    fn change_count(&self) -> isize {
        self.0.changeCount()
    }

    fn string(&self, capacity: usize) -> Option<TextSnapshot> {
        // SAFETY: NSPasteboardTypeString is an immutable framework constant.
        let text = self.0.stringForType(unsafe { NSPasteboardTypeString })?;
        let utf16_len = text.length();
        let utf8_len = if utf16_len > capacity || self.access_behavior() == 3 {
            0
        } else {
            text.lengthOfBytesUsingEncoding(NSUTF8StringEncoding)
        };
        Some(TextSnapshot {
            utf16_len,
            utf8_len,
        })
    }

    fn has_string_type(&self) -> bool {
        let Some(types) = self.0.types() else {
            return false;
        };
        // SAFETY: NSPasteboardTypeString is an immutable framework constant.
        types.containsObject(unsafe { NSPasteboardTypeString })
    }

    fn item_count(&self) -> usize {
        self.0
            .pasteboardItems()
            .map(|items| items.count())
            .unwrap_or(0)
    }

    fn data(&self, format: &str, capacity: usize) -> DataSnapshot {
        let format = NSString::from_str(format);
        let Some(data) = self.0.dataForType(&format) else {
            return DataSnapshot::Missing;
        };
        // A lazy provider may trigger a permission change. Never copy a denied payload.
        if self.access_behavior() != 2 {
            return DataSnapshot::Denied;
        }
        let length = data.length();
        if length > capacity || length > u32::MAX as usize {
            return DataSnapshot::TooLarge;
        }
        if length == 0 {
            return DataSnapshot::Bytes(Vec::new());
        }
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(length).is_err() {
            return DataSnapshot::Unavailable;
        }
        bytes.resize(length, 0);
        // SAFETY: `bytes` has `length` writable bytes, and `getBytes:length:`
        // copies exactly that many bytes from the immutable NSData snapshot.
        unsafe {
            data.getBytes_length(NonNull::from(&mut bytes[0]).cast(), length);
        }
        DataSnapshot::Bytes(bytes)
    }
}

fn with_pasteboard<T>(fallback: T, operation: impl FnOnce(&CocoaPasteboard<'_>) -> T) -> T {
    let result = objc2::exception::catch(AssertUnwindSafe(|| {
        autoreleasepool(|_| {
            let pasteboard = NSPasteboard::generalPasteboard();
            let access = CocoaPasteboard(&pasteboard);
            operation(&access)
        })
    }));
    match result {
        Ok(value) => value,
        Err(_) => fallback,
    }
}

fn resolve_access_behavior(
    major_version: isize,
    minor_version: isize,
    responds: bool,
    read_behavior: impl FnOnce() -> isize,
) -> isize {
    let supports_access_behavior =
        major_version > 15 || (major_version == 15 && minor_version >= 4);
    if !supports_access_behavior {
        return 2;
    }
    if !responds {
        return 0;
    }
    read_behavior()
}

fn history_access_allowed_for(access: &impl PasteboardAccess) -> bool {
    access.access_behavior() == 2
}

fn text_guard_for(
    access: &impl PasteboardAccess,
    capacity: usize,
) -> Result<Option<()>, ClipboardError> {
    if access.access_behavior() == 3 {
        return Err(ClipboardError::PermissionDenied);
    }
    let text = access.string(capacity);
    if access.access_behavior() == 3 {
        return Err(ClipboardError::PermissionDenied);
    }
    let Some(text) = text else {
        return if access.has_string_type() {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(None)
        };
    };
    if text.utf16_len == 0 {
        return Ok(None);
    }
    if text.utf16_len > capacity {
        return Err(ClipboardError::TooLarge);
    }
    if text.utf8_len == 0 {
        return Err(ClipboardError::Unavailable);
    }
    if text.utf8_len > capacity {
        return Err(ClipboardError::TooLarge);
    }
    Ok(Some(()))
}

fn read_format_for(
    access: &impl PasteboardAccess,
    format: &str,
    capacity: usize,
) -> Result<Option<Vec<u8>>, ClipboardError> {
    if access.access_behavior() != 2 {
        return Err(ClipboardError::PermissionDenied);
    }
    let data = access.data(format, capacity);
    if access.access_behavior() != 2 {
        return Err(ClipboardError::PermissionDenied);
    }
    match data {
        DataSnapshot::Denied => Err(ClipboardError::PermissionDenied),
        DataSnapshot::Missing | DataSnapshot::Unavailable => Ok(None),
        DataSnapshot::TooLarge => Err(ClipboardError::TooLarge),
        DataSnapshot::Bytes(bytes) if bytes.len() > capacity || bytes.len() > u32::MAX as usize => {
            Err(ClipboardError::TooLarge)
        }
        DataSnapshot::Bytes(bytes) => Ok(Some(bytes)),
    }
}

pub(crate) fn change_count() -> i64 {
    with_pasteboard(-1, |access| access.change_count() as i64)
}

pub(crate) fn history_access_allowed() -> bool {
    with_pasteboard(false, |access| history_access_allowed_for(access))
}

pub(crate) fn text_guard(capacity: usize) -> Result<Option<()>, ClipboardError> {
    with_pasteboard(Err(ClipboardError::Unavailable), |access| {
        text_guard_for(access, capacity)
    })
}

pub(crate) fn item_count() -> Option<usize> {
    with_pasteboard(None, |access| Some(access.item_count()))
}

pub(crate) fn read_format(
    format: &str,
    capacity: usize,
) -> Result<Option<Vec<u8>>, ClipboardError> {
    with_pasteboard(Ok(None), |access| read_format_for(access, format, capacity))
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    struct TestPasteboard {
        text: RefCell<Option<String>>,
        types: RefCell<Vec<&'static str>>,
        access_behavior: Cell<isize>,
        deny_after_read: Cell<bool>,
        reads: Cell<usize>,
        items: Cell<usize>,
        change_count: Cell<isize>,
        unavailable: Cell<bool>,
    }

    impl TestPasteboard {
        fn after_read(&self) {
            self.reads.set(self.reads.get() + 1);
            if self.deny_after_read.get() {
                self.access_behavior.set(3);
            }
        }
    }

    impl PasteboardAccess for TestPasteboard {
        fn access_behavior(&self) -> isize {
            self.access_behavior.get()
        }

        fn change_count(&self) -> isize {
            self.change_count.get()
        }

        fn string(&self, _capacity: usize) -> Option<TextSnapshot> {
            self.after_read();
            self.text.borrow().as_ref().map(|text| TextSnapshot {
                utf16_len: text.encode_utf16().count(),
                utf8_len: text.len(),
            })
        }

        fn has_string_type(&self) -> bool {
            self.types.borrow().contains(&"public.utf8-plain-text")
        }

        fn item_count(&self) -> usize {
            self.items.get()
        }

        fn data(&self, _format: &str, capacity: usize) -> DataSnapshot {
            self.after_read();
            if self.unavailable.get() {
                return DataSnapshot::Unavailable;
            }
            let Some(text) = self.text.borrow().clone() else {
                return DataSnapshot::Missing;
            };
            let bytes = text.into_bytes();
            if bytes.len() > capacity || bytes.len() > u32::MAX as usize {
                DataSnapshot::TooLarge
            } else {
                DataSnapshot::Bytes(bytes)
            }
        }
    }

    #[test]
    fn clipboard_access_and_allocation_guards_match_native_contract() {
        let board = TestPasteboard::default();
        board.access_behavior.set(2);
        board.types.replace(vec!["public.utf8-plain-text"]);
        board.text.replace(Some("hello 中文".into()));

        assert_eq!(text_guard_for(&board, 64), Ok(Some(())));
        assert_eq!(text_guard_for(&board, 2), Err(ClipboardError::TooLarge));
        assert_eq!(text_guard_for(&board, 10), Err(ClipboardError::TooLarge));

        let before = board.reads.get();
        assert_eq!(
            read_format_for(&board, "public.utf8-plain-text", 64),
            Ok(Some("hello 中文".as_bytes().to_vec()))
        );
        assert_eq!(board.reads.get(), before + 1);
        assert_eq!(
            read_format_for(&board, "public.utf8-plain-text", 2),
            Err(ClipboardError::TooLarge)
        );
        board.unavailable.set(true);
        assert_eq!(
            read_format_for(&board, "public.utf8-plain-text", 64),
            Ok(None)
        );
        board.unavailable.set(false);

        board.text.replace(None);
        assert_eq!(text_guard_for(&board, 64), Err(ClipboardError::Unavailable));
        board.types.replace(vec![]);
        assert_eq!(text_guard_for(&board, 64), Ok(None));

        board.items.set(2);
        assert_eq!(board.item_count(), 2);
        board.change_count.set(123);
        assert_eq!(board.change_count(), 123);
    }

    #[test]
    fn restricted_access_denies_without_reading_content() {
        let board = TestPasteboard::default();
        board.text.replace(Some("private".into()));
        board.types.replace(vec!["public.utf8-plain-text"]);

        for behavior in [0, 1, 3] {
            board.access_behavior.set(behavior);
            let before = board.reads.get();
            assert!(!history_access_allowed_for(&board));
            assert_eq!(
                read_format_for(&board, "public.utf8-plain-text", 64),
                Err(ClipboardError::PermissionDenied)
            );
            assert_eq!(board.reads.get(), before);
        }

        board.access_behavior.set(3);
        let before = board.reads.get();
        assert_eq!(
            text_guard_for(&board, 64),
            Err(ClipboardError::PermissionDenied)
        );
        assert_eq!(board.reads.get(), before);

        board.access_behavior.set(2);
        board.deny_after_read.set(true);
        assert_eq!(
            read_format_for(&board, "public.utf8-plain-text", 64),
            Err(ClipboardError::PermissionDenied)
        );
        board.access_behavior.set(2);
        assert_eq!(
            text_guard_for(&board, 64),
            Err(ClipboardError::PermissionDenied)
        );
    }

    #[test]
    fn legacy_and_modern_access_behavior_paths_are_preserved() {
        assert_eq!(resolve_access_behavior(14, 7, false, || unreachable!()), 2);
        assert_eq!(resolve_access_behavior(15, 3, true, || unreachable!()), 2);
        assert_eq!(resolve_access_behavior(15, 4, false, || 1), 0);
        assert_eq!(resolve_access_behavior(15, 4, true, || 3), 3);
        assert_eq!(resolve_access_behavior(16, 0, true, || 2), 2);
    }
}
