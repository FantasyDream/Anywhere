use crate::features::{catalog::BuiltinFeatureRegistration, text_pad};

pub const REGISTRATIONS: &[BuiltinFeatureRegistration] = &[BuiltinFeatureRegistration::ordered(
    "text_pad",
    120,
    || Box::new(text_pad::Feature),
)];
