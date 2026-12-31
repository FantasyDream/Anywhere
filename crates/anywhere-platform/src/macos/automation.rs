//! Direct Apple Event transport for captured macOS applications.
//!
//! Events are addressed to the captured kernel PID and checked against the
//! captured process-start identity before and after every synchronous send.
use super::identity;
use crate::{ApplicationInfo, ContextReadError};
use std::{
    os::raw::{c_long, c_void},
    ptr,
    time::{Duration, Instant},
};

mod browser;
mod finder;

pub(super) use browser::{
    activate_tab as browser_activate_tab, close_tab as browser_close_tab,
    current_url as browser_current_url, list_tabs as browser_list_tabs,
};
pub(super) use finder::{
    application_directory as finder_application_directory, selected_paths as finder_selected_paths,
};

const fn tag(value: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*value)
}

const TYPE_CHAR: u32 = tag(b"TEXT");
const TYPE_UNICODE_TEXT: u32 = tag(b"utxt");
const TYPE_UTF8_TEXT: u32 = tag(b"utf8");
const TYPE_SINT32: u32 = tag(b"long");
const TYPE_BOOLEAN: u32 = tag(b"bool");
const TYPE_TYPE: u32 = tag(b"type");
const TYPE_FILE_URL: u32 = tag(b"furl");
const TYPE_ALIAS: u32 = tag(b"alis");
const TYPE_FS_REF: u32 = tag(b"fsrf");
const TYPE_AE_LIST: u32 = tag(b"list");
const TYPE_ABSOLUTE_ORDINAL: u32 = tag(b"abso");
const TYPE_OBJECT_SPECIFIER: u32 = tag(b"obj ");
const TYPE_NULL: u32 = tag(b"null");
const TYPE_MISSING_VALUE: u32 = tag(b"msng");
const TYPE_WILD_CARD: u32 = tag(b"****");
const TYPE_PROPERTY: u32 = tag(b"prop");
const TYPE_KERNEL_PROCESS_ID: u32 = tag(b"kpid");

const FORM_ABSOLUTE_POSITION: u32 = tag(b"indx");
const FORM_PROPERTY_ID: u32 = tag(b"prop");
const K_AE_ALL: u32 = tag(b"all ");

const KEY_DIRECT_OBJECT: u32 = tag(b"----");
const KEY_AE_DATA: u32 = tag(b"data");
const KEY_ERROR_NUMBER: u32 = tag(b"errn");

const CORE_SUITE: u32 = tag(b"core");
const EVENT_GET_DATA: u32 = tag(b"getd");
const EVENT_SET_DATA: u32 = tag(b"setd");
const EVENT_CLOSE: u32 = tag(b"clos");

const K_AUTO_GENERATE_RETURN_ID: i16 = -1;
const K_ANY_TRANSACTION_ID: i32 = 0;
const K_AE_WAIT_REPLY: i32 = 0x03;
const K_AE_NEVER_INTERACT: i32 = 0x10;
const K_AE_DONT_RECONNECT: i32 = 0x80;
const SEND_MODE: i32 = K_AE_WAIT_REPLY | K_AE_NEVER_INTERACT | K_AE_DONT_RECONNECT;

const ERR_AE_TIMEOUT: i32 = -1712;
const ERR_AE_COERCION_FAIL: i32 = -1700;
const ERR_AE_DESC_NOT_FOUND: i32 = -1701;
const ERR_AE_NO_SUCH_OBJECT: i32 = -1728;
const ERR_AE_PRIVILEGE_ERROR: i32 = -1741;
const ERR_AE_TARGET_ADDRESS_NOT_PERMITTED: i32 = -1742;
const ERR_AE_EVENT_NOT_PERMITTED: i32 = -1743;
const ERR_AE_EVENT_WOULD_REQUIRE_USER_CONSENT: i32 = -1744;
const ERR_TOO_MANY_ITEMS: i32 = 17201;

#[repr(C, packed(2))]
struct AEDesc {
    descriptor_type: u32,
    data_handle: *mut c_void,
}

impl AEDesc {
    const fn empty() -> Self {
        Self {
            descriptor_type: TYPE_NULL,
            data_handle: ptr::null_mut(),
        }
    }
}

const _: () = assert!(std::mem::size_of::<AEDesc>() == 12);
const _: () = assert!(std::mem::align_of::<AEDesc>() == 2);
const _: () = assert!(std::mem::offset_of!(AEDesc, data_handle) == 4);

