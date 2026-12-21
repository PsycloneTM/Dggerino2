// SPDX-License-Identifier: MIT
//! Lenient JSON accessors. The DGG servers are not strict about types, and the C++ port read
//! everything through `QJsonValue::toX()`, which turns a wrong type into a default. These helpers
//! keep that behaviour so one odd field never rejects a whole event.

use serde_json::Value;

/// `value[key]` as a string, or `""` if missing or not a string.
pub(crate) fn str_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// `value[key]` as a bool, or `false`.
pub(crate) fn bool_of(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// `value[key]` as an `i32` (JSON numbers are doubles in Qt, so `2.0` counts), or 0.
pub(crate) fn i32_of(value: &Value, key: &str) -> i32 {
    let n = clamped_i64(
        value.get(key).and_then(Value::as_f64).unwrap_or(0.0),
        i64::from(i32::MAX),
    );
    i32::try_from(n).unwrap_or(0)
}

/// `value[key]` as a list of strings; non-string entries become `""` like `QJsonValue::toString`.
pub(crate) fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// A double clamped into `[-limit, limit]` and truncated; NaN is 0 (`dggClampedInt64`).
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn clamped_i64(value: f64, limit: i64) -> i64 {
    if value.is_nan() {
        return 0;
    }
    #[allow(clippy::cast_precision_loss)]
    let bound = limit as f64;
    value.clamp(-bound, bound) as i64
}

/// Default bound of [`clamped_i64`] in the C++ code (`std::numeric_limits<qint64>::max()`).
pub(crate) const I64_LIMIT: i64 = i64::MAX;
