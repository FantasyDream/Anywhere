use super::{ApplicationRuntime, RuntimePaths, SharedServices};
use crate::application::{
    builtin_registry,
    native_plugins::{NativePackageStore, BUILTIN_NATIVE_PACKAGES},
    settings_service::SettingsService,
    web_plugins::WebPackageStore,
    Application,
};
use crate::persistence::usage::SqliteUsageRepository;
use anyhow::Result;
use anywhere_platform::Platform;
use anywhere_protocol::{native_plugin::NativePlatform, web_plugin::WebPlatform};
use std::sync::{Arc, Mutex};

fn resolve_web_platform(platform: &dyn anywhere_platform::Platform) -> Option<WebPlatform> {
    match platform.web_platform_id() {
        Some("macos") => Some(WebPlatform::Macos),
        Some("windows") => Some(WebPlatform::Windows),
        _ => None,
    }
}

fn resolve_native_platform(platform: &dyn anywhere_platform::Platform) -> Option<NativePlatform> {
    match platform.web_platform_id() {
        Some("macos") => Some(NativePlatform::Macos),
        Some("windows") => Some(NativePlatform::Windows),
        _ => None,
    }
}

impl ApplicationRuntime {
    pub fn open(paths: RuntimePaths) -> Result<Arc<Self>> {
        Self::open_with_platform(paths, anywhere_platform::native_platform()?)
    }

    pub fn open_with_platform(
        paths: RuntimePaths,
        platform: Arc<dyn Platform>,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&paths.data_directory)?;
        let mut diagnostics = Vec::new();
        let history = match SqliteUsageRepository::open(&paths.data_directory.join("usage.sqlite3"))
        {
            Ok(history) => {
                Box::new(history) as Box<dyn crate::core::ranking::usage::UsageRepository>
            }
            Err(error) => {
                tracing::error!(error = %error, "usage_history_unavailable");
                diagnostics.push(format!(
                    "Usage history is unavailable; this session will not be saved: {error:#}"
                ));
                Box::new(crate::core::ranking::usage::MemoryUsage::default())
            }
        };
        let application = Arc::new(Application::new(
            platform,
            builtin_registry(),
            history,
            diagnostics,
        ));
        let settings = SettingsService::open(
            paths.data_directory.join("extensions.json"),
            application.as_ref(),
        )?;
        application.configure_web_storage(
            crate::persistence::module_storage::ModuleStorageHost::open(
                &paths.data_directory.join("web-storage.sqlite3"),
            )?,
        )?;
        application.configure_native_storage(
            crate::persistence::module_storage::ModuleStorageHost::open(
                &paths.data_directory.join("native-storage.sqlite3"),
            )?,
        )?;

        // Native packages win over legacy Web packages with the same id. Open
        // the native store first so the Web store can disable superseded receipts.
        let native_platform = resolve_native_platform(application.platform());
        let native_packages = match native_platform {
            Some(platform) => {
                let store = match NativePackageStore::open_with_builtins(
                    paths.data_directory.join("native-packages"),
                    platform,
                    BUILTIN_NATIVE_PACKAGES,
                    application.as_ref(),
                ) {
                    Ok(store) => Some(store),
                    Err(error) => {
                        tracing::warn!(%error, "native_packages_unavailable");
                        application.publish_native_catalog(Default::default())?;
                        None
                    }
                };
                Mutex::new(store)
            }
            None => Mutex::new(None),
        };

        let web_platform = resolve_web_platform(application.platform());
        let web_packages = match web_platform {
            Some(platform) => {
                let store = match WebPackageStore::open_with_builtins(
                    paths.data_directory.join("web-packages"),
                    platform,
                    crate::application::web_plugins::BUILTIN_WEB_PACKAGES,
                    application.as_ref(),
                ) {
                    Ok(store) => Some(store),
                    Err(error) => {
                        tracing::warn!(%error, "web_packages_unavailable");
                        application.publish_web_catalog(Default::default())?;
                        None
                    }
                };
                Mutex::new(store)
            }
            None => Mutex::new(None),
        };

        let shared = Arc::new(SharedServices {
            clipboard: settings.clipboard(),
            history: settings.application_history()?,
            browser: settings.browser()?,
            settings: Mutex::new(settings),
            web_packages,
            native_packages,
            web_platform,
            paths,
        });
        Ok(Arc::new(Self::new_window(application, shared)))
    }
}