#[repr(C)]
struct FSRef {
    hidden: [u8; 80],
}

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    fn AECreateDesc(
        type_code: u32,
        data_ptr: *const c_void,
        data_size: c_long,
        result: *mut AEDesc,
    ) -> i16;
    fn AEDisposeDesc(the_desc: *mut AEDesc) -> i16;
    fn AEDuplicateDesc(the_desc: *const AEDesc, result: *mut AEDesc) -> i16;
    fn AECoerceDesc(the_desc: *const AEDesc, to_type: u32, result: *mut AEDesc) -> i16;
    fn AEGetDescDataSize(the_desc: *const AEDesc) -> c_long;
    fn AEGetDescData(the_desc: *const AEDesc, data_ptr: *mut c_void, maximum_size: c_long) -> i32;
    fn AECreateAppleEvent(
        event_class: u32,
        event_id: u32,
        target: *const AEDesc,
        return_id: i16,
        transaction_id: i32,
        result: *mut AEDesc,
    ) -> i16;
    fn AEPutParamDesc(event: *mut AEDesc, keyword: u32, desc: *const AEDesc) -> i16;
    fn AEGetParamDesc(
        event: *const AEDesc,
        keyword: u32,
        desired_type: u32,
        result: *mut AEDesc,
    ) -> i16;
    fn AESendMessage(
        event: *const AEDesc,
        reply: *mut AEDesc,
        send_mode: i32,
        timeout_in_ticks: c_long,
    ) -> i32;
    fn CreateObjSpecifier(
        desired_class: u32,
        container: *mut AEDesc,
        key_form: u32,
        key_data: *mut AEDesc,
        dispose_inputs: u8,
        result: *mut AEDesc,
    ) -> i16;
    fn AECountItems(list: *const AEDesc, count: *mut c_long) -> i16;
    fn AEGetNthDesc(
        list: *const AEDesc,
        index: c_long,
        desired_type: u32,
        keyword: *mut u32,
        result: *mut AEDesc,
    ) -> i16;
    fn FSResolveAlias(
        from_file: *const FSRef,
        alias: *mut *mut c_void,
        target: *mut FSRef,
        was_changed: *mut u8,
    ) -> i16;
    fn NewHandle(byte_count: c_long) -> *mut *mut c_void;
    fn DisposeHandle(handle: *mut *mut c_void);
    fn FSRefMakePath(fsref: *const FSRef, path: *mut u8, buffer_size: u32) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    TimedOut,
    TooManyItems,
    PermissionDenied,
    ApplicationChanged,
    TooLarge,
    Unavailable,
    Status(i32),
}

impl Failure {
    fn from_status(status: i32) -> Self {
        match status {
            ERR_AE_TIMEOUT => Self::TimedOut,
            ERR_AE_PRIVILEGE_ERROR
            | ERR_AE_TARGET_ADDRESS_NOT_PERMITTED
            | ERR_AE_EVENT_NOT_PERMITTED
            | ERR_AE_EVENT_WOULD_REQUIRE_USER_CONSENT => Self::PermissionDenied,
            ERR_TOO_MANY_ITEMS => Self::TooManyItems,
            _ => Self::Status(status),
        }
    }

    fn is_missing_object(self) -> bool {
        matches!(
            self,
            Self::Status(ERR_AE_COERCION_FAIL | ERR_AE_NO_SUCH_OBJECT)
        )
    }

    fn into_anyhow(self) -> anyhow::Error {
        match self {
            Self::TimedOut => ContextReadError::TimedOut.into(),
            Self::TooManyItems => ContextReadError::TooManyItems.into(),
            Self::PermissionDenied => ContextReadError::PermissionDenied.into(),
            Self::ApplicationChanged => ContextReadError::ApplicationChanged.into(),
            Self::TooLarge => ContextReadError::TooLarge.into(),
            Self::Unavailable | Self::Status(_) => ContextReadError::Unavailable.into(),
        }
    }
}

fn check_status(status: i32) -> Result<(), Failure> {
    if status == 0 {
        Ok(())
    } else {
        Err(Failure::from_status(status))
    }
}

fn check_oserr(status: i16) -> Result<(), Failure> {
    check_status(i32::from(status))
}

struct Desc {
    inner: AEDesc,
}

