//! macOS platform capabilities.
//!
//! Each capability is its own module, and the `Platform` impl below is only a delegation
//! layer: it holds no logic, so a change to how Git is run or how an icon is read touches one
//! file and cannot reach the others.
mod application;
mod automation;
mod ax;
mod browser;
pub(crate) mod clipboard;
mod editor;
mod finder;
mod icons;
mod identity;
mod shell;

use crate::{
    browser::{
        default_user_data_roots, BrowserKind, BrowserTabTarget, BrowserTabsSnapshot,
        RunningBrowserInstance,
    },
    ApplicationCatalog, ApplicationHost, ApplicationInfo, BrowserWorkbenchHost, BundleApplication,
    ClipboardHost, ContextReader, FileSearchHost, GitHost, GitOperation, GitOutput,
    InstalledApplications, MenuHost, ResourceOpener,
};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// The macOS implementation of the platform port.
pub struct MacOsPlatform;

mod file_search;

impl FileSearchHost for MacOsPlatform {
    fn file_search_supported(&self) -> bool {
        true
    }

    fn supported_file_search_engines(&self) -> &'static [crate::FileSearchEngine] {
        crate::supported_file_search_engines()
    }

    fn default_file_search_engine(&self) -> crate::FileSearchEngine {
        crate::default_file_search_engine()
    }

    fn search_provisional(
        &self,
        query: &str,
        roots: &[PathBuf],
        options: &crate::FileSearchOptions,
        cancelled: &(dyn Fn() -> bool + Sync),
    ) -> Result<crate::FileIndexResults> {
        file_search::search_provisional(query, roots, options, cancelled)
    }
}

impl ApplicationCatalog for MacOsPlatform {
    fn application_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join("Applications"));
        }
        roots.push(PathBuf::from("/Applications"));
        roots.push(PathBuf::from("/System/Applications"));
        roots
    }

    fn is_application_entry(&self, path: &Path) -> bool {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
    }
    fn installed_applications(&self) -> InstalledApplications {
        application::installed_applications(&self.application_roots())
    }
    fn bundle_application(&self, bundle: &Path) -> Result<Option<BundleApplication>> {
        application::bundle_application(bundle)
    }
}

impl ApplicationHost for MacOsPlatform {
    fn frontmost_application(&self) -> Result<Option<ApplicationInfo>> {
        application::frontmost_application()
    }
    fn launch_application(&self, path: &str) -> Result<bool> {
        application::launch_application(path)
    }
    fn application_icon(&self, path: &str, size: u32) -> Result<Option<Vec<u8>>> {
        icons::application_icon(path, size)
    }
    fn application_icon_bgra(&self, path: &str, size: u32) -> Result<Option<crate::RawIconImage>> {
        icons::application_icon_bgra(path, size)
    }
    fn file_icon_bgra(&self, path: &str, size: u32) -> Result<Option<crate::RawIconImage>> {
        icons::file_icon_bgra(path, size)
    }
    fn application_version(&self, bundle_id: &str) -> Option<String> {
        application::application_version(bundle_id)
    }
    fn web_platform_id(&self) -> Option<&'static str> {
        Some("macos")
    }
}

impl ClipboardHost for MacOsPlatform {
    fn start_clipboard_tracking(&self) {
        clipboard::start_tracking();
    }
    fn clipboard_snapshot(&self) -> Result<crate::ClipboardSnapshot> {
        clipboard::snapshot()
    }
    fn clipboard_generation(&self) -> Result<i64> {
        let count = clipboard::change_count();
        anyhow::ensure!(count >= 0, crate::ContextReadError::Unavailable);
        Ok(count)
    }
    fn request_clipboard_history_access(&self) -> Result<()> {
        crate::clipboard::request_access()
    }
    fn clipboard_history_payload(
        &self,
        generation: i64,
    ) -> Result<Option<crate::clipboard::ClipboardPayload>> {
        crate::clipboard::read(generation)
    }
    fn write_clipboard(&self, payload: &crate::clipboard::ClipboardPayload) -> Result<()> {
        crate::clipboard::write(payload)
    }
    fn watch_clipboard(
        &self,
        changed: Box<dyn Fn() + Send>,
    ) -> Result<Box<dyn crate::clipboard::ClipboardWatch>> {
        crate::clipboard::watch(changed)
    }
    fn clipboard_text(&self) -> Result<Option<String>> {
        clipboard::clipboard_text()
    }
    fn copy_text(&self, text: &str) -> Result<()> {
        clipboard::copy_text(text)
    }
}

