//! Fuzzes the decoders of the screencast portal's responses.
//!
//! The application is a binary crate, so its decoder sources are included here
//! by path.

#![no_main]
// Only the decoders are exercised, not the rest of the included files.
#![allow(dead_code)]

#[path = "../../src/screencast_portal/types.rs"]
mod types;
#[path = "../../src/screencast_portal/variant_dict.rs"]
mod variant_dict;

use gtk::glib::{self, prelude::*};
use libfuzzer_sys::{arbitrary, fuzz_target};
use std::{borrow::Cow, collections::HashMap};

use self::{
    types::{SourceType, Stream},
    variant_dict::VariantDict,
};

#[derive(Debug, arbitrary::Arbitrary)]
enum Input<'a> {
    /// Serialized GVariant data of one of the types a response is made of,
    /// which need not be well formed.
    Serialized { type_index: u8, data: &'a [u8] },
    /// A well formed stream whose properties may be missing or mistyped, which
    /// random serialized data rarely produces.
    Stream {
        node_id: u32,
        size: Option<Value<'a>>,
        source_type: Option<Value<'a>>,
    },
}

#[derive(Debug, arbitrary::Arbitrary)]
enum Value<'a> {
    Uint(u32),
    Int(i32),
    Pair(i32, i32),
    UintPair(u32, u32),
    Text(&'a str),
    Nested(u32),
}

impl Value<'_> {
    fn to_variant(&self) -> glib::Variant {
        match *self {
            Self::Uint(value) => value.to_variant(),
            Self::Int(value) => value.to_variant(),
            Self::Pair(a, b) => (a, b).to_variant(),
            Self::UintPair(a, b) => (a, b).to_variant(),
            // GVariant strings cannot hold a nul byte.
            Self::Text(value) => value.replace('\0', "").to_variant(),
            Self::Nested(value) => value.to_variant().to_variant(),
        }
    }
}

/// The types serialized data is read as.
fn serialized_types() -> [Cow<'static, glib::VariantTy>; 4] {
    [
        // Also the type of the `(response, results)` tuple.
        Stream::static_variant_type(),
        VariantDict::static_variant_type(),
        Vec::<Stream>::static_variant_type(),
        glib::Variant::static_variant_type(),
    ]
}

/// Decodes `variant` the ways the application decodes a portal response.
fn decode(variant: &glib::Variant) {
    let _ = variant.get::<Stream>();
    let _ = variant.get::<Vec<Stream>>();

    // The `(response, results)` tuple of the `Response` signal.
    let response = variant.get::<(u32, VariantDict)>().map(|(_, dict)| dict);

    for dict in [variant.get::<VariantDict>(), response]
        .into_iter()
        .flatten()
    {
        let _ = dict.get_flatten::<String>("session_handle");
        let _ = dict.get_flatten::<Vec<Stream>>("streams");
        let _ = dict.get::<String>("restore_token");
        let _ = format!("{dict:?}");
    }
}

fuzz_target!(|input: Input| {
    match input {
        Input::Serialized { type_index, data } => {
            let types = serialized_types();
            let type_ = &types[usize::from(type_index) % types.len()];
            // An owned copy, because GLib requires aligned data and `data` starts
            // at an arbitrary offset in the fuzzer's input.
            #[allow(clippy::unnecessary_to_owned)]
            let variant = glib::Variant::from_data_with_type(data.to_vec(), type_);
            decode(&variant);

            // `v` carries its own type, so this reaches arbitrary ones.
            // `as_variant` does not check the type itself.
            if variant.type_() == glib::VariantTy::VARIANT
                && let Some(inner) = variant.as_variant()
            {
                decode(&inner);
            }
        }
        Input::Stream {
            node_id,
            size,
            source_type,
        } => {
            // A `HashMap` boxes each value once, as `a{sv}` expects, where
            // `VariantDict::insert` would box a `glib::Variant` twice.
            let mut props = HashMap::new();
            if let Some(value) = &size {
                props.insert("size", value.to_variant());
            }
            if let Some(value) = &source_type {
                props.insert("source_type", value.to_variant());
            }
            let variant = (node_id, props).to_variant();

            let stream = variant.get::<Stream>().expect("well formed stream");
            assert_eq!(stream.node_id(), node_id);
            assert_eq!(
                stream.size(),
                match size {
                    Some(Value::Pair(a, b)) => Some((a, b)),
                    _ => None,
                }
            );
            assert_eq!(
                stream.source_type(),
                match source_type {
                    Some(Value::Uint(bits)) => SourceType::from_bits(bits),
                    _ => None,
                }
            );

            let streams = vec![variant.clone(); 2];
            let streams =
                glib::Variant::array_from_iter_with_type(&Stream::static_variant_type(), streams);
            let results = HashMap::from([("streams", streams)]);
            let response = (0_u32, results).to_variant();
            let (_, results) = response.get::<(u32, VariantDict)>().unwrap();
            let streams = results.get_flatten::<Vec<Stream>>("streams").unwrap();
            assert_eq!(streams.len(), 2);
            decode(&response);
            decode(&variant);
        }
    }
});
