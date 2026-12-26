//! Random Arrow data for any schema.

use std::sync::Arc;

use arrow::array::{
    make_array, Array, ArrayData, ArrayRef, BooleanArray, DictionaryArray, FixedSizeBinaryArray,
    FixedSizeListArray, GenericBinaryArray, GenericListArray, GenericStringArray, MapArray,
    NullArray, OffsetSizeTrait, PrimitiveArray, RecordBatch, StructArray, UnionArray,
};
use arrow::buffer::{Buffer, NullBuffer, OffsetBuffer};
use arrow::datatypes::{
    ArrowDictionaryKeyType, ArrowNativeType, DataType, Field, Int16Type, Int32Type, Int64Type,
    Int8Type, SchemaRef, UInt16Type, UInt32Type, UInt64Type, UInt8Type,
};
use rand::rngs::StdRng;
use rand::Rng;

fn random_nulls(random: &mut StdRng, len: usize, nullable: bool) -> Option<NullBuffer> {
    nullable.then(|| (0..len).map(|_| random.random_bool(0.7)).collect())
}

fn random_offsets<O: OffsetSizeTrait>(random: &mut StdRng, len: usize) -> OffsetBuffer<O> {
    OffsetBuffer::from_lengths((0..len).map(|_| random.random_range(0..4)))
}

fn end<O: OffsetSizeTrait>(offsets: &OffsetBuffer<O>) -> usize {
    offsets[offsets.len() - 1].as_usize()
}

fn random_text<O: OffsetSizeTrait>(
    random: &mut StdRng,
    len: usize,
    nulls: Option<NullBuffer>,
) -> ArrayRef {
    let words = ["", "a", "long text with spaces", "größe", "\u{1F4BB}"];
    let text: GenericStringArray<O> = (0..len)
        .map(|_| Some(words[random.random_range(0..words.len())]))
        .collect();
    let (offsets, values, _) = text.into_parts();
    Arc::new(GenericStringArray::new(offsets, values, nulls))
}

fn random_bytes<O: OffsetSizeTrait>(
    random: &mut StdRng,
    len: usize,
    nulls: Option<NullBuffer>,
) -> ArrayRef {
    let offsets = random_offsets::<O>(random, len);
    let bytes: Vec<u8> = (0..end(&offsets)).map(|_| random.random()).collect();
    Arc::new(GenericBinaryArray::new(offsets, bytes.into(), nulls))
}

fn random_list<O: OffsetSizeTrait>(
    random: &mut StdRng,
    item: &Arc<Field>,
    len: usize,
    nulls: Option<NullBuffer>,
) -> ArrayRef {
    let offsets = random_offsets::<O>(random, len);
    let items = random_array(random, item.data_type(), end(&offsets), item.is_nullable());
    Arc::new(GenericListArray::new(item.clone(), offsets, items, nulls))
}

fn random_dictionary<K: ArrowDictionaryKeyType>(
    random: &mut StdRng,
    value: &DataType,
    len: usize,
    nulls: Option<NullBuffer>,
) -> ArrayRef {
    // Values without nulls: `arrow` does not see nulls of the values and of the
    // keys as equal.
    let values = random_array(random, value, 5, false);
    let keys = (0..len)
        .map(|_| K::Native::usize_as(random.random_range(0..5)))
        .collect::<Vec<_>>();
    Arc::new(DictionaryArray::<K>::new(
        PrimitiveArray::new(keys.into(), nulls),
        values,
    ))
}

/// A number that every Arrow library accepts for the type, or nothing if all
/// bits are fine.
fn random_number(random: &mut StdRng, data_type: &DataType) -> Option<i128> {
    match data_type {
        DataType::Decimal128(..) | DataType::Decimal256(..) => {
            Some(random.random_range(-9_999_999_999..=9_999_999_999))
        }
        DataType::Date32 => Some(random.random_range(-10_000..10_000)),
        // Whole days in milliseconds.
        DataType::Date64 => Some(random.random_range(-10_000..10_000) * 86_400_000),
        // Less than a day in any unit.
        DataType::Time32(_) | DataType::Time64(_) => Some(random.random_range(0..86_400)),
        DataType::Timestamp(..) | DataType::Duration(_) => {
            Some(random.random_range(-1_000_000_000..1_000_000_000))
        }
        _ => None,
    }
}

