//! Generated code for schemas that cover all types and awkward names.

pub mod ecommerce {
    include!(concat!(env!("OUT_DIR"), "/ecommerce.rs"));
}

pub mod names {
    include!(concat!(env!("OUT_DIR"), "/names.rs"));
}

pub mod all_types {
    include!(concat!(env!("OUT_DIR"), "/all_types.rs"));
}

pub mod cases;
pub mod random;
