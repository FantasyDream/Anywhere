//! Kernel start time remains available when Finder has no NSRunningApplication launch date.
use crate::ApplicationInfo;
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;

fn process(pid: i32) -> Option<libc::proc_bsdinfo> {
    if pid <= 0 {
        return None;
    }
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: PROC_PIDTBSDINFO writes exactly this layout on success. Never read a short response.
    unsafe {
        let n = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        (n == size).then(|| info.assume_init())
    }
}

pub(super) fn instance(pid: i32) -> Option<String> {
    let info = process(pid)?;
    Some(format!(
        "proc:{}:{}",
        info.pbi_start_tvsec, info.pbi_start_tvusec
    ))
}

/// Numeric reasons are also used by existing Finder diagnostics.
pub(super) fn status(app: &ApplicationInfo) -> i32 {
    let Some(expected) = app.instance_id.as_deref() else {
        return 0;
    };
    if app.pid <= 0
        || app.bundle_id.is_empty()
        || expected.is_empty()
        || app.bundle_id.contains('\0')
        || expected.contains('\0')
    {
        return 0;
    }
    autoreleasepool(|_| {
        let Some(running) = NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid)
        else {
            return 2;
        };
        let Some(actual) = instance(app.pid) else {
            return 2;
        };
        if running.isTerminated() {
            3
        } else if running
            .bundleIdentifier()
            .is_none_or(|id| id.to_string() != app.bundle_id)
        {
            4
        } else if actual != expected {
            5
        } else {
            1
        }
    })
}

pub(super) fn belongs_to(child: i32, root: i32) -> bool {
    let (Some(root_info), Some(child_info)) = (process(root), process(child)) else {
        return false;
    };
    if (child_info.pbi_start_tvsec, child_info.pbi_start_tvusec)
        < (root_info.pbi_start_tvsec, root_info.pbi_start_tvusec)
    {
        return false;
    }
    let mut pid = child;
    for _ in 0..8 {
        if pid == root {
            return true;
        }
        let Some(info) = process(pid) else {
            return false;
        };
        let parent = info.pbi_ppid as i32;
        if parent <= 1 || parent == pid {
            return false;
        }
        pid = parent;
    }
    pid == root
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::ns_string;
    fn verify_finder() {
        let pid = autoreleasepool(|_| {
            NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!(
                "com.apple.finder"
            ))
            .firstObject()
            .unwrap()
            .processIdentifier()
        });
        let app = ApplicationInfo {
            pid,
            instance_id: instance(pid),
            name: "Finder".into(),
            bundle_id: "com.apple.finder".into(),
        };
        for _ in 0..8 {
            assert_eq!(status(&app), 1);
        }
        for (bundle, code) in [("wrong.bundle", 4), ("", 0)] {
            assert_eq!(
                status(&ApplicationInfo {
                    bundle_id: bundle.into(),
                    ..app.clone()
                }),
                code
            );
        }
        assert_eq!(
            status(&ApplicationInfo {
                instance_id: Some("proc:0:0".into()),
                ..app.clone()
            }),
            5
        );
        for pid in [i32::MAX, 0] {
            assert_ne!(status(&ApplicationInfo { pid, ..app.clone() }), 1);
        }
        assert_eq!(
            status(&ApplicationInfo {
                instance_id: None,
                ..app
            }),
            0
        );
    }
    #[test]
    fn finder_identity_on_caller_and_worker() {
        verify_finder();
        std::thread::spawn(verify_finder).join().unwrap();
    }
}