impl ContextReader for MacOsPlatform {
    fn application_directory(&self, application: &ApplicationInfo) -> Result<Option<PathBuf>> {
        if application.bundle_id == "com.apple.finder" {
            finder::application_directory(application)
        } else {
            editor::application_directory(application)
        }
    }
    fn selected_text(&self, application: &ApplicationInfo) -> Result<Option<String>> {
        ax::selected_text(application)
    }
    fn file_selection_supported(&self, application: &ApplicationInfo) -> bool {
        application.bundle_id == "com.apple.finder"
    }
    fn selected_file_paths(&self, application: &ApplicationInfo) -> Result<Vec<PathBuf>> {
        finder::selected_paths(application)
    }
    fn browser_current_url_supported(&self, application: &ApplicationInfo) -> bool {
        browser::supports(&application.bundle_id)
    }
    fn browser_current_url(&self, application: &ApplicationInfo) -> Result<Option<String>> {
        browser::current_url(application)
    }
}

impl GitHost for MacOsPlatform {
    fn git_available(&self) -> bool {
        crate::git::available()
    }
    fn run_git(&self, repository: &Path, operation: GitOperation) -> Result<GitOutput> {
        crate::git::run(repository, operation)
    }
}

impl ResourceOpener for MacOsPlatform {
    fn open_url(&self, value: &str) -> Result<()> {
        shell::open_url(value)
    }
    fn open_file_in_application(&self, application: &Path, target: &Path) -> Result<()> {
        shell::open_file_in_application(application, target)
    }
    fn open_url_in_application(&self, application: &Path, url: &str) -> Result<()> {
        shell::open_url_in_application(application, url)
    }
    fn run_system_command(&self, command: crate::SystemCommand) -> Result<()> {
        shell::run_system_command(command)
    }
    fn open_file(&self, path: &Path) -> Result<()> {
        shell::open_file(path)
    }
    fn reveal_file(&self, path: &Path) -> Result<()> {
        shell::reveal_file(path)
    }
    fn open_directory(&self, path: &Path) -> Result<()> {
        shell::open_directory(path)
    }
    fn open_terminal(&self, path: &Path) -> Result<()> {
        shell::open_terminal(path)
    }
}

impl MenuHost for MacOsPlatform {
    fn accessibility_trusted(&self, prompt: bool) -> bool {
        ax::accessibility_trusted(prompt)
    }
    fn discover_menu_actions(&self, app: &ApplicationInfo) -> Result<crate::MenuDiscovery> {
        ax::discover_menu_actions(app)
    }
    fn perform_menu_action(
        &self,
        app: &ApplicationInfo,
        locator: &crate::MenuLocator,
    ) -> Result<()> {
        ax::perform_menu_action(app, locator)
    }
}

impl BrowserWorkbenchHost for MacOsPlatform {
    fn browser_user_data_roots(&self, browser: BrowserKind) -> Vec<PathBuf> {
        default_user_data_roots(browser)
    }

    fn browser_running_instances(
        &self,
        browser: BrowserKind,
    ) -> Result<Vec<RunningBrowserInstance>> {
        browser::running_instances(browser)
    }

    fn browser_live_tabs(&self, browser: BrowserKind) -> Result<BrowserTabsSnapshot> {
        browser::live_tabs(browser)
    }

    fn activate_browser_tab(&self, target: &BrowserTabTarget) -> Result<()> {
        browser::activate_tab(target)
    }

    fn close_browser_tab(&self, target: &BrowserTabTarget) -> Result<()> {
        browser::close_tab(target)
    }

    fn open_url_in_browser_profile(
        &self,
        browser: BrowserKind,
        profile_id: Option<&str>,
        url: &str,
    ) -> Result<()> {
        browser::open_url_in_profile(browser, profile_id, url)
    }
}
