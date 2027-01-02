use crate::{features::calculator, features::catalog::BuiltinFeatureRegistration};

pub const REGISTRATIONS: &[BuiltinFeatureRegistration] = &[
    BuiltinFeatureRegistration::ordered("calculator", 130, || Box::new(calculator::Feature)),
];
