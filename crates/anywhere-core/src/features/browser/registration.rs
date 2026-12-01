use crate::features::{browser, catalog::BuiltinFeatureRegistration};
pub const REGISTRATIONS: &[BuiltinFeatureRegistration] = &[
    BuiltinFeatureRegistration::ordered("browser", 115, || Box::new(browser::Feature)),
];