fn random_primitive(
    random: &mut StdRng,
    data_type: &DataType,
    len: usize,
    nulls: Option<NullBuffer>,
) -> ArrayRef {
    let width = data_type.primitive_width().expect("a primitive type");
    let mut bytes = Vec::with_capacity(len * width);
    for _ in 0..len {
        match random_number(random, data_type) {
            Some(number) => {
                let sign = if number < 0 { u8::MAX } else { 0 };
                let number = number.to_le_bytes().into_iter();
                bytes.extend(number.chain(std::iter::repeat(sign)).take(width));
            }
            // Keeps the exponent of floats below the one of NaN.
            None => bytes.extend((0..width).map(|_| random.random::<u8>() & 0b1011_1011)),
        }
    }
    // Copies the bytes into memory with the alignment of the type.
    let data = ArrayData::builder(data_type.clone())
        .len(len)
        .add_buffer(Buffer::from(bytes))
        .nulls(nulls)
        .align_buffers(true)
        .build()
        .expect("valid data");
    make_array(data)
}

fn random_array(random: &mut StdRng, data_type: &DataType, len: usize, nullable: bool) -> ArrayRef {
    let nulls = random_nulls(random, len, nullable);
    match data_type {
        DataType::Null => Arc::new(NullArray::new(len)),
        DataType::Boolean => {
            let values = (0..len).map(|_| random.random_bool(0.5)).collect();
            Arc::new(BooleanArray::new(values, nulls))
        }
        DataType::Utf8 => random_text::<i32>(random, len, nulls),
        DataType::LargeUtf8 => random_text::<i64>(random, len, nulls),
        DataType::Binary => random_bytes::<i32>(random, len, nulls),
        DataType::LargeBinary => random_bytes::<i64>(random, len, nulls),
        DataType::FixedSizeBinary(width) => {
            let bytes: Vec<u8> = (0..len * *width as usize)
                .map(|_| random.random())
                .collect();
            Arc::new(FixedSizeBinaryArray::new(*width, bytes.into(), nulls))
        }
        DataType::List(item) => random_list::<i32>(random, item, len, nulls),
        DataType::LargeList(item) => random_list::<i64>(random, item, len, nulls),
        DataType::FixedSizeList(item, size) => {
            let items = random_array(
                random,
                item.data_type(),
                len * *size as usize,
                item.is_nullable(),
            );
            Arc::new(FixedSizeListArray::new(item.clone(), *size, items, nulls))
        }
        DataType::Struct(fields) => {
            let columns = fields
                .iter()
                .map(|field| random_array(random, field.data_type(), len, field.is_nullable()))
                .collect();
            Arc::new(StructArray::new(fields.clone(), columns, nulls))
        }
        DataType::Map(entries, sorted) => {
            let offsets = random_offsets::<i32>(random, len);
            let values = random_array(random, entries.data_type(), end(&offsets), false);
            let values = StructArray::from(values.to_data());
            Arc::new(MapArray::new(
                entries.clone(),
                offsets,
                values,
                nulls,
                *sorted,
            ))
        }
        DataType::Dictionary(key, value) => match key.as_ref() {
            DataType::Int8 => random_dictionary::<Int8Type>(random, value, len, nulls),
            DataType::Int16 => random_dictionary::<Int16Type>(random, value, len, nulls),
            DataType::Int32 => random_dictionary::<Int32Type>(random, value, len, nulls),
            DataType::Int64 => random_dictionary::<Int64Type>(random, value, len, nulls),
            DataType::UInt8 => random_dictionary::<UInt8Type>(random, value, len, nulls),
            DataType::UInt16 => random_dictionary::<UInt16Type>(random, value, len, nulls),
            DataType::UInt32 => random_dictionary::<UInt32Type>(random, value, len, nulls),
            DataType::UInt64 => random_dictionary::<UInt64Type>(random, value, len, nulls),
            other => panic!("{other} is not a dictionary key"),
        },
        DataType::Union(fields, _) => {
            let mut lengths = vec![0_i32; fields.len()];
            let (ids, offsets): (Vec<i8>, Vec<i32>) = (0..len)
                .map(|_| {
                    let member = random.random_range(0..fields.len());
                    lengths[member] += 1;
                    (member as i8, lengths[member] - 1)
                })
                .unzip();
            let children = fields
                .iter()
                .zip(&lengths)
                .map(|((_, field), len)| {
                    // A null of a member is a null of the union.
                    let nullable = nullable && field.is_nullable();
                    random_array(random, field.data_type(), *len as usize, nullable)
                })
                .collect();
            let array =
                UnionArray::try_new(fields.clone(), ids.into(), Some(offsets.into()), children);
            Arc::new(array.expect("a valid union"))
        }
        primitive => random_primitive(random, primitive, len, nulls),
    }
}

pub fn random_batch(random: &mut StdRng, schema: &SchemaRef, len: usize) -> RecordBatch {
    let columns = schema
        .fields()
        .iter()
        .map(|field| random_array(random, field.data_type(), len, field.is_nullable()))
        .collect();
    RecordBatch::try_new(schema.clone(), columns).expect("a valid batch")
}
