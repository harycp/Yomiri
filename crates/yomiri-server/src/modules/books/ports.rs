//! External book metadata catalog port (`OpenLibrary` + `Google Books`).

use std::future::Future;

use crate::{
    domain::books::{MetadataCandidateDto, MetadataLookupInput},
    pkg::error::AppResult,
};

pub trait MetadataCatalogPort: Send + Sync + Clone + 'static {
    fn search_candidates(
        &self,
        query: &MetadataLookupInput,
    ) -> impl Future<Output = AppResult<Vec<MetadataCandidateDto>>> + Send;
}