impl Desc {
    fn empty() -> Self {
        Self {
            inner: AEDesc::empty(),
        }
    }

    fn from_bytes(type_code: u32, bytes: &[u8]) -> Result<Self, Failure> {
        let mut result = Self::empty();
        let data_ptr = if bytes.is_empty() {
            ptr::null()
        } else {
            bytes.as_ptr().cast::<c_void>()
        };
        // SAFETY: `data_ptr` is either null for an empty descriptor or points to
        // `bytes`, which remains alive for the duration of the copy.
        check_oserr(unsafe {
            AECreateDesc(
                type_code,
                data_ptr,
                bytes.len() as c_long,
                result.as_mut_ptr(),
            )
        })?;
        Ok(result)
    }

    fn from_tag(type_code: u32, value: u32) -> Result<Self, Failure> {
        Self::from_bytes(type_code, &value.to_ne_bytes())
    }

    fn duplicate(&self) -> Result<Self, Failure> {
        let mut result = Self::empty();
        // SAFETY: both descriptors are valid and distinct.
        check_oserr(unsafe { AEDuplicateDesc(self.as_ptr(), result.as_mut_ptr()) })?;
        Ok(result)
    }

    fn coerce(&self, to_type: u32) -> Result<Self, Failure> {
        let mut result = Self::empty();
        // SAFETY: `self` is a valid descriptor and `result` is initialized.
        check_oserr(unsafe { AECoerceDesc(self.as_ptr(), to_type, result.as_mut_ptr()) })?;
        Ok(result)
    }

    fn kind(&self) -> u32 {
        self.inner.descriptor_type
    }

    fn bytes(&self) -> Result<Vec<u8>, Failure> {
        // SAFETY: `self` is a valid descriptor.
        let size = unsafe { AEGetDescDataSize(self.as_ptr()) };
        if size < 0 {
            return Err(Failure::Unavailable);
        }
        let size = usize::try_from(size).map_err(|_| Failure::Unavailable)?;
        if size == 0 {
            return Ok(Vec::new());
        }
        let mut bytes = vec![0u8; size];
        // SAFETY: `bytes` has exactly `size` writable bytes and `self` is valid.
        check_status(unsafe {
            AEGetDescData(
                self.as_ptr(),
                bytes.as_mut_ptr().cast::<c_void>(),
                size as c_long,
            )
        })?;
        Ok(bytes)
    }

    fn is_missing(&self) -> Result<bool, Failure> {
        if matches!(self.kind(), TYPE_NULL | TYPE_MISSING_VALUE) {
            return Ok(true);
        }
        if self.kind() == TYPE_TYPE {
            let bytes = self.bytes()?;
            return Ok(bytes.len() == 4
                && u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
                    == TYPE_MISSING_VALUE);
        }
        Ok(false)
    }

    fn to_text_opt(&self) -> Result<Option<String>, Failure> {
        if self.is_missing()? {
            return Ok(None);
        }
        match self.kind() {
            TYPE_UTF8_TEXT => {
                let bytes = self.bytes()?;
                return std::str::from_utf8(&bytes)
                    .map(|text| Some(text.to_owned()))
                    .map_err(|_| Failure::Unavailable);
            }
            TYPE_UNICODE_TEXT => {
                let bytes = self.bytes()?;
                if let Some(text) = decode_utf16_native(&bytes) {
                    return Ok(Some(text));
                }
            }
            TYPE_SINT32 => return Ok(Some(self.to_i32_raw()?.to_string())),
            TYPE_BOOLEAN => {
                let bytes = self.bytes()?;
                return Ok(Some(if bytes.first().is_some_and(|byte| *byte != 0) {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }));
            }
            TYPE_CHAR => {
                let bytes = self.bytes()?;
                if bytes.is_ascii() {
                    return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
                }
            }
            _ => {}
        }
        let coerced = self.coerce(TYPE_UTF8_TEXT)?;
        let bytes = coerced.bytes()?;
        std::str::from_utf8(&bytes)
            .map(|text| Some(text.to_owned()))
            .map_err(|_| Failure::Unavailable)
    }

