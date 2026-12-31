use super::{
    check_capacity, element_at, property_specifier, tag, Client, Desc, Failure,
    ERR_AE_COERCION_FAIL, ERR_AE_DESC_NOT_FOUND, ERR_AE_NO_SUCH_OBJECT, TYPE_BOOLEAN, TYPE_SINT32,
};
use crate::{ApplicationInfo, BrowserKind};
use std::time::Duration;

const CLASS_WINDOW: u32 = tag(b"cwin");
const CLASS_CHROME_EDGE_TAB: u32 = tag(b"CrTb");
const PROP_ID: u32 = tag(b"ID  ");
const PROP_NAME: u32 = tag(b"pnam");
const PROP_MODE: u32 = tag(b"mode");
const PROP_INDEX: u32 = tag(b"pidx");
const PROP_ACTIVE_TAB_INDEX: u32 = tag(b"acTI");
const PROP_MINIMIZED: u32 = tag(b"pmnd");
const PROP_TITLE: u32 = tag(b"pnam");
const PROP_CHROME_EDGE_URL: u32 = tag(b"URL ");
const PROP_CHROME_EDGE_ACTIVE_TAB: u32 = tag(b"acTa");
const PROP_SAFARI_CURRENT_TAB: u32 = tag(b"cTab");
const PROP_SAFARI_URL: u32 = tag(b"pURL");

const SAFARI_BUNDLE_ID: &str = "com.apple.Safari";
const CHROME_BUNDLE_ID: &str = "com.google.Chrome";
const EDGE_BUNDLE_ID: &str = "com.microsoft.edgemac";

const MAX_WINDOWS: usize = 64;
const MAX_TABS: usize = 500;

pub(crate) fn current_url(
    application: &ApplicationInfo,
    bundle_id: &str,
    timeout: Duration,
    capacity: u32,
) -> anyhow::Result<String> {
    let client = Client::new(application, timeout).map_err(Failure::into_anyhow)?;
    current_url_with_client(&client, bundle_id, capacity).map_err(Failure::into_anyhow)
}

fn current_url_with_client(
    client: &Client<'_>,
    bundle_id: &str,
    capacity: u32,
) -> Result<String, Failure> {
    let (tab_property, url_property) = match bundle_id {
        SAFARI_BUNDLE_ID => (PROP_SAFARI_CURRENT_TAB, PROP_SAFARI_URL),
        CHROME_BUNDLE_ID | EDGE_BUNDLE_ID => (PROP_CHROME_EDGE_ACTIVE_TAB, PROP_CHROME_EDGE_URL),
        _ => return Err(Failure::Unavailable),
    };
    if client.element_count(CLASS_WINDOW, None)? == 0 {
        return Ok(String::new());
    }
    let window = element_at(CLASS_WINDOW, None, 1)?;
    let tab = property_specifier(Some(&window), tab_property)?;
    let Some(value) = client.read_property(Some(&tab), url_property)? else {
        return Ok("missing value".to_owned());
    };
    let text = value
        .to_text_opt()?
        .unwrap_or_else(|| "missing value".to_owned());
    check_capacity(&text, capacity)?;
    Ok(text)
}

pub(crate) fn list_tabs(
    browser: BrowserKind,
    application: &ApplicationInfo,
    timeout: Duration,
    capacity: u32,
) -> anyhow::Result<String> {
    let client = Client::new(application, timeout).map_err(Failure::into_anyhow)?;
    list_tabs_with_client(&client, browser, capacity).map_err(Failure::into_anyhow)
}

fn list_tabs_with_client(
    client: &Client<'_>,
    browser: BrowserKind,
    capacity: u32,
) -> Result<String, Failure> {
    let window_count = client.element_count(CLASS_WINDOW, None)?.min(MAX_WINDOWS);
    let tab_class = tab_class(browser);
    let mut rows = Vec::new();
    let mut total_tabs = 0usize;

    for window_index in 1..=window_count {
        let window = element_at(CLASS_WINDOW, None, window_index)?;
        let window_id = clean_text(client, Some(&window), PROP_ID, "")?;
        let window_title = clean_text(client, Some(&window), PROP_NAME, " ")?;
        let window_mode = clean_text(client, Some(&window), PROP_MODE, "")?;
        let reported_window_index = read_i32(client, Some(&window), PROP_INDEX)?;
        let active_tab_index = read_i32(client, Some(&window), PROP_ACTIVE_TAB_INDEX)?;
        let tab_count = client.element_count(tab_class, Some(&window))?;

        for tab_index in 1..=tab_count {
            total_tabs += 1;
            if total_tabs > MAX_TABS {
                break;
            }
            let tab = element_at(tab_class, Some(&window), tab_index)?;
            let tab_id = clean_text(client, Some(&tab), PROP_ID, "")?;
            let title = clean_text(client, Some(&tab), PROP_TITLE, " ")?;
            let url = clean_text(client, Some(&tab), url_property(browser), "")?;
            let active = i32::try_from(tab_index).ok() == Some(active_tab_index);
            rows.push(format!(
                "{window_id}\x1f{reported_window_index}\x1f{window_mode}\x1f{window_title}\x1f{tab_id}\x1f{tab_index}\x1f{}\x1f{title}\x1f{url}",
                u8::from(active)
            ));
        }
        if total_tabs > MAX_TABS {
            break;
        }
    }

    let mut output = rows.join("\x1e");
    check_capacity(&output, capacity)?;
    output.push('\n');
    Ok(output)
}

