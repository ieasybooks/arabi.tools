//! Shared multipart transport. Each tool owns the file and validates its contents.

use crate::tools::MAX_UPLOAD_BYTES;
use tokio::{fs::File, io::AsyncWriteExt};
use topcoat::{
    Result,
    router::{BodyLimit, content::multipart::Field},
};

/// Room for the form fields and boundaries around an uploaded file.
const FORM_OVERHEAD: usize = 64 * 1024;
pub(super) const TEXT_LIMIT: BodyLimit = BodyLimit::max(FORM_OVERHEAD);

pub(super) fn limit() -> BodyLimit {
    let bytes = usize::try_from(MAX_UPLOAD_BYTES).expect("the upload limit fits in 32 bits");
    BodyLimit::max(bytes + FORM_OVERHEAD)
}

/// Stream the field to the caller's temporary file. False means the file was too large.
pub(super) async fn save(field: &mut Field<'_>, mut file: File) -> Result<bool> {
    let mut size = 0;
    while let Some(chunk) = field.chunk().await? {
        size += chunk.len() as u64;
        if size > MAX_UPLOAD_BYTES {
            return Ok(false);
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(true)
}

/// Model identifiers are short. Never collect an arbitrary multipart field.
pub(super) async fn model(field: &mut Field<'_>) -> Result<Option<String>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await? {
        if bytes.len() + chunk.len() > 32 {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(String::from_utf8(bytes).unwrap_or_default()))
}