    fn to_i32_raw(&self) -> Result<i32, Failure> {
        let bytes = self.bytes()?;
        if bytes.len() != 4 {
            return Err(Failure::Status(ERR_AE_COERCION_FAIL));
        }
        Ok(i32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn to_i32(&self) -> Result<i32, Failure> {
        if self.kind() == TYPE_SINT32 {
            return self.to_i32_raw();
        }
        self.coerce(TYPE_SINT32)?.to_i32_raw()
    }

    fn to_bool(&self) -> Result<bool, Failure> {
        let coerced = if self.kind() == TYPE_BOOLEAN {
            self.duplicate()?
        } else {
            self.coerce(TYPE_BOOLEAN)?
        };
        let bytes = coerced.bytes()?;
        Ok(bytes.first().is_some_and(|byte| *byte != 0))
    }

    fn list_count_raw(&self) -> Result<usize, Failure> {
        let mut count = 0 as c_long;
        // SAFETY: `self` is a valid list descriptor and `count` is writable.
        check_oserr(unsafe { AECountItems(self.as_ptr(), &mut count) })?;
        usize::try_from(count).map_err(|_| Failure::Unavailable)
    }

    fn list_len(&self) -> Result<usize, Failure> {
        if self.kind() == TYPE_AE_LIST {
            return self.list_count_raw();
        }
        if self.is_missing()? {
            Ok(0)
        } else {
            Ok(1)
        }
    }

    fn into_list_items_limited(self, max_items: usize) -> Result<Vec<Self>, Failure> {
        if self.kind() == TYPE_AE_LIST {
            let count = self.list_count_raw()?;
            if count > max_items {
                return Err(Failure::TooManyItems);
            }
            let mut items = Vec::with_capacity(count);
            for index in 1..=count {
                let mut item = Self::empty();
                // SAFETY: `self` is a valid list and `item` is initialized. The
                // returned descriptor is owned by `item` and disposed by Drop.
                check_oserr(unsafe {
                    AEGetNthDesc(
                        self.as_ptr(),
                        index as c_long,
                        TYPE_WILD_CARD,
                        ptr::null_mut(),
                        item.as_mut_ptr(),
                    )
                })?;
                items.push(item);
            }
            Ok(items)
        } else if self.is_missing()? {
            Ok(Vec::new())
        } else if max_items == 0 {
            Err(Failure::TooManyItems)
        } else {
            Ok(vec![self])
        }
    }

    fn as_ptr(&self) -> *const AEDesc {
        &self.inner
    }

    fn as_mut_ptr(&mut self) -> *mut AEDesc {
        &mut self.inner
    }
}

impl Drop for Desc {
    fn drop(&mut self) {
        // SAFETY: every Desc owns a valid Apple Event descriptor, including the
        // initialized empty descriptor, and is disposed exactly once.
        unsafe {
            AEDisposeDesc(&mut self.inner);
        }
    }
}

fn decode_utf16_native(bytes: &[u8]) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let (big_endian, bytes) = if bytes.starts_with(&[0xfe, 0xff]) {
        (true, &bytes[2..])
    } else if bytes.starts_with(&[0xff, 0xfe]) {
        (false, &bytes[2..])
    } else {
        (false, bytes)
    };
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if big_endian {
                u16::from_be_bytes([pair[0], pair[1]])
            } else {
                u16::from_ne_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    String::from_utf16(&units).ok()
}

fn object_specifier(
    desired_class: u32,
    container: Option<&Desc>,
    key_form: u32,
    key_data: &Desc,
) -> Result<Desc, Failure> {
    let mut container = match container {
        Some(container) => container.duplicate()?,
        None => Desc::empty(),
    };
    let mut key_data = key_data.duplicate()?;
    let mut result = Desc::empty();
    // SAFETY: `container` and `key_data` are valid descriptors and are retained
    // because dispose_inputs is false. `result` receives a new owned descriptor.
    check_oserr(unsafe {
        CreateObjSpecifier(
            desired_class,
            container.as_mut_ptr(),
            key_form,
            key_data.as_mut_ptr(),
            0,
            result.as_mut_ptr(),
        )
    })?;
    Ok(result)
}

fn all_elements(desired_class: u32, container: Option<&Desc>) -> Result<Desc, Failure> {
    let key = Desc::from_tag(TYPE_ABSOLUTE_ORDINAL, K_AE_ALL)?;
    object_specifier(desired_class, container, FORM_ABSOLUTE_POSITION, &key)
}

fn element_at(desired_class: u32, container: Option<&Desc>, index: usize) -> Result<Desc, Failure> {
    let index = i32::try_from(index).map_err(|_| Failure::Unavailable)?;
    let key = Desc::from_bytes(TYPE_SINT32, &index.to_ne_bytes())?;
    object_specifier(desired_class, container, FORM_ABSOLUTE_POSITION, &key)
}

fn property_specifier(container: Option<&Desc>, property: u32) -> Result<Desc, Failure> {
    let key = Desc::from_tag(TYPE_TYPE, property)?;
    object_specifier(TYPE_PROPERTY, container, FORM_PROPERTY_ID, &key)
}

fn check_capacity(text: &str, capacity: u32) -> Result<(), Failure> {
    if text.len() > capacity as usize {
        Err(Failure::TooLarge)
    } else {
        Ok(())
    }
}

struct Client<'a> {
    application: &'a ApplicationInfo,
    deadline: Instant,
}

impl<'a> Client<'a> {
    fn new(application: &'a ApplicationInfo, timeout: Duration) -> Result<Self, Failure> {
        if application.pid <= 0
            || application.bundle_id.is_empty()
            || application.instance_id.as_deref().is_none_or(str::is_empty)
        {
            return Err(Failure::Unavailable);
        }
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or(Failure::Unavailable)?;
        let client = Self {
            application,
            deadline,
        };
        client.ensure_identity()?;
        client.ensure_deadline()?;
        Ok(client)
    }

