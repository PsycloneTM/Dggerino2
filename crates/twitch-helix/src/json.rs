// SPDX-License-Identifier: MIT
//! Reading JSON the way the C++ does with Qt: a missing or mistyped value becomes the default.

use serde_json::Value;

/// A value read from JSON.
pub trait FromJson {
    /// Reads `value`.
    fn from_json(value: &Value) -> Self;
}

impl FromJson for String {
    fn from_json(value: &Value) -> Self {
        value.as_str().unwrap_or_default().to_owned()
    }
}

impl FromJson for bool {
    fn from_json(value: &Value) -> Self {
        value.as_bool().unwrap_or_default()
    }
}

impl FromJson for i64 {
    fn from_json(value: &Value) -> Self {
        value.as_i64().unwrap_or_default()
    }
}

impl<T: FromJson> FromJson for Vec<T> {
    fn from_json(value: &Value) -> Self {
        let items = value.as_array().into_iter().flatten();
        items.map(T::from_json).collect()
    }
}

/// `None` for anything but an object.
impl<T: FromJson> FromJson for Option<T> {
    fn from_json(value: &Value) -> Self {
        value.is_object().then(|| T::from_json(value))
    }
}

/// Defines structs that are read from JSON. Each field gives the JSON pointer of its value.
macro_rules! json_structs {
    ($(
        $(#[$meta:meta])*
        $name:ident { $( $(#[$field_meta:meta])* $field:ident: $type:ty = $path:literal, )* }
    )*) => {$(
        $(#[$meta])*
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name { $( $(#[$field_meta])* pub $field: $type, )* }

        impl $crate::json::FromJson for $name {
            fn from_json(value: &serde_json::Value) -> Self {
                let get = |path| value.pointer(path).unwrap_or(&serde_json::Value::Null);
                Self { $( $field: $crate::json::FromJson::from_json(get($path)), )* }
            }
        }
    )*};
}
pub(crate) use json_structs;
