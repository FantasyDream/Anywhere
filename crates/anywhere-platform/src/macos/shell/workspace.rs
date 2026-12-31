use block2::RcBlock;
use objc2::{rc::Retained, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_foundation::{NSArray, NSBundle, NSDate, NSError, NSRunLoop, NSString, NSTask, NSURL};
use std::{
    panic::AssertUnwindSafe,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

const OPEN_TIMEOUT: Duration = Duration::from_secs(5);
const RUN_LOOP_SLICE: Duration = Duration::from_millis(10);

type Completion = Box<dyn FnOnce(bool) + Send>;

extern "C" {
    static NSApp: *mut NSApplication;
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenConfiguration {
    activates: bool,
    creates_new_application_instance: bool,
    arguments: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BundleInfo {
    bundle_id: Option<String>,
    executable: Option<String>,
}

trait WorkspaceBackend {
    fn open_url(
        &self,
        url: &str,
        is_file: bool,
        configuration: &OpenConfiguration,
        completion: Completion,
    ) -> bool;
    fn open_urls_in_application(
        &self,
        urls: &[String],
        is_file: bool,
        application: &str,
        configuration: &OpenConfiguration,
        completion: Completion,
    ) -> bool;
    fn open_application(
        &self,
        application: &str,
        configuration: &OpenConfiguration,
        completion: Completion,
    ) -> bool;
    fn url_for_bundle_identifier(&self, bundle_identifier: &str) -> Option<String>;
    fn activate_urls(&self, urls: &[String], is_file: bool);
    fn reveal(&self, target: &str, is_file: bool) -> bool {
        self.activate_urls(&[target.to_owned()], is_file);
        true
    }
    fn bundle_info(&self, application: &str) -> BundleInfo;
    fn has_running_instance(&self, bundle_identifier: &str) -> bool;
    fn launch_process(&self, executable: &str, arguments: &[String]) -> bool;
}

trait MainDispatcher {
    fn dispatch(&self, task: Box<dyn FnOnce() + Send + 'static>);
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

struct OpenCompletion {
    state: Mutex<OpenState>,
    changed: Condvar,
}

struct OpenState {
    done: bool,
    opened: bool,
}

impl OpenCompletion {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(OpenState {
                done: false,
                opened: false,
            }),
            changed: Condvar::new(),
        })
    }

    fn finish(&self, opened: bool) {
        let mut state = lock_unpoisoned(&self.state);
        state.done = true;
        state.opened = opened;
        self.changed.notify_all();
    }

    fn snapshot(&self) -> Option<bool> {
        let state = lock_unpoisoned(&self.state);
        state.done.then_some(state.opened)
    }
}

fn wait_for_completion(completion: &OpenCompletion, timeout: Duration) -> Option<bool> {
    if let Some(opened) = completion.snapshot() {
        return Some(opened);
    }
    let deadline = Instant::now() + timeout;
    if MainThreadMarker::new().is_some() {
        loop {
            let now = Instant::now();
            if now >= deadline {
                return completion.snapshot();
            }
            let slice = (deadline - now).min(RUN_LOOP_SLICE);
            let date = NSDate::dateWithTimeIntervalSinceNow(slice.as_secs_f64());
            NSRunLoop::currentRunLoop().runUntilDate(&date);
            if let Some(opened) = completion.snapshot() {
                return Some(opened);
            }
        }
    }
    let mut state = lock_unpoisoned(&completion.state);
    loop {
        if state.done {
            return Some(state.opened);
        }
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        let remaining = deadline - now;
        let (next, result) = match completion.changed.wait_timeout(state, remaining) {
            Ok(result) => result,
            Err(poisoned) => poisoned.into_inner(),
        };
        state = next;
        if state.done {
            return Some(state.opened);
        }
        if result.timed_out() {
            return None;
        }
    }
}

fn open_resource_with<W: WorkspaceBackend>(
    workspace: &W,
    target: &str,
    is_file: bool,
    application: Option<&str>,
    operation: i32,
) -> bool {
    if target.is_empty() || target.contains('\0') {
        return false;
    }
    if operation == 1 {
        return workspace.reveal(target, is_file);
    }

    let application_url = match operation {
        2 => workspace.url_for_bundle_identifier("com.apple.Terminal"),
        _ => {
            if application.is_some_and(|path| path.is_empty() || path.contains('\0')) {
                return false;
            }
            application.map(str::to_owned)
        }
    };
    let mut configuration = OpenConfiguration {
        activates: true,
        creates_new_application_instance: operation == 3,
        arguments: None,
    };
    let completion = OpenCompletion::new();
    let callback_completion = Arc::clone(&completion);
    let callback: Completion = Box::new(move |opened| callback_completion.finish(opened));
    let scheduled = match application_url.as_deref() {
        None if operation == 2 => return false,
        None => workspace.open_url(target, is_file, &configuration, callback),
        Some(application) if operation == 3 => {
            configuration.arguments = Some(vec![target.to_owned()]);
            workspace.open_application(application, &configuration, callback)
        }
        Some(application) => workspace.open_urls_in_application(
            &[target.to_owned()],
            is_file,
            application,
            &configuration,
            callback,
        ),
    };
    scheduled && wait_for_completion(&completion, OPEN_TIMEOUT).unwrap_or(false)
}

pub(super) fn open_resource(
    target: &str,
    is_file: bool,
    application: Option<&str>,
    operation: i32,
) -> bool {
    objc2::rc::autoreleasepool(|_| {
        if target_url(target, is_file).is_none() {
            return false;
        }
        open_resource_with(&NativeWorkspace, target, is_file, application, operation)
    })
}

pub(super) fn open_browser_profile_url(application: &str, profile_id: &str, url: &str) -> bool {
    objc2::rc::autoreleasepool(|_| {
        if file_url(application).is_none() || url_from_string(url).is_none() {
            return false;
        }
        open_browser_profile_url_with(&NativeWorkspace, application, Some(profile_id), url)
    })
}

fn open_browser_profile_url_with<W: WorkspaceBackend>(
    workspace: &W,
    application: &str,
    profile_id: Option<&str>,
    url: &str,
) -> bool {
    if application.is_empty() || url.is_empty() || application.contains('\0') || url.contains('\0')
    {
        return false;
    }
    let profile = match profile_id {
        Some(profile) if !profile.is_empty() => profile,
        _ => return open_resource_with(workspace, url, false, Some(application), 0),
    };
    if profile.contains('\0') {
        return false;
    }
    let bundle = workspace.bundle_info(application);
    let profile_argument = format!("--profile-directory={profile}");
    let arguments = vec![profile_argument, "--".to_owned(), url.to_owned()];
    let running = bundle
        .bundle_id
        .as_deref()
        .is_some_and(|bundle_id| workspace.has_running_instance(bundle_id));
    if running {
        if let Some(executable) = bundle.executable.as_deref() {
            if workspace.launch_process(executable, &arguments) {
                return true;
            }
        }
    }
    let configuration = OpenConfiguration {
        activates: true,
        creates_new_application_instance: false,
        arguments: Some(arguments),
    };
    let completion = OpenCompletion::new();
    let callback_completion = Arc::clone(&completion);
    let callback: Completion = Box::new(move |opened| callback_completion.finish(opened));
    workspace.open_application(application, &configuration, callback)
        && wait_for_completion(&completion, OPEN_TIMEOUT).unwrap_or(false)
}

fn reveal_on_main_queue<D: MainDispatcher>(
    dispatcher: &D,
    action: impl FnOnce() + Send + 'static,
    timeout: Duration,
) -> bool {
    let cancelled = Arc::new(AtomicBool::new(false));
    let action = Mutex::new(Some(Box::new(action) as Box<dyn FnOnce() + Send>));
    let finished = OpenCompletion::new();
    let block_cancelled = Arc::clone(&cancelled);
    let block_finished = Arc::clone(&finished);
    dispatcher.dispatch(Box::new(move || {
        if !block_cancelled.load(Ordering::Acquire) {
            let action = lock_unpoisoned(&action).take();
            if let Some(action) = action {
                action();
            }
        }
        block_finished.finish(true);
    }));
    if wait_for_completion(&finished, timeout).is_some() {
        true
    } else {
        cancelled.store(true, Ordering::Release);
        false
    }
}

fn application_runtime_loaded() -> bool {
    // SAFETY: NSApp is an AppKit global initialized by the process; reading the
    // pointer is valid from any thread and the pointer is never dereferenced.
    unsafe { !NSApp.is_null() }
}

struct NativeWorkspace;

impl WorkspaceBackend for NativeWorkspace {
    fn open_url(
        &self,
        url: &str,
        is_file: bool,
        configuration: &OpenConfiguration,
        completion: Completion,
    ) -> bool {
        let Some(url) = target_url(url, is_file) else {
            return false;
        };
        let configuration = native_configuration(configuration);
        let completion = native_completion(completion);
        NSWorkspace::sharedWorkspace().openURL_configuration_completionHandler(
            &url,
            &configuration,
            Some(&completion),
        );
        true
    }

    fn open_urls_in_application(
        &self,
        urls: &[String],
        is_file: bool,
        application: &str,
        configuration: &OpenConfiguration,
        completion: Completion,
    ) -> bool {
        let Some(application) = file_url(application) else {
            return false;
        };
        let Some(urls) = target_urls(urls, is_file) else {
            return false;
        };
        let configuration = native_configuration(configuration);
        let completion = native_completion(completion);
        NSWorkspace::sharedWorkspace()
            .openURLs_withApplicationAtURL_configuration_completionHandler(
                &urls,
                &application,
                &configuration,
                Some(&completion),
            );
        true
    }

    fn open_application(
        &self,
        application: &str,
        configuration: &OpenConfiguration,
        completion: Completion,
    ) -> bool {
        let Some(application) = file_url(application) else {
            return false;
        };
        let configuration = native_configuration(configuration);
        let completion = native_completion(completion);
        NSWorkspace::sharedWorkspace().openApplicationAtURL_configuration_completionHandler(
            &application,
            &configuration,
            Some(&completion),
        );
        true
    }

    fn url_for_bundle_identifier(&self, bundle_identifier: &str) -> Option<String> {
        let bundle_identifier = NSString::from_str(bundle_identifier);
        NSWorkspace::sharedWorkspace()
            .URLForApplicationWithBundleIdentifier(&bundle_identifier)
            .and_then(|url| url.path().map(|path| path.to_string()))
    }

    fn activate_urls(&self, urls: &[String], is_file: bool) {
        let Some(urls) = target_urls(urls, is_file) else {
            return;
        };
        NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls);
    }

    fn reveal(&self, target: &str, is_file: bool) -> bool {
        if target_url(target, is_file).is_none() {
            return false;
        }
        if application_runtime_loaded() && MainThreadMarker::new().is_none() {
            let target = target.to_owned();
            return reveal_on_main_queue(
                &NativeMainDispatcher,
                move || NativeWorkspace.activate_urls(&[target], is_file),
                OPEN_TIMEOUT,
            );
        }
        self.activate_urls(&[target.to_owned()], is_file);
        true
    }

    fn bundle_info(&self, application: &str) -> BundleInfo {
        let empty = BundleInfo {
            bundle_id: None,
            executable: None,
        };
        let Some(application) = file_url(application) else {
            return empty;
        };
        let Some(bundle) = NSBundle::bundleWithURL(&application) else {
            return empty;
        };
        let bundle_id = bundle
            .bundleIdentifier()
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty());
        let executable = bundle
            .executableURL()
            .and_then(|url| url.path().map(|path| path.to_string()));
        BundleInfo {
            bundle_id,
            executable,
        }
    }

    fn has_running_instance(&self, bundle_identifier: &str) -> bool {
        let bundle_identifier = NSString::from_str(bundle_identifier);
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&bundle_identifier)
            .iter()
            .any(|application| !application.isTerminated())
    }

    fn launch_process(&self, executable: &str, arguments: &[String]) -> bool {
        let Some(executable) = file_url(executable) else {
            return false;
        };
        let Some(arguments) = string_array(arguments) else {
            return false;
        };
        // NSTask can raise when a process exits between inspection and launch.
        // The original bridge ignores those exceptions and falls back.
        let result = objc2::exception::catch(AssertUnwindSafe(|| {
            let task = NSTask::new();
            task.setExecutableURL(Some(&executable));
            task.setArguments(Some(&arguments));
            task.launchAndReturnError().is_ok()
        }));
        result.unwrap_or_default()
    }
}

