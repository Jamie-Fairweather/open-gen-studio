//! Raw binary command bodies.
//!
//! An image sent as a command argument crosses IPC as a JSON array of numbers, about four
//! times its size (a 10 MB photo becomes ~40 MB of JSON). Commands that take image bytes read
//! them as the raw request body instead: the webview calls
//! `invoke(command, uint8Array, { headers })` (`frontend/lib/host/raw-image.ts`), and any
//! other value rides in a header.
//!
//! The generated binding of such a command takes no arguments, since the body is not a
//! named argument; call it through its `lib/host` wrapper, never `commands.*`.

use specta::datatype::DataType;
use specta::function::FunctionArg;
use specta::Types;
use tauri::ipc::{CommandArg, CommandItem, InvokeBody, InvokeError};
use tauri::Runtime;

/// Header naming the pack a thumbnail is for (`PACK_ID_HEADER` in `raw-image.ts`).
pub(crate) const PACK_ID_HEADER: &str = "ogs-pack-id";

/// The raw bytes of a command's request body, plus its headers.
pub(crate) struct RawBody {
    bytes: Vec<u8>,
    headers: tauri::http::HeaderMap,
}

impl RawBody {
    /// The body, checked against [`crate::image_bytes::MAX_IMAGE_BYTES`].
    ///
    /// # Errors
    /// When the body is over the cap.
    pub(crate) fn into_image_bytes(self) -> Result<Vec<u8>, String> {
        crate::image_bytes::check_size(self.bytes.len())?;
        Ok(self.bytes)
    }

    /// Header `name`, percent-decoded (the webview encodes it with `encodeURIComponent`, as
    /// a header can't carry every character a pack id may hold).
    ///
    /// # Errors
    /// When the header is missing or not valid percent-encoded UTF-8.
    pub(crate) fn header(&self, name: &str) -> Result<String, String> {
        let raw = self
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| format!("missing request header {name}"))?;
        percent_decode(raw).ok_or_else(|| format!("bad request header {name}"))
    }
}

/// Decode `%XX` escapes in `raw`; `None` when an escape is broken or the result isn't UTF-8.
fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = raw.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

impl<'de, R: Runtime> CommandArg<'de, R> for RawBody {
    fn from_command(command: CommandItem<'de, R>) -> Result<Self, InvokeError> {
        match command.message.payload() {
            InvokeBody::Raw(bytes) => Ok(Self {
                bytes: bytes.clone(),
                headers: command.message.headers().clone(),
            }),
            InvokeBody::Json(_) => Err(InvokeError::from(format!(
                "{} takes raw bytes as its request body",
                command.name
            ))),
        }
    }
}

/// Not a named argument, so it is left out of the generated TypeScript signature.
impl FunctionArg for RawBody {
    fn to_datatype(_: &mut Types) -> Option<DataType> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_percent_decoded() {
        assert_eq!(percent_decode("my-pack").as_deref(), Some("my-pack"));
        assert_eq!(
            percent_decode("caf%C3%A9%20pack").as_deref(),
            Some("café pack")
        );
        assert_eq!(percent_decode("%2"), None);
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("%FF"), None);
    }
}
