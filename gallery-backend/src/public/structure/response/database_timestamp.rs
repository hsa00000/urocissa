use serde::{Deserialize, Serialize};

use crate::{
    public::structure::abstract_data::AbstractData, router::claims::claims_hash::ClaimsHash,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBaseTimestampReturn {
    pub abstract_data: AbstractData,
    pub timestamp: i64,
    pub token: String,
}

impl DataBaseTimestampReturn {
    pub fn new(
        abstract_data: AbstractData,
        priority_list: &[&str],
        token_timestamp: i64,
        allow_original: bool,
    ) -> crate::router::AppResult<Self> {
        let timestamp = abstract_data.compute_timestamp(priority_list);
        let hash = match &abstract_data {
            AbstractData::Image(img) => Some(img.object.id),
            AbstractData::Video(vid) => Some(vid.object.id),
            AbstractData::Album(alb) => alb.metadata.cover,
        };
        let token = hash
            .map(|id| ClaimsHash::new(id, token_timestamp, allow_original).encode())
            .transpose()?
            .unwrap_or_default();
        Ok(Self {
            abstract_data,
            timestamp,
            token,
        })
    }
}
