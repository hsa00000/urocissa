//! Frozen V7 bitcode wire schema. Keep this shape and its V6 dependency frozen.
//! Composition reuses the complete V6 record without cloning its dynamic fields.

use anyhow::Result;
use bitcode::{Decode, Encode};
use redb::{TypeName, Value};

use super::v6::V6AbstractData;
use crate::public::structure::abstract_data::AbstractData;

#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct V7AbstractData {
    pub base: V6AbstractData,
    pub timestamp_override_ms: Option<i64>,
}

impl From<V6AbstractData> for V7AbstractData {
    fn from(base: V6AbstractData) -> Self {
        Self {
            base,
            timestamp_override_ms: None,
        }
    }
}

impl From<&AbstractData> for V7AbstractData {
    fn from(data: &AbstractData) -> Self {
        Self {
            timestamp_override_ms: data.timestamp_override_ms(),
            base: V6AbstractData::from(data),
        }
    }
}

impl From<AbstractData> for V7AbstractData {
    fn from(data: AbstractData) -> Self {
        Self {
            timestamp_override_ms: data.timestamp_override_ms(),
            base: V6AbstractData::from(data),
        }
    }
}

impl V7AbstractData {
    pub fn into_domain(self) -> Result<AbstractData> {
        let mut data = self.base.into_domain()?;
        data.set_timestamp_override_ms(self.timestamp_override_ms);
        Ok(data)
    }
}

impl std::ops::Deref for V7AbstractData {
    type Target = V6AbstractData;
    fn deref(&self) -> &Self::Target {
        &self.base
    }
}

impl std::ops::DerefMut for V7AbstractData {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.base
    }
}

#[derive(Debug)]
pub struct RawV7Bytes;

impl Value for RawV7Bytes {
    type SelfType<'a> = &'a [u8];
    type AsBytes<'a> = &'a [u8];
    fn fixed_width() -> Option<usize> {
        None
    }
    fn from_bytes<'a>(data: &'a [u8]) -> Self::SelfType<'a>
    where
        Self: 'a,
    {
        data
    }
    fn as_bytes<'a, 'b: 'a>(value: &'a Self::SelfType<'b>) -> Self::AsBytes<'a>
    where
        Self: 'b,
    {
        value
    }
    fn type_name() -> TypeName {
        TypeName::new("AbstractDataV7")
    }
}

impl Value for V7AbstractData {
    type SelfType<'a> = Self;
    type AsBytes<'a> = Vec<u8>;
    fn fixed_width() -> Option<usize> {
        None
    }
    fn from_bytes<'a>(data: &'a [u8]) -> Self
    where
        Self: 'a,
    {
        bitcode::decode(data).expect("failed to decode V7 record")
    }
    fn as_bytes<'a, 'b: 'a>(value: &'a Self::SelfType<'b>) -> Vec<u8> {
        bitcode::encode(value)
    }
    fn type_name() -> TypeName {
        RawV7Bytes::type_name()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Frozen historical V6 payload followed by V7's absent override tag.
    const GOLDEN: &[u8] = &[
        0, 9, 118, 54, 45, 103, 111, 108, 100, 101, 110, 0, 0, 1, 3, 6, 57, 4, 37, 1, 7, 99, 117,
        114, 114, 101, 110, 116, 0, 1, 0, 1, 0, 56, 254, 255, 255, 255, 255, 255, 255, 9, 118, 54,
        45, 103, 111, 108, 100, 101, 110, 6, 84, 4, 20, 4, 40, 4, 119, 101, 98, 112, 0, 0, 0, 1, 6,
        98, 46, 119, 101, 98, 112, 6, 3, 6, 4, 0,
    ];
    #[test]
    fn frozen_v7_bytes_and_override_semantics() {
        let record: V7AbstractData = bitcode::decode(GOLDEN).unwrap();
        assert_eq!(record.id(), "v6-golden");
        assert_eq!(record.timestamp_override_ms, None);
        assert_eq!(bitcode::encode(&record), GOLDEN);
        for timestamp in [None, Some(0), Some(-1), Some(1_790_000_000_123)] {
            let mut changed = record.clone();
            changed.timestamp_override_ms = timestamp;
            let bytes = bitcode::encode(&changed);
            let restored: V7AbstractData = bitcode::decode(&bytes).unwrap();
            assert_eq!(restored.timestamp_override_ms, timestamp);
            let domain = restored.into_domain().unwrap();
            assert_eq!(domain.timestamp_override_ms(), timestamp);
            assert_eq!(V7AbstractData::from(domain), changed);
        }
    }
}
