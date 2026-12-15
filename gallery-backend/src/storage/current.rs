//! Compile-time selection of the active durable format.
pub use super::v7::{RawV7Bytes as RawRecordBytes, V7AbstractData as StoredRecord};
pub const DB_FILE_NAME: &str = "index_v7.redb";
pub const SCHEMA_VERSION: u32 = 7;
pub const MIGRATING_DB_NAME: &str = "index_v7.redb.migrating";