pub(crate) fn activate_tab(
    browser: BrowserKind,
    application: &ApplicationInfo,
    window_id: &str,
    tab_id: &str,
    timeout: Duration,
    capacity: u32,
) -> anyhow::Result<String> {
    let client = Client::new(application, timeout).map_err(Failure::into_anyhow)?;
    let found = activate_tab_with_client(&client, browser, window_id, tab_id)
        .map_err(Failure::into_anyhow)?;
    action_reply(found, capacity).map_err(Failure::into_anyhow)
}

fn activate_tab_with_client(
    client: &Client<'_>,
    browser: BrowserKind,
    window_id: &str,
    tab_id: &str,
) -> Result<bool, Failure> {
    let Some((mut window, _tab, mut window_index, mut tab_index)) =
        find_target(client, browser, window_id, tab_id)?
    else {
        return Ok(false);
    };
    if read_bool(client, Some(&window), PROP_MINIMIZED)? {
        if !target_still_matches(client, browser, window_id, tab_id, window_index, tab_index)? {
            return Ok(false);
        }
        set_bool(client, &window, PROP_MINIMIZED, false)?;
        let Some((relocated_window, _relocated_tab, relocated_window_index, relocated_tab_index)) =
            find_target(client, browser, window_id, tab_id)?
        else {
            return Ok(false);
        };
        window = relocated_window;
        window_index = relocated_window_index;
        tab_index = relocated_tab_index;
    }
    if !target_still_matches(client, browser, window_id, tab_id, window_index, tab_index)? {
        return Ok(false);
    }
    let tab_index = i32::try_from(tab_index).map_err(|_| Failure::Unavailable)?;
    set_i32(client, &window, PROP_ACTIVE_TAB_INDEX, tab_index)?;
    if !target_still_matches(
        client,
        browser,
        window_id,
        tab_id,
        window_index,
        usize::try_from(tab_index).map_err(|_| Failure::Unavailable)?,
    )? {
        return Ok(false);
    }
    set_i32(client, &window, PROP_INDEX, 1)?;
    Ok(true)
}

pub(crate) fn close_tab(
    browser: BrowserKind,
    application: &ApplicationInfo,
    window_id: &str,
    tab_id: &str,
    timeout: Duration,
    capacity: u32,
) -> anyhow::Result<String> {
    let client = Client::new(application, timeout).map_err(Failure::into_anyhow)?;
    let found =
        close_tab_with_client(&client, browser, window_id, tab_id).map_err(Failure::into_anyhow)?;
    action_reply(found, capacity).map_err(Failure::into_anyhow)
}

fn close_tab_with_client(
    client: &Client<'_>,
    browser: BrowserKind,
    window_id: &str,
    tab_id: &str,
) -> Result<bool, Failure> {
    let Some((_window, tab, window_index, tab_index)) =
        find_target(client, browser, window_id, tab_id)?
    else {
        return Ok(false);
    };
    if !target_still_matches(client, browser, window_id, tab_id, window_index, tab_index)? {
        return Ok(false);
    }
    client.close(&tab)?;
    Ok(true)
}

fn action_reply(found: bool, capacity: u32) -> Result<String, Failure> {
    let reply = if found { "1" } else { "0" };
    check_capacity(reply, capacity)?;
    Ok(reply.to_owned())
}

fn find_target(
    client: &Client<'_>,
    browser: BrowserKind,
    expected_window_id: &str,
    expected_tab_id: &str,
) -> Result<Option<(Desc, Desc, usize, usize)>, Failure> {
    let tab_class = tab_class(browser);
    let window_count = client.element_count(CLASS_WINDOW, None)?;
    for window_index in 1..=window_count {
        let window = element_at(CLASS_WINDOW, None, window_index)?;
        let window_id = clean_text(client, Some(&window), PROP_ID, "")?;
        if window_id != expected_window_id {
            continue;
        }
        let tab_count = client.element_count(tab_class, Some(&window))?;
        for tab_index in 1..=tab_count {
            let tab = element_at(tab_class, Some(&window), tab_index)?;
            let tab_id = clean_text(client, Some(&tab), PROP_ID, "")?;
            if tab_id == expected_tab_id {
                return Ok(Some((window, tab, window_index, tab_index)));
            }
        }
        return Ok(None);
    }
    Ok(None)
}