    fn ensure_identity(&self) -> Result<(), Failure> {
        if identity::status(self.application) == 1 {
            Ok(())
        } else {
            Err(Failure::ApplicationChanged)
        }
    }

    fn ensure_deadline(&self) -> Result<(), Failure> {
        if Instant::now() >= self.deadline {
            Err(Failure::TimedOut)
        } else {
            Ok(())
        }
    }

    fn remaining_ticks(&self) -> Result<c_long, Failure> {
        let now = Instant::now();
        if now >= self.deadline {
            return Err(Failure::TimedOut);
        }
        let seconds = self.deadline.duration_since(now).as_secs_f64();
        let ticks = (seconds * 60.0).ceil().clamp(1.0, i32::MAX as f64) as c_long;
        Ok(ticks)
    }

    fn send(
        &self,
        event_class: u32,
        event_id: u32,
        configure: impl FnOnce(&mut Desc) -> Result<(), Failure>,
    ) -> Result<Desc, Failure> {
        self.ensure_deadline()?;
        self.ensure_identity()?;
        let target = Desc::from_bytes(TYPE_KERNEL_PROCESS_ID, &self.application.pid.to_ne_bytes())?;
        let mut event = Desc::empty();
        // SAFETY: `target` is a valid kernel-PID address descriptor and `event`
        // is initialized before AECreateAppleEvent writes the new event.
        check_oserr(unsafe {
            AECreateAppleEvent(
                event_class,
                event_id,
                target.as_ptr(),
                K_AUTO_GENERATE_RETURN_ID,
                K_ANY_TRANSACTION_ID,
                event.as_mut_ptr(),
            )
        })?;
        configure(&mut event)?;
        let timeout = self.remaining_ticks()?;
        let mut reply = Desc::empty();
        // SAFETY: both descriptors live through the synchronous send. A reply
        // descriptor is returned on success and disposed by `reply` on drop.
        let status =
            unsafe { AESendMessage(event.as_ptr(), reply.as_mut_ptr(), SEND_MODE, timeout) };
        self.ensure_identity()?;
        self.ensure_deadline()?;
        check_status(status)?;
        if let Some(number) = reply.error_number()? {
            return Err(Failure::from_status(number));
        }
        Ok(reply)
    }

    fn get(&self, specifier: &Desc) -> Result<Desc, Failure> {
        self.send(CORE_SUITE, EVENT_GET_DATA, |event| {
            // SAFETY: both descriptors are valid for this synchronous copy.
            check_oserr(unsafe {
                AEPutParamDesc(event.as_mut_ptr(), KEY_DIRECT_OBJECT, specifier.as_ptr())
            })
        })
    }

    fn set(&self, specifier: &Desc, value: &Desc) -> Result<Desc, Failure> {
        self.send(CORE_SUITE, EVENT_SET_DATA, |event| {
            // SAFETY: all descriptors are valid for this synchronous copy.
            check_oserr(unsafe {
                AEPutParamDesc(event.as_mut_ptr(), KEY_DIRECT_OBJECT, specifier.as_ptr())
            })?;
            // SAFETY: `event` and `value` remain valid for the entire call.
            check_oserr(unsafe { AEPutParamDesc(event.as_mut_ptr(), KEY_AE_DATA, value.as_ptr()) })
        })
    }

