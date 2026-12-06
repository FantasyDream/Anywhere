use crate::host::WebPackage;

#[derive(Clone, Debug, Default)]
pub struct WebPageModel {
    pub packages: Vec<WebPackage>,
    pub selected: usize,
}

impl WebPageModel {
    pub fn apply(&mut self, packages: Vec<WebPackage>) {
        let selected = self
            .packages
            .get(self.selected)
            .map(|package| package.id.clone());
        self.packages = packages;
        self.selected = selected
            .and_then(|id| self.packages.iter().position(|package| package.id == id))
            .unwrap_or(0);
        if self.selected >= self.packages.len() {
            self.selected = self.packages.len().saturating_sub(1);
        }
    }

    pub fn select_next(&mut self) {
        if !self.packages.is_empty() {
            self.selected = (self.selected + 1) % self.packages.len();
        }
    }

    pub fn select_previous(&mut self) {
        if !self.packages.is_empty() {
            self.selected = if self.selected == 0 {
                self.packages.len() - 1
            } else {
                self.selected - 1
            };
        }
    }
}
