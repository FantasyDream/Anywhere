use crate::{features::catalog::BuiltinFeatureRegistration, features::snippets};

pub const REGISTRATIONS: &[BuiltinFeatureRegistration] = &[
    BuiltinFeatureRegistration::ordered("snippets", 140, || Box::new(snippets::Feature)),
];
