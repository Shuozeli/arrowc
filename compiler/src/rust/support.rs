//! The functions that generated code calls. A file gets only those it needs.

use std::collections::BTreeSet;

use proc_macro2::TokenStream;
use quote::quote;

/// The name of the module that holds them. A schema cannot have it: names of
/// modules never start with an underscore followed by a letter.
pub const MODULE: &str = "__arrowc";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Support {
    Mismatch,
    Column,
    Required,
    Nulls,
    Offsets,
    Text,
    Bytes,
    FixedBytes,
    Dictionary,
    Split,
}

impl Support {
    pub fn name(self) -> &'static str {
        match self {
            Self::Mismatch => "mismatch",
            Self::Column => "column",
            Self::Required => "required",
            Self::Nulls => "nulls",
            Self::Offsets => "offsets",
            Self::Text => "text",
            Self::Bytes => "bytes",
            Self::FixedBytes => "fixed_bytes",
            Self::Dictionary => "dictionary",
            Self::Split => "split",
        }
    }

    fn needs(self) -> &'static [Support] {
        match self {
            Self::Column => &[Self::Mismatch],
            Self::Text | Self::Bytes => &[Self::Nulls, Self::Offsets],
            Self::FixedBytes => &[Self::Nulls],
            Self::Mismatch
            | Self::Required
            | Self::Nulls
            | Self::Offsets
            | Self::Dictionary
            | Self::Split => &[],
        }
    }

    fn code(self) -> TokenStream {
        match self {
            Self::Mismatch => quote! {
                pub fn mismatch(
                    path: &str,
                    expected: &str,
                    found: &::arrow::datatypes::DataType,
                ) -> ::arrow::error::ArrowError {
                    ::arrow::error::ArrowError::SchemaError(format!(
                        "column '{path}': expected {expected}, found {found}"
                    ))
                }
            },
            Self::Column => quote! {
                /// The array as its own type.
                pub fn column<'a, A: 'static>(
                    array: Option<&'a ::arrow::array::ArrayRef>,
                    path: &str,
                    expected: &str,
                    is_expected: fn(&::arrow::datatypes::DataType) -> bool,
                ) -> Result<&'a A, ::arrow::error::ArrowError> {
                    let array = array.ok_or_else(|| {
                        ::arrow::error::ArrowError::SchemaError(format!("column '{path}' is missing"))
                    })?;
                    Some(array)
                        .filter(|array| is_expected(array.data_type()))
                        .and_then(|array| array.as_any().downcast_ref())
                        .ok_or_else(|| mismatch(path, expected, array.data_type()))
                }
            },
            Self::Required => quote! {
                pub fn required<T>(
                    value: Option<T>,
                    path: &str,
                ) -> Result<T, ::arrow::error::ArrowError> {
                    value.ok_or_else(|| {
                        ::arrow::error::ArrowError::InvalidArgumentError(format!(
                            "column '{path}' has a null but is not nullable"
                        ))
                    })
                }
            },
            Self::Nulls => quote! {
                pub fn nulls<T>(values: &[Option<&T>]) -> Option<::arrow::buffer::NullBuffer> {
                    values
                        .iter()
                        .any(Option::is_none)
                        .then(|| values.iter().map(Option::is_some).collect())
                }
            },
            Self::Offsets => quote! {
                pub fn offsets<O: ::arrow::array::OffsetSizeTrait>(
                    lengths: impl Iterator<Item = usize>,
                ) -> Result<::arrow::buffer::OffsetBuffer<O>, ::arrow::error::ArrowError> {
                    let mut end = 0_usize;
                    let mut offsets = vec![O::zero()];
                    for length in lengths {
                        end = end.saturating_add(length);
                        offsets.push(
                            O::from_usize(end)
                                .ok_or(::arrow::error::ArrowError::OffsetOverflowError(end))?,
                        );
                    }
                    Ok(::arrow::buffer::OffsetBuffer::new(offsets.into()))
                }
            },
            Self::Text => quote! {
                pub fn text<O: ::arrow::array::OffsetSizeTrait>(
                    values: &[Option<&String>],
                ) -> Result<::arrow::array::ArrayRef, ::arrow::error::ArrowError> {
                    let offsets =
                        offsets::<O>(values.iter().map(|value| value.map_or(0, |value| value.len())))?;
                    let text: String = values.iter().flatten().map(|value| value.as_str()).collect();
                    Ok(::std::sync::Arc::new(::arrow::array::GenericStringArray::try_new(
                        offsets,
                        text.into_bytes().into(),
                        nulls(values),
                    )?))
                }
            },
            Self::Bytes => quote! {
                pub fn bytes<O: ::arrow::array::OffsetSizeTrait>(
                    values: &[Option<&Vec<u8>>],
                ) -> Result<::arrow::array::ArrayRef, ::arrow::error::ArrowError> {
                    let offsets =
                        offsets::<O>(values.iter().map(|value| value.map_or(0, |value| value.len())))?;
                    let bytes: Vec<u8> = values.iter().flatten().flat_map(|value| value.iter()).copied().collect();
                    Ok(::std::sync::Arc::new(::arrow::array::GenericBinaryArray::try_new(
                        offsets,
                        bytes.into(),
                        nulls(values),
                    )?))
                }
            },
            Self::FixedBytes => quote! {
                pub fn fixed_bytes<const WIDTH: usize>(
                    width: i32,
                    values: &[Option<&[u8; WIDTH]>],
                ) -> Result<::arrow::array::ArrayRef, ::arrow::error::ArrowError> {
                    let mut bytes = Vec::with_capacity(values.len() * WIDTH);
                    for value in values {
                        bytes.extend_from_slice(value.unwrap_or(&[0; WIDTH]));
                    }
                    Ok(::std::sync::Arc::new(::arrow::array::FixedSizeBinaryArray::try_new(
                        width,
                        bytes.into(),
                        nulls(values),
                    )?))
                }
            },
            Self::Dictionary => quote! {
                /// Stores every distinct value once.
                pub fn dictionary<K: ::arrow::datatypes::ArrowDictionaryKeyType>(
                    values: &::arrow::array::ArrayRef,
                ) -> Result<::arrow::array::ArrayRef, ::arrow::error::ArrowError> {
                    use ::arrow::array::Array;
                    use ::arrow::datatypes::ArrowNativeType;
                    let field = ::arrow::row::SortField::new(values.data_type().clone());
                    let rows = ::arrow::row::RowConverter::new(vec![field])?
                        .convert_columns(::std::slice::from_ref(values))?;
                    let mut keys = ::std::collections::HashMap::new();
                    let mut distinct = Vec::new();
                    let mut indexes = Vec::with_capacity(values.len());
                    for index in 0..values.len() {
                        if values.is_null(index) {
                            indexes.push(None);
                            continue;
                        }
                        let key = match keys.entry(rows.row(index)) {
                            ::std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
                            ::std::collections::hash_map::Entry::Vacant(entry) => {
                                let key = <K::Native as ArrowNativeType>::from_usize(distinct.len())
                                    .ok_or(::arrow::error::ArrowError::DictionaryKeyOverflowError)?;
                                distinct.push(index as u64);
                                *entry.insert(key)
                            }
                        };
                        indexes.push(Some(key));
                    }
                    let distinct = ::arrow::array::UInt64Array::from(distinct);
                    Ok(::std::sync::Arc::new(::arrow::array::DictionaryArray::<K>::try_new(
                        indexes.into_iter().collect(),
                        ::arrow::compute::take(values, &distinct, None)?,
                    )?))
                }
            },
            Self::Split => quote! {
                /// Cuts the items of all lists into one `Vec` per list.
                pub fn split<T, U>(
                    items: Vec<T>,
                    lengths: impl Iterator<Item = usize>,
                    nulls: Option<&::arrow::buffer::NullBuffer>,
                    convert: impl Fn(T) -> Result<U, ::arrow::error::ArrowError>,
                ) -> Result<Vec<Option<Vec<U>>>, ::arrow::error::ArrowError> {
                    let mut items = items.into_iter();
                    lengths
                        .enumerate()
                        .map(|(index, length)| {
                            let items = items.by_ref().take(length);
                            if nulls.is_some_and(|nulls| nulls.is_null(index)) {
                                items.for_each(drop);
                                Ok(None)
                            } else {
                                items.map(&convert).collect::<Result<_, _>>().map(Some)
                            }
                        })
                        .collect()
                }
            },
        }
    }
}

/// The code of these functions and all functions they call.
pub fn code(used: &BTreeSet<Support>) -> TokenStream {
    let mut all = used.clone();
    for support in used {
        all.extend(support.needs());
    }
    all.into_iter().map(Support::code).collect()
}