fn target_still_matches(
    client: &Client<'_>,
    browser: BrowserKind,
    expected_window_id: &str,
    expected_tab_id: &str,
    window_index: usize,
    tab_index: usize,
) -> Result<bool, Failure> {
    let window = element_at(CLASS_WINDOW, None, window_index)?;
    let window_id = match clean_text(client, Some(&window), PROP_ID, "") {
        Ok(value) => value,
        Err(error) if object_gone(error) => return Ok(false),
        Err(error) => return Err(error),
    };
    if window_id != expected_window_id {
        return Ok(false);
    }
    let tab_class = tab_class(browser);
    let tab_count = match client.element_count(tab_class, Some(&window)) {
        Ok(count) => count,
        Err(error) if object_gone(error) => return Ok(false),
        Err(error) => return Err(error),
    };
    if tab_index > tab_count {
        return Ok(false);
    }
    let tab = element_at(tab_class, Some(&window), tab_index)?;
    let tab_id = match clean_text(client, Some(&tab), PROP_ID, "") {
        Ok(value) => value,
        Err(error) if object_gone(error) => return Ok(false),
        Err(error) => return Err(error),
    };
    Ok(tab_id == expected_tab_id)
}

fn object_gone(failure: Failure) -> bool {
    matches!(
        failure,
        Failure::Status(ERR_AE_COERCION_FAIL | ERR_AE_DESC_NOT_FOUND | ERR_AE_NO_SUCH_OBJECT)
    )
}

fn tab_class(browser: BrowserKind) -> u32 {
    match browser {
        BrowserKind::Chrome | BrowserKind::Edge => CLASS_CHROME_EDGE_TAB,
    }
}

fn url_property(browser: BrowserKind) -> u32 {
    match browser {
        BrowserKind::Chrome | BrowserKind::Edge => PROP_CHROME_EDGE_URL,
    }
}

fn clean_text(
    client: &Client<'_>,
    container: Option<&Desc>,
    property: u32,
    replacement: &str,
) -> Result<String, Failure> {
    let Some(value) = client.read_property(container, property)? else {
        return Ok(String::new());
    };
    Ok(value
        .to_text_opt()?
        .map(|text| strip_delims(&text, replacement))
        .unwrap_or_default())
}

fn read_i32(client: &Client<'_>, container: Option<&Desc>, property: u32) -> Result<i32, Failure> {
    let value = client
        .read_property(container, property)?
        .ok_or(Failure::Status(ERR_AE_NO_SUCH_OBJECT))?;
    value.to_i32()
}

fn read_bool(
    client: &Client<'_>,
    container: Option<&Desc>,
    property: u32,
) -> Result<bool, Failure> {
    let value = client
        .read_property(container, property)?
        .ok_or(Failure::Status(ERR_AE_NO_SUCH_OBJECT))?;
    value.to_bool()
}

fn set_i32(
    client: &Client<'_>,
    container: &Desc,
    property: u32,
    value: i32,
) -> Result<(), Failure> {
    let specifier = property_specifier(Some(container), property)?;
    let value = Desc::from_bytes(TYPE_SINT32, &value.to_ne_bytes())?;
    client.set(&specifier, &value)?;
    Ok(())
}

fn set_bool(
    client: &Client<'_>,
    container: &Desc,
    property: u32,
    value: bool,
) -> Result<(), Failure> {
    let specifier = property_specifier(Some(container), property)?;
    let value = Desc::from_bytes(TYPE_BOOLEAN, &[u8::from(value)])?;
    client.set(&specifier, &value)?;
    Ok(())
}

fn strip_delims(raw: &str, replacement: &str) -> String {
    let mut output = String::with_capacity(raw.len());
    let mut first = true;
    for part in raw.split(['\x1e', '\x1f', '\r', '\n']) {
        if !first {
            output.push_str(replacement);
        }
        output.push_str(part);
        first = false;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_record_and_line_delimiters() {
        assert_eq!(strip_delims("a\x1fb\r\nc\x1ed", " "), "a b  c d");
        assert_eq!(strip_delims("a\x1fb", ""), "ab");
        assert_eq!(strip_delims("", ""), "");
    }
}
