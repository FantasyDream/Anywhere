use crate::host::{NativePackage, NativePackageReview};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum PackageTab {
    All,
    Native,
    #[default]
    Web,
}

type NativePackagesPageModel = super::model::PackageList<NativePackage>;

#[derive(Default)]
pub struct NativePackagesState {
    pub model: NativePackagesPageModel,
    pub review: Option<NativePackageReview>,
    pub uninstall_target: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(id: &str) -> NativePackage {
        NativePackage {
            source_id: format!("source-{id}"),
            id: id.into(),
            name: id.into(),
            version: "1.0.0".into(),
            digest: "digest".into(),
            entry: "plugin.js".into(),
            enabled: true,
            available: true,
            rollback: false,
            builtin: false,
            permissions: Vec::new(),
            storage_keys: Vec::new(),
            open_action_id: None,
        }
    }

    #[test]
    fn applying_native_packages_preserves_selection_by_id() {
        let mut model = NativePackagesPageModel::default();
        model.apply(vec![package("first"), package("second")]);
        model.select_next();
        assert_eq!(model.selected, 1);
        model.apply(vec![package("new"), package("second")]);
        assert_eq!(model.selected, 1);
        assert_eq!(model.packages[model.selected].id, "second");
    }

    #[test]
    fn native_package_selection_wraps_at_both_ends() {
        let mut model = NativePackagesPageModel::default();
        model.apply(vec![package("first"), package("second")]);
        model.select_previous();
        assert_eq!(model.selected, 1);
        model.select_next();
        assert_eq!(model.selected, 0);
        model.apply(Vec::new());
        assert_eq!(model.selected, 0);
        model.select_next();
        assert_eq!(model.selected, 0);
    }
}
