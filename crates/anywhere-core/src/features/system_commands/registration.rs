use crate::{features::catalog::BuiltinFeatureRegistration, features::system_commands};

pub const REGISTRATIONS: &[BuiltinFeatureRegistration] = &[
    BuiltinFeatureRegistration::ordered("system_commands", 150, || {
        Box::new(system_commands::Feature)
    }),
];
