//! Media & object storage infrastructure clients (Cloudinary for covers, Cloudflare R2 for book binaries).

pub mod cloudinary;
pub mod r2;

pub use cloudinary::{CloudinaryClient, CoverStoragePort};
pub use r2::{ObjectStoragePort, R2Presigner};