    fn close(&self, specifier: &Desc) -> Result<Desc, Failure> {
        self.send(CORE_SUITE, EVENT_CLOSE, |event| {
            // SAFETY: both descriptors are valid for this synchronous copy.
            check_oserr(unsafe {
                AEPutParamDesc(event.as_mut_ptr(), KEY_DIRECT_OBJECT, specifier.as_ptr())
            })
        })
    }

    fn element_count(
        &self,
        desired_class: u32,
        container: Option<&Desc>,
    ) -> Result<usize, Failure> {
        let specifier = all_elements(desired_class, container)?;
        let reply = self.get(&specifier)?;
        let Some(value) = reply.direct_object()? else {
            return Ok(0);
        };
        value.list_len()
    }

    fn read_property(
        &self,
        container: Option<&Desc>,
        property: u32,
    ) -> Result<Option<Desc>, Failure> {
        let specifier = property_specifier(container, property)?;
        let reply = self.get(&specifier)?;
        reply.direct_object()
    }
}

impl Desc {
    fn direct_object(&self) -> Result<Option<Desc>, Failure> {
        let mut result = Desc::empty();
        // SAFETY: `self` is a valid reply event and `result` is initialized.
        let status = unsafe {
            AEGetParamDesc(
                self.as_ptr(),
                KEY_DIRECT_OBJECT,
                TYPE_WILD_CARD,
                result.as_mut_ptr(),
            )
        };
        if matches!(
            i32::from(status),
            ERR_AE_DESC_NOT_FOUND | ERR_AE_NO_SUCH_OBJECT
        ) {
            return Ok(None);
        }
        check_oserr(status)?;
        Ok(Some(result))
    }

