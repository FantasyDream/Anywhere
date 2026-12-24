use crate::host::{NativePackage, WebPackage};

pub type WebPageModel = PackageList<WebPackage>;

#[derive(Clone, Debug)]
pub struct PackageList<T> {
    pub packages: Vec<T>,
    pub selected: usize,
}

impl<T> Default for PackageList<T> {
    fn default() -> Self {
        Self {
            packages: Vec::new(),
            selected: 0,
        }
    }
}

pub trait PackageIdentity {
    fn id(&self) -> &str;
    fn installation(&self) -> (&str, &str);
}

impl PackageIdentity for WebPackage {
    fn id(&self) -> &str {
        &self.id
    }
    fn installation(&self) -> (&str, &str) {
        (&self.source_id, &self.digest)
    }
}

impl PackageIdentity for NativePackage {
    fn id(&self) -> &str {
        &self.id
    }
    fn installation(&self) -> (&str, &str) {
        (&self.source_id, &self.digest)
    }
}

impl<T: PackageIdentity> PackageList<T> {
    pub fn apply(&mut self, packages: Vec<T>) {
        self.selected = self
            .packages
            .get(self.selected)
            .and_then(|old| packages.iter().position(|p| p.id() == old.id()))
            .unwrap_or_default();
        self.packages = packages;
    }

    pub(super) fn refresh(&mut self, packages: Vec<T>, uninstall: &mut Option<String>) {
        if let Some(id) = uninstall.as_deref() {
            let before = self.packages.iter().find(|p| p.id() == id);
            let after = packages.iter().find(|p| p.id() == id);
            if !matches!((before, after), (Some(a), Some(b)) if a.installation() == b.installation())
            {
                *uninstall = None;
            }
        }
        self.apply(packages);
    }

    pub(super) fn step(&mut self, forward: bool) -> usize {
        self.selected =
            super::super::page_state::step_wrapped(self.selected, self.packages.len(), forward);
        self.selected
    }

    pub fn select_next(&mut self) {
        self.step(true);
    }

    pub fn select_previous(&mut self) {
        self.step(false);
    }
}
