//! What kind of media a Blueprint makes and a gallery row holds.

use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;

/// The kind of media a Blueprint makes, a gallery row holds and a studio tab shows. A
/// manifest's `category`, a gallery record's `category` and `gallery_items.category` all
/// hold [`MediaCategory::as_str`]. Only `Image` can be generated so far: the recipe
/// compiler builds image graphs (`recipe::check_makes_images`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum MediaCategory {
    /// Still images.
    #[default]
    Image,
    /// Video clips.
    Video,
    /// Audio clips.
    Audio,
}

impl MediaCategory {
    /// Value stored in manifests, gallery records and `gallery_items.category`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }

    /// Display name, for messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Video => "Video",
            Self::Audio => "Audio",
        }
    }

    /// Parse a stored or hand-written value, ignoring case and surrounding spaces. Anything
    /// else reads as `Image`, the same fallback as the `gallery_items.category` column: every
    /// Blueprint the app can run makes images.
    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        if s.eq_ignore_ascii_case("video") {
            Self::Video
        } else if s.eq_ignore_ascii_case("audio") {
            Self::Audio
        } else {
            Self::Image
        }
    }

    /// Serde `deserialize_with` for values written outside the app (manifests on disk): a
    /// string read with [`MediaCategory::parse`], and anything else (a number, `null`) as
    /// `Image`, so a hand-edited value never stops a pack from loading. Pair it with
    /// `#[serde(default)]` so a missing field reads as `Image` too.
    pub(crate) fn deserialize_lenient<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        Ok(value.as_str().map(Self::parse).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::MediaCategory;
    use serde::Deserialize;

    #[test]
    fn parse_ignores_case_and_reads_anything_else_as_image() {
        assert_eq!(MediaCategory::parse("video"), MediaCategory::Video);
        assert_eq!(MediaCategory::parse(" Audio "), MediaCategory::Audio);
        assert_eq!(MediaCategory::parse("IMAGE"), MediaCategory::Image);
        assert_eq!(MediaCategory::parse("photo"), MediaCategory::Image);
        assert_eq!(MediaCategory::parse(""), MediaCategory::Image);
        for kind in [
            MediaCategory::Image,
            MediaCategory::Video,
            MediaCategory::Audio,
        ] {
            assert_eq!(MediaCategory::parse(kind.as_str()), kind);
            let json = serde_json::to_value(kind).unwrap();
            assert_eq!(json, kind.as_str(), "IPC and storage spell it the same");
        }
    }

    #[test]
    fn lenient_fields_never_fail_to_load() {
        #[derive(Deserialize)]
        struct Manifest {
            #[serde(default, deserialize_with = "MediaCategory::deserialize_lenient")]
            category: MediaCategory,
        }
        let read = |json: &str| serde_json::from_str::<Manifest>(json).unwrap().category;
        assert_eq!(read(r#"{"category":"Video"}"#), MediaCategory::Video);
        assert_eq!(read(r#"{"category":"audio"}"#), MediaCategory::Audio);
        assert_eq!(read(r#"{"category":"photo"}"#), MediaCategory::Image);
        assert_eq!(read(r#"{"category":7}"#), MediaCategory::Image);
        assert_eq!(read(r#"{"category":null}"#), MediaCategory::Image);
        assert_eq!(read("{}"), MediaCategory::Image);
    }
}
