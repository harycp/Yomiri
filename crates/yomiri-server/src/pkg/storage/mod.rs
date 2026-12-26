//! Media & object storage infrastructure clients (Cloudinary for covers, Backblaze B2 for book binaries).

pub mod b2;
pub mod cloudinary;

pub use b2::{B2Presigner, ObjectStoragePort};
pub use cloudinary::{CloudinaryClient, CoverStoragePort};
