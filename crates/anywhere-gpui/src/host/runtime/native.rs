use super::*;
use crate::host::NativePackageReview;

pub enum InspectedPackage {
    Native(NativePackageReview),
    Web(WebPackageReview),
}

impl LiveLauncher {
    pub fn native_packages(&self) -> HostRequest<Vec<NativePackage>> {
        let application = self.application.clone();
        self.blocking_request(move || application.native_package_statuses())
    }

    pub fn inspect_native_package(
        &self,
        path: std::path::PathBuf,
        cancelled: Arc<std::sync::atomic::AtomicBool>,
    ) -> HostRequest<Option<NativePackageReview>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(None);
            }
            let review = application.inspect_native_package(&path)?;
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                let _ = application.cancel_native_review(&review.token);
                return Ok(None);
            }
            Ok(Some(review))
        })
    }

    pub fn inspect_package(
        &self,
        path: std::path::PathBuf,
        cancelled: Arc<std::sync::atomic::AtomicBool>,
        prefer_native: bool,
    ) -> HostRequest<Option<InspectedPackage>> {
        let application = self.application.clone();
        self.blocking_request(move || {
            let is_cancelled = || cancelled.load(std::sync::atomic::Ordering::Acquire);
            if is_cancelled() {
                return Ok(None);
            }
            match application.inspect_native_package(&path) {
                Ok(review) => {
                    if is_cancelled() {
                        let _ = application.cancel_native_review(&review.token);
                        return Ok(None);
                    }
                    Ok(Some(InspectedPackage::Native(review)))
                }
                Err(native_error) => {
                    if is_cancelled() {
                        return Ok(None);
                    }
                    match application.inspect_web_package(&path) {
                        Ok(review) => {
                            if is_cancelled() {
                                let _ = application.cancel_web_review(&review.token);
                                return Ok(None);
                            }
                            Ok(Some(InspectedPackage::Web(review)))
                        }
                        Err(web_error) => Err(if prefer_native {
                            native_error
                        } else {
                            web_error
                        }),
                    }
                }
            }
        })
    }

    pub fn cancel_native_review(&self, token: String) {
        let _ = self.application.cancel_native_review(&token);
    }

    pub fn approve_native_package(&self, token: String) -> HostRequest<Vec<NativePackage>> {
        let application = self.application.clone();
        self.blocking_request(move || application.approve_native_package(&token))
    }

    pub fn change_native_package(
        &self,
        package: &NativePackage,
        operation: crate::host::NativePackageOperation,
    ) -> HostRequest<Vec<NativePackage>> {
        let application = self.application.clone();
        let id = package.id.clone();
        let source_id = package.source_id.clone();
        let digest = package.digest.clone();
        self.blocking_request(move || {
            application.change_native_package(&id, &source_id, &digest, operation)
        })
    }
}
