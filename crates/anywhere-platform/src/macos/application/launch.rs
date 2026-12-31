use crate::ApplicationInfo;
use anyhow::{bail, Result};
use block2::RcBlock;
use objc2::exception::catch;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration,
};
use objc2_core_foundation::{kCFRunLoopDefaultMode, CFRunLoop};
use objc2_foundation::{NSError, NSString, NSThread, NSURL};
use std::panic::AssertUnwindSafe;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

type LaunchCompletion = Arc<dyn Fn(bool) + Send + Sync>;

pub(super) fn launch_application(path: &str) -> Result<bool> {
    launch_with(path, Duration::from_secs(3), submit_workspace_open)
}

fn launch_with(
    path: &str,
    timeout: Duration,
    open: impl FnOnce(&NSURL, &NSWorkspaceOpenConfiguration, LaunchCompletion),
) -> Result<bool> {
    if path.is_empty() {
        bail!("application path is empty");
    }
    if path.contains('\0') {
        bail!("application path contains interior NUL");
    }
    autoreleasepool(|_| {
        let path = NSString::from_str(path);
        let url = NSURL::fileURLWithPath(&path);
        let configuration = open_configuration();
        Ok(open_and_wait(timeout, false, |completion| {
            open(&url, &configuration, completion)
        }))
    })
}

pub(super) fn activate_running_application(application: &ApplicationInfo) -> Result<()> {
    if super::super::identity::status(application) != 1 {
        bail!("browser application instance changed");
    }
    autoreleasepool(|_| -> Result<()> {
        let Some(running) =
            NSRunningApplication::runningApplicationWithProcessIdentifier(application.pid)
        else {
            bail!("browser application instance changed");
        };
        if running.isTerminated() {
            bail!("browser application instance changed");
        }
        running.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        for _ in 0..15 {
            if running.isActive() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !running.isActive() {
            if let Some(url) = running.bundleURL() {
                let configuration = open_configuration();
                let _ = open_and_wait(Duration::from_secs(1), true, |completion| {
                    submit_workspace_open(&url, &configuration, completion)
                });
            }
        }
        if super::super::identity::status(application) != 1 {
            bail!("browser application instance changed");
        }
        Ok(())
    })
}

fn open_configuration() -> objc2::rc::Retained<NSWorkspaceOpenConfiguration> {
    let configuration = NSWorkspaceOpenConfiguration::configuration();
    configuration.setActivates(true);
    configuration.setCreatesNewApplicationInstance(false);
    configuration
}

fn submit_workspace_open(
    url: &NSURL,
    configuration: &NSWorkspaceOpenConfiguration,
    completion: LaunchCompletion,
) {
    let failure = Arc::clone(&completion);
    let handler = RcBlock::new(
        move |application: *mut NSRunningApplication, error: *mut NSError| {
            completion(!application.is_null() && error.is_null());
        },
    );
    let workspace = NSWorkspace::sharedWorkspace();
    let result = catch(AssertUnwindSafe(|| {
        workspace.openApplicationAtURL_configuration_completionHandler(
            url,
            configuration,
            Some(&handler),
        );
    }));
    if result.is_err() {
        failure(false);
    }
}

fn open_and_wait(
    timeout: Duration,
    pump_main_run_loop: bool,
    submit: impl FnOnce(LaunchCompletion),
) -> bool {
    let (sender, receiver) = mpsc::sync_channel(1);
    let completion: LaunchCompletion = Arc::new(move |launched| {
        let _ = sender.try_send(launched);
    });
    submit(Arc::clone(&completion));
    if pump_main_run_loop && NSThread::currentThread().isMainThread() {
        wait_main_run_loop(&receiver, timeout)
    } else {
        matches!(receiver.recv_timeout(timeout), Ok(true))
    }
}

fn wait_main_run_loop(receiver: &Receiver<bool>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        match receiver.try_recv() {
            Ok(launched) => return launched,
            Err(TryRecvError::Disconnected) => return false,
            Err(TryRecvError::Empty) => {}
        }
        if Instant::now() >= deadline {
            return false;
        }
        // SAFETY: This runs only on the current main thread and uses the
        // immutable default run-loop mode provided by Core Foundation.
        unsafe { CFRunLoop::run_in_mode(kCFRunLoopDefaultMode, 0.01, true) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn uses_selected_url_and_reuses_running_instances() {
        let path = "/Applications/Selected Install.app";
        let result = launch_with(
            path,
            Duration::from_secs(3),
            |url, configuration, completion| {
                assert_eq!(
                    url.path().map(|value| value.to_string()).as_deref(),
                    Some(path)
                );
                assert!(configuration.activates());
                assert!(!configuration.createsNewApplicationInstance());
                completion(true);
            },
        );
        assert!(result.expect("launch result"));
    }

    #[test]
    fn rejects_invalid_paths_without_submitting() {
        let submissions = Cell::new(0);
        for invalid in ["", "bad\0path"] {
            let result = launch_with(invalid, Duration::from_secs(1), |_, _, _| {
                submissions.set(submissions.get() + 1)
            });
            assert!(result.is_err());
        }
        assert_eq!(submissions.get(), 0);
    }

    #[test]
    fn reports_open_failure_and_timeout_as_false() {
        let failed = launch_with(
            "/Applications/Selected Install.app",
            Duration::from_secs(1),
            |_, _, completion| completion(false),
        );
        assert!(!failed.expect("launch result"));

        let (pending_sender, pending_receiver) = mpsc::channel();
        let timed_out = launch_with(
            "/Applications/Selected Install.app",
            Duration::from_millis(20),
            |_, _, completion| {
                pending_sender
                    .send(completion)
                    .expect("capture pending completion");
            },
        );
        assert!(!timed_out.expect("launch result"));
        let pending = pending_receiver.recv().expect("pending completion");
        pending(true);
    }
}
