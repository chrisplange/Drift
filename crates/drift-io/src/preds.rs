//! The defaults and "is it the usual value?" tests the records' serde attributes name, once
//! each. A field holding its usual value is left out of the file, so these are part of the
//! format: each keeps its exact type and its exact comparison.

pub(crate) fn yes() -> bool {
    true
}

pub(crate) fn is_true(b: &bool) -> bool {
    *b
}

pub(crate) fn is_false(b: &bool) -> bool {
    !*b
}

/// Exactly `== 0.0` (true of `-0.0` too): never a tolerance, never a test of the bits.
pub(crate) fn is_zero_f64(v: &f64) -> bool {
    *v == 0.0
}

pub(crate) fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

pub(crate) fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

pub(crate) fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}
