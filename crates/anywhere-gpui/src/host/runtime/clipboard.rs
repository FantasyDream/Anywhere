use super::*;

impl LiveLauncher {
    pub fn clipboard_snapshot(&self, query: String) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            tracing::debug!(query_length = query.len(), "clipboard_snapshot_started");
            let snapshot = clipboard_snapshot_from(&application, Some(&query))?;
            tracing::debug!(
                item_count = snapshot.items.len(),
                "clipboard_snapshot_completed"
            );
            Ok(snapshot)
        })
    }

    pub fn clipboard_inspector(&self, id: i64) -> HostRequest<Option<String>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let text = application
                .clipboard()
                .inspect_payload(id, |_, payload| Ok(payload.plain_text().map(str::to_owned)))?;
            Ok(text.flatten())
        })
    }

    pub fn copy_clipboard(&self, id: i64, query: String) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .clipboard()
                .copy(id, application.application().platform())?;
            clipboard_snapshot_from(&application, Some(&query))
        })
    }

    pub fn delete_clipboard(&self, id: i64, query: String) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.clipboard().delete(id)?;
            clipboard_snapshot_from(&application, Some(&query))
        })
    }

    pub fn clipboard_settings_snapshot(&self) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || clipboard_snapshot_from(&application, None))
    }

    pub fn clear_clipboard(&self) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .clipboard()
                .clear_with_platform(application.application().platform())?;
            clipboard_snapshot_from(&application, None)
        })
    }

    pub fn set_clipboard_pause(&self, minutes: u32) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application
                .clipboard()
                .pause(minutes, application.application().platform())?;
            clipboard_snapshot_from(&application, None)
        })
    }

    pub fn set_clipboard_retention(&self, days: u32) -> HostRequest<ClipboardSnapshot> {
        let application = self.application.clone();
        self.blocking_request(move || {
            application.clipboard().set_retention_days(days)?;
            clipboard_snapshot_from(&application, None)
        })
    }
}