    fn error_number(&self) -> Result<Option<i32>, Failure> {
        let mut result = Desc::empty();
        // SAFETY: `self` is a valid reply event and `result` is initialized.
        let status = unsafe {
            AEGetParamDesc(
                self.as_ptr(),
                KEY_ERROR_NUMBER,
                TYPE_SINT32,
                result.as_mut_ptr(),
            )
        };
        if matches!(
            i32::from(status),
            ERR_AE_DESC_NOT_FOUND | ERR_AE_NO_SUCH_OBJECT
        ) {
            return Ok(None);
        }
        check_oserr(status)?;
        let number = result.to_i32()?;
        Ok((number != 0).then_some(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context_error(failure: Failure) -> Option<ContextReadError> {
        failure
            .into_anyhow()
            .downcast_ref::<ContextReadError>()
            .copied()
    }

    #[test]
    fn prepared_event_binds_the_captured_pid_and_never_sends_to_a_stale_instance() {
        extern "C" {
            fn AEGetAttributeDesc(
                event: *const AEDesc,
                key: u32,
                kind: u32,
                result: *mut AEDesc,
            ) -> i16;
        }
        let mut app = crate::macos::application::running_applications("com.apple.finder")
            .unwrap()
            .remove(0);
        let client = Client::new(&app, Duration::from_secs(5)).unwrap();
        let result = client.send(CORE_SUITE, EVENT_GET_DATA, |event| {
            let mut address = Desc::empty();
            // SAFETY: the event is still owned by send, the output is a fresh descriptor.
            check_oserr(unsafe {
                AEGetAttributeDesc(
                    event.as_ptr(),
                    tag(b"addr"),
                    TYPE_KERNEL_PROCESS_ID,
                    address.as_mut_ptr(),
                )
            })?;
            assert_eq!(address.bytes()?, app.pid.to_ne_bytes());
            // Stop before dispatch. No Finder data or Automation permission is needed.
            Err(Failure::Status(12345))
        });
        assert_eq!(result.err(), Some(Failure::Status(12345)));
        app.instance_id = Some("proc:0:0".into());
        assert_eq!(
            Client::new(&app, Duration::from_secs(5)).err(),
            Some(Failure::ApplicationChanged)
        );
    }

    #[test]
    fn descriptors_preserve_native_tags_and_pid_bytes() {
        let tag_desc = Desc::from_tag(TYPE_TYPE, tag(b"pURL")).unwrap();
        assert_eq!(tag_desc.kind(), TYPE_TYPE);
        assert_eq!(tag_desc.bytes().unwrap(), tag(b"pURL").to_ne_bytes());

        let pid = 4242i32;
        let pid_desc = Desc::from_bytes(TYPE_KERNEL_PROCESS_ID, &pid.to_ne_bytes()).unwrap();
        assert_eq!(pid_desc.kind(), TYPE_KERNEL_PROCESS_ID);
        assert_eq!(pid_desc.bytes().unwrap(), pid.to_ne_bytes());
    }

    #[test]
    fn text_integer_boolean_and_missing_values_decode() {
        let text = Desc::from_bytes(TYPE_UTF8_TEXT, "中文\r\n".as_bytes()).unwrap();
        assert_eq!(text.to_text_opt().unwrap().as_deref(), Some("中文\r\n"));

        let integer = Desc::from_tag(TYPE_SINT32, 300).unwrap();
        assert_eq!(integer.to_i32().unwrap(), 300);
        assert_eq!(integer.to_text_opt().unwrap().as_deref(), Some("300"));

        let truth = Desc::from_bytes(TYPE_BOOLEAN, &[1]).unwrap();
        assert!(truth.to_bool().unwrap());
        let missing = Desc::from_tag(TYPE_TYPE, TYPE_MISSING_VALUE).unwrap();
        assert_eq!(missing.to_text_opt().unwrap(), None);
        assert_eq!(missing.list_len().unwrap(), 0);
    }

    #[test]
    fn list_limit_rejects_nonempty_items_without_allocation() {
        let item = Desc::from_bytes(TYPE_UTF8_TEXT, b"selected").unwrap();
        assert!(matches!(
            item.into_list_items_limited(0),
            Err(Failure::TooManyItems)
        ));
        assert!(Desc::empty().into_list_items_limited(0).unwrap().is_empty());
    }

    #[test]
    fn status_mapping_keeps_typed_failures() {
        assert_eq!(
            context_error(Failure::from_status(ERR_AE_TIMEOUT)),
            Some(ContextReadError::TimedOut)
        );
        for code in [
            ERR_AE_PRIVILEGE_ERROR,
            ERR_AE_TARGET_ADDRESS_NOT_PERMITTED,
            ERR_AE_EVENT_NOT_PERMITTED,
            ERR_AE_EVENT_WOULD_REQUIRE_USER_CONSENT,
        ] {
            assert_eq!(
                context_error(Failure::from_status(code)),
                Some(ContextReadError::PermissionDenied)
            );
        }
        assert_eq!(
            context_error(Failure::from_status(ERR_TOO_MANY_ITEMS)),
            Some(ContextReadError::TooManyItems)
        );
        assert_eq!(
            context_error(Failure::Status(ERR_AE_NO_SUCH_OBJECT)),
            Some(ContextReadError::Unavailable)
        );
        assert_eq!(
            context_error(check_capacity("long", 1).unwrap_err()),
            Some(ContextReadError::TooLarge)
        );
        assert_eq!(
            context_error(Failure::ApplicationChanged),
            Some(ContextReadError::ApplicationChanged)
        );
    }

    #[test]
    fn send_deadline_is_finite_and_expiry_is_a_timeout() {
        let application = ApplicationInfo {
            bundle_id: "com.apple.finder".into(),
            name: "Finder".into(),
            pid: 1,
            instance_id: Some("proc:1:1".into()),
        };
        let mut client = Client {
            application: &application,
            deadline: Instant::now() + Duration::from_secs(30),
        };
        let ticks = client.remaining_ticks().unwrap();
        assert!(ticks > 0 && ticks <= 30 * 60);

        client.deadline = Instant::now();
        assert_eq!(client.remaining_ticks().unwrap_err(), Failure::TimedOut);
        assert_eq!(client.ensure_deadline().unwrap_err(), Failure::TimedOut);
    }

    #[test]
    fn client_rejects_unidentified_application_before_sending() {
        let application = ApplicationInfo {
            bundle_id: "com.apple.finder".into(),
            name: "Finder".into(),
            pid: -1,
            instance_id: None,
        };
        assert_eq!(
            context_error(
                Client::new(&application, Duration::from_secs(1))
                    .err()
                    .unwrap()
            ),
            Some(ContextReadError::Unavailable)
        );
    }
}