struct NativeMainDispatcher;

impl MainDispatcher for NativeMainDispatcher {
    fn dispatch(&self, task: Box<dyn FnOnce() + Send + 'static>) {
        let task = Mutex::new(Some(task));
        let block = RcBlock::new(move || {
            let task = lock_unpoisoned(&task).take();
            if let Some(task) = task {
                task();
            }
        });
        // SAFETY: The heap block is retained by NSOperationQueue before this
        // function drops its handle, and it captures only sendable state.
        unsafe {
            objc2_foundation::NSOperationQueue::mainQueue().addOperationWithBlock(&block);
        }
    }
}

fn url_from_string(value: &str) -> Option<Retained<NSURL>> {
    let value = NSString::from_str(value);
    NSURL::URLWithString(&value)
}

fn file_url(value: &str) -> Option<Retained<NSURL>> {
    if value.is_empty() || value.contains('\0') {
        return None;
    }
    let value = NSString::from_str(value);
    Some(NSURL::fileURLWithPath(&value))
}

fn target_url(value: &str, is_file: bool) -> Option<Retained<NSURL>> {
    if is_file {
        file_url(value)
    } else {
        url_from_string(value)
    }
}

fn target_urls(values: &[String], is_file: bool) -> Option<Retained<NSArray<NSURL>>> {
    let urls = values
        .iter()
        .map(|value| target_url(value, is_file))
        .collect::<Option<Vec<_>>>()?;
    Some(NSArray::from_retained_slice(&urls))
}

fn string_array(values: &[String]) -> Option<Retained<NSArray<NSString>>> {
    let values = values
        .iter()
        .map(|value| NSString::from_str(value))
        .collect::<Vec<_>>();
    Some(NSArray::from_retained_slice(&values))
}

fn native_configuration(
    configuration: &OpenConfiguration,
) -> Retained<NSWorkspaceOpenConfiguration> {
    let native = NSWorkspaceOpenConfiguration::configuration();
    native.setActivates(configuration.activates);
    native.setCreatesNewApplicationInstance(configuration.creates_new_application_instance);
    if let Some(arguments) = configuration.arguments.as_deref() {
        if let Some(arguments) = string_array(arguments) {
            native.setArguments(&arguments);
        }
    }
    native
}

fn native_completion(
    completion: Completion,
) -> RcBlock<dyn Fn(*mut NSRunningApplication, *mut NSError)> {
    let completion = Mutex::new(Some(completion));
    RcBlock::new(
        move |running: *mut NSRunningApplication, error: *mut NSError| {
            let opened = !running.is_null() && error.is_null();
            let completion = lock_unpoisoned(&completion).take();
            if let Some(completion) = completion {
                completion(opened);
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        OpenUrl {
            target: String,
            is_file: bool,
            configuration: OpenConfiguration,
        },
        OpenUrlsInApplication {
            targets: Vec<String>,
            is_file: bool,
            application: String,
            configuration: OpenConfiguration,
        },
        OpenApplication {
            application: String,
            configuration: OpenConfiguration,
        },
        ResolveApplication(String),
        ActivateUrls {
            urls: Vec<String>,
            is_file: bool,
        },
        BundleInfo(String),
        RunningLookup(String),
        LaunchProcess {
            executable: String,
            arguments: Vec<String>,
        },
    }

    struct FakeWorkspace {
        calls: Mutex<Vec<Call>>,
        terminal: Option<String>,
        bundle: Option<BundleInfo>,
        running: bool,
        launch_result: bool,
        completion_result: bool,
    }

    impl Default for FakeWorkspace {
        fn default() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                terminal: None,
                bundle: None,
                running: false,
                launch_result: false,
                completion_result: true,
            }
        }
    }

    impl FakeWorkspace {
        fn remember(&self, call: Call) {
            lock_unpoisoned(&self.calls).push(call);
        }

        fn take_calls(&self) -> Vec<Call> {
            std::mem::take(&mut *lock_unpoisoned(&self.calls))
        }
    }

    impl WorkspaceBackend for FakeWorkspace {
        fn open_url(
            &self,
            url: &str,
            is_file: bool,
            configuration: &OpenConfiguration,
            completion: Completion,
        ) -> bool {
            self.remember(Call::OpenUrl {
                target: url.to_owned(),
                is_file,
                configuration: configuration.clone(),
            });
            completion(self.completion_result);
            true
        }

        fn open_urls_in_application(
            &self,
            urls: &[String],
            is_file: bool,
            application: &str,
            configuration: &OpenConfiguration,
            completion: Completion,
        ) -> bool {
            self.remember(Call::OpenUrlsInApplication {
                targets: urls.to_vec(),
                is_file,
                application: application.to_owned(),
                configuration: configuration.clone(),
            });
            completion(self.completion_result);
            true
        }

        fn open_application(
            &self,
            application: &str,
            configuration: &OpenConfiguration,
            completion: Completion,
        ) -> bool {
            self.remember(Call::OpenApplication {
                application: application.to_owned(),
                configuration: configuration.clone(),
            });
            completion(self.completion_result);
            true
        }

        fn url_for_bundle_identifier(&self, bundle_identifier: &str) -> Option<String> {
            self.remember(Call::ResolveApplication(bundle_identifier.to_owned()));
            self.terminal.clone()
        }

        fn activate_urls(&self, urls: &[String], is_file: bool) {
            self.remember(Call::ActivateUrls {
                urls: urls.to_vec(),
                is_file,
            });
        }

        fn bundle_info(&self, application: &str) -> BundleInfo {
            self.remember(Call::BundleInfo(application.to_owned()));
            self.bundle.clone().unwrap_or(BundleInfo {
                bundle_id: None,
                executable: None,
            })
        }

        fn has_running_instance(&self, bundle_identifier: &str) -> bool {
            self.remember(Call::RunningLookup(bundle_identifier.to_owned()));
            self.running
        }

        fn launch_process(&self, executable: &str, arguments: &[String]) -> bool {
            self.remember(Call::LaunchProcess {
                executable: executable.to_owned(),
                arguments: arguments.to_vec(),
            });
            self.launch_result
        }
    }

    fn configuration(
        activates: bool,
        creates_new_application_instance: bool,
        arguments: Option<Vec<String>>,
    ) -> OpenConfiguration {
        OpenConfiguration {
            activates,
            creates_new_application_instance,
            arguments,
        }
    }

    #[test]
    fn native_urls_preserve_unicode_schemes_and_literal_file_paths() {
        let url = target_url("https://example.org/a?q=中文", false).unwrap();
        assert_eq!(
            url.scheme().map(|value| value.to_string()).as_deref(),
            Some("https")
        );
        let path = "/项目 'quote' $(literal)";
        let file = target_url(path, true).unwrap();
        assert_eq!(
            file.path().map(|value| value.to_string()).as_deref(),
            Some(path)
        );
    }

    #[test]
    fn resource_open_preserves_literal_targets_applications_and_configuration() {
        let workspace = FakeWorkspace {
            terminal: Some("/Terminal.app".to_owned()),
            ..FakeWorkspace::default()
        };
        let url = "https://example.org/a?q=中文";
        assert!(open_resource_with(&workspace, url, false, None, 0));
        assert_eq!(
            workspace.take_calls(),
            vec![Call::OpenUrl {
                target: url.to_owned(),
                is_file: false,
                configuration: configuration(true, false, None),
            }]
        );

        let target = "/项目 'quote' $(literal)";
        assert!(open_resource_with(
            &workspace,
            target,
            true,
            Some("/Exact.app"),
            0
        ));
        assert_eq!(
            workspace.take_calls(),
            vec![Call::OpenUrlsInApplication {
                targets: vec![target.to_owned()],
                is_file: true,
                application: "/Exact.app".to_owned(),
                configuration: configuration(true, false, None),
            }]
        );

        assert!(open_resource_with(
            &workspace,
            target,
            true,
            Some("/Exact.app"),
            3
        ));
        assert_eq!(
            workspace.take_calls(),
            vec![Call::OpenApplication {
                application: "/Exact.app".to_owned(),
                configuration: configuration(true, true, Some(vec![target.to_owned()])),
            }]
        );

        assert!(open_resource_with(&workspace, "/project", true, None, 2));
        assert_eq!(
            workspace.take_calls(),
            vec![
                Call::ResolveApplication("com.apple.Terminal".to_owned()),
                Call::OpenUrlsInApplication {
                    targets: vec!["/project".to_owned()],
                    is_file: true,
                    application: "/Terminal.app".to_owned(),
                    configuration: configuration(true, false, None),
                },
            ]
        );

        assert!(open_resource_with(&workspace, "/project", true, None, 1));
        assert_eq!(
            workspace.take_calls(),
            vec![Call::ActivateUrls {
                urls: vec!["/project".to_owned()],
                is_file: true,
            }]
        );
    }

    #[test]
    fn browser_profile_uses_running_browser_then_falls_back_to_workspace() {
        let application = "/Applications/Browser 中文.app";
        let executable = "/Applications/Browser 中文.app/Contents/MacOS/Browser";
        let url = "https://example.org/项目";
        let arguments = vec![
            "--profile-directory=Profile One".to_owned(),
            "--".to_owned(),
            url.to_owned(),
        ];
        let bundle = BundleInfo {
            bundle_id: Some("com.example.Browser".to_owned()),
            executable: Some(executable.to_owned()),
        };

        let workspace = FakeWorkspace {
            bundle: Some(bundle.clone()),
            running: true,
            launch_result: true,
            ..FakeWorkspace::default()
        };
        assert!(open_browser_profile_url_with(
            &workspace,
            application,
            Some("Profile One"),
            url
        ));
        assert_eq!(
            workspace.take_calls(),
            vec![
                Call::BundleInfo(application.to_owned()),
                Call::RunningLookup("com.example.Browser".to_owned()),
                Call::LaunchProcess {
                    executable: executable.to_owned(),
                    arguments: arguments.clone(),
                },
            ]
        );

        let workspace = FakeWorkspace {
            bundle: Some(bundle),
            running: true,
            launch_result: false,
            ..FakeWorkspace::default()
        };
        assert!(open_browser_profile_url_with(
            &workspace,
            application,
            Some("Profile One"),
            url
        ));
        assert_eq!(
            workspace.take_calls(),
            vec![
                Call::BundleInfo(application.to_owned()),
                Call::RunningLookup("com.example.Browser".to_owned()),
                Call::LaunchProcess {
                    executable: executable.to_owned(),
                    arguments: arguments.clone(),
                },
                Call::OpenApplication {
                    application: application.to_owned(),
                    configuration: configuration(true, false, Some(arguments)),
                },
            ]
        );

        let workspace = FakeWorkspace::default();
        assert!(open_browser_profile_url_with(
            &workspace,
            application,
            None,
            url
        ));
        assert_eq!(
            workspace.take_calls(),
            vec![Call::OpenUrlsInApplication {
                targets: vec![url.to_owned()],
                is_file: false,
                application: application.to_owned(),
                configuration: configuration(true, false, None),
            }]
        );

        let workspace = FakeWorkspace::default();
        assert!(open_browser_profile_url_with(
            &workspace,
            application,
            Some("Profile One"),
            url
        ));
        assert_eq!(
            workspace.take_calls(),
            vec![
                Call::BundleInfo(application.to_owned()),
                Call::OpenApplication {
                    application: application.to_owned(),
                    configuration: configuration(
                        true,
                        false,
                        Some(vec![
                            "--profile-directory=Profile One".to_owned(),
                            "--".to_owned(),
                            url.to_owned(),
                        ]),
                    ),
                },
            ]
        );

        let workspace = FakeWorkspace {
            completion_result: false,
            ..FakeWorkspace::default()
        };
        assert!(!open_resource_with(
            &workspace,
            url,
            false,
            Some(application),
            0
        ));
    }

    #[derive(Default)]
    struct DeferredDispatcher {
        tasks: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    }

    impl MainDispatcher for DeferredDispatcher {
        fn dispatch(&self, task: Box<dyn FnOnce() + Send + 'static>) {
            lock_unpoisoned(&self.tasks).push(task);
        }
    }

    impl DeferredDispatcher {
        fn run_all(&self) {
            let tasks = {
                let mut tasks = lock_unpoisoned(&self.tasks);
                std::mem::take(&mut *tasks)
            };
            for task in tasks {
                task();
            }
        }
    }

    struct ImmediateDispatcher;

    impl MainDispatcher for ImmediateDispatcher {
        fn dispatch(&self, task: Box<dyn FnOnce() + Send + 'static>) {
            task();
        }
    }

    #[test]
    fn reveal_timeout_cancels_queued_finder_activation() {
        let dispatcher = DeferredDispatcher::default();
        let activated = Arc::new(AtomicBool::new(false));
        let action_activated = Arc::clone(&activated);
        assert!(!reveal_on_main_queue(
            &dispatcher,
            move || action_activated.store(true, Ordering::Release),
            Duration::from_millis(1),
        ));
        dispatcher.run_all();
        assert!(!activated.load(Ordering::Acquire));
    }

    #[test]
    fn reveal_returns_success_after_main_action_completes() {
        let activated = Arc::new(AtomicBool::new(false));
        let action_activated = Arc::clone(&activated);
        assert!(reveal_on_main_queue(
            &ImmediateDispatcher,
            move || action_activated.store(true, Ordering::Release),
            Duration::from_secs(1),
        ));
        assert!(activated.load(Ordering::Acquire));
    }

    #[test]
    fn completion_wait_observes_async_result_and_times_out() {
        let timed_out = OpenCompletion::new();
        assert_eq!(
            wait_for_completion(&timed_out, Duration::from_millis(1)),
            None
        );

        let completion = OpenCompletion::new();
        let worker_completion = Arc::clone(&completion);
        let worker = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            worker_completion.finish(true);
        });
        assert_eq!(
            wait_for_completion(&completion, Duration::from_secs(1)),
            Some(true)
        );
        worker.join().unwrap();
    }
}
