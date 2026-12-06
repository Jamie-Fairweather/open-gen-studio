//! Picture handles: the short names (`img_1`, `img_2`, …) the model uses for the pictures
//! in a thread. The model never sees a file path; the host maps each handle back to a
//! Gallery item or a stored chat file, and knows which tools each one works with.

use std::path::PathBuf;

/// Where a picture behind a handle lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PictureRef {
    /// A Gallery item, by its id.
    Gallery(String),
    /// A picture the user dropped or pasted into the chat, with no Gallery row, by its path.
    ChatAsset(PathBuf),
    /// A picture with nothing left to show (its Gallery picture or its file was deleted), by
    /// what it was: `gallery:<id>`, `file:<path>`, or its place on a message when nothing
    /// else says. It keeps its handle, so the handles after it never move and an older
    /// `<tool_response>` still names the right pictures. No tool takes it.
    Deleted(String),
}

/// A tool that takes a picture handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PictureTool {
    /// `edit_image`: changes a picture as told.
    EditImage,
    /// `inpaint`: repaints one named area.
    Inpaint,
    /// `remove_background`: cuts out the main subject.
    RemoveBackground,
    /// `upscale`: makes a picture bigger.
    Upscale,
}

impl PictureTool {
    /// Every tool that takes a picture.
    pub(crate) const ALL: [Self; 4] = [
        Self::EditImage,
        Self::Inpaint,
        Self::RemoveBackground,
        Self::Upscale,
    ];

    /// The tool's name, as the model calls it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::EditImage => "edit_image",
            Self::Inpaint => "inpaint",
            Self::RemoveBackground => "remove_background",
            Self::Upscale => "upscale",
        }
    }
}

impl PictureRef {
    /// The tools that work on this picture. Remove background and upscale run on Gallery
    /// items only (their Jobs load the source by Gallery id), so a dropped-in picture works
    /// with edit_image and inpaint alone. A deleted picture works with none.
    pub(crate) fn tools(&self) -> Vec<PictureTool> {
        match self {
            Self::Gallery(_) => PictureTool::ALL.to_vec(),
            Self::ChatAsset(_) => vec![PictureTool::EditImage, PictureTool::Inpaint],
            Self::Deleted(_) => Vec::new(),
        }
    }

    /// True for a picture with nothing left to show.
    pub(crate) fn is_deleted(&self) -> bool {
        matches!(self, Self::Deleted(_))
    }
}

/// One handle and the picture behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PictureHandle {
    /// What the model calls it: `img_1`, `img_2`, …
    pub(crate) handle: String,
    /// The picture.
    pub(crate) picture: PictureRef,
    /// The tools that accept it.
    pub(crate) tools: Vec<PictureTool>,
}

/// The handles of one conversation's pictures, numbered in the order they were added, and
/// which one is "the latest picture".
#[derive(Debug, Clone, Default)]
pub(crate) struct HandleTable {
    /// Every handle, oldest first; `img_N` is entry `N - 1`.
    entries: Vec<PictureHandle>,
    /// The index of the latest picture in `entries`.
    latest: Option<usize>,
}

impl HandleTable {
    /// An empty table.
    #[cfg_attr(not(test), expect(dead_code, reason = "the app starts from `Default`"))]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// The handle for `picture`, adding it as the next `img_N` when it has none yet. The
    /// picture becomes the latest one either way, unless it was deleted: a deleted picture
    /// only keeps its place in the numbering.
    pub(crate) fn add(&mut self, picture: PictureRef) -> &str {
        let index = match self.entries.iter().position(|e| e.picture == picture) {
            Some(index) => index,
            None => {
                self.entries.push(PictureHandle {
                    handle: format!("img_{}", self.entries.len() + 1),
                    tools: picture.tools(),
                    picture,
                });
                self.entries.len() - 1
            }
        };
        if !self.entries[index].picture.is_deleted() {
            self.latest = Some(index);
        }
        &self.entries[index].handle
    }

    /// The picture behind `handle`, if there is one.
    pub(crate) fn get(&self, handle: &str) -> Option<&PictureHandle> {
        self.entries.iter().find(|e| e.handle == handle.trim())
    }

    /// The handle of the latest picture, if there is one.
    pub(crate) fn latest(&self) -> Option<&str> {
        self.latest.map(|index| self.entries[index].handle.as_str())
    }

    /// Make `handle` the latest picture. False when there is no such handle.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "a picture listed again becomes the latest through `add`"
        )
    )]
    pub(crate) fn set_latest(&mut self, handle: &str) -> bool {
        match self.entries.iter().position(|e| e.handle == handle.trim()) {
            Some(index) => {
                self.latest = Some(index);
                true
            }
            None => false,
        }
    }

    /// True when `tool` works on the picture behind `handle`; false for an unknown handle.
    pub(crate) fn accepts(&self, handle: &str, tool: PictureTool) -> bool {
        self.get(handle).is_some_and(|e| e.tools.contains(&tool))
    }

    /// Every handle, oldest first.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &PictureHandle> {
        self.entries.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gallery(id: &str) -> PictureRef {
        PictureRef::Gallery(id.into())
    }

    fn upload(path: &str) -> PictureRef {
        PictureRef::ChatAsset(PathBuf::from(path))
    }

    #[test]
    fn handles_are_numbered_in_order_and_the_last_added_is_the_latest() {
        let mut table = HandleTable::new();
        assert_eq!(table.latest(), None);
        assert_eq!(table.add(upload("C:/chat/a.png")), "img_1");
        assert_eq!(table.add(gallery("g-2")), "img_2");
        assert_eq!(table.latest(), Some("img_2"));
        assert_eq!(table.get("img_1").unwrap().picture, upload("C:/chat/a.png"));
        assert_eq!(table.get(" img_2 ").unwrap().picture, gallery("g-2"));
        assert!(table.get("img_3").is_none());
        let handles: Vec<&str> = table.iter().map(|e| e.handle.as_str()).collect();
        assert_eq!(handles, ["img_1", "img_2"]);
    }

    #[test]
    fn the_same_picture_keeps_its_handle_and_becomes_the_latest() {
        let mut table = HandleTable::new();
        table.add(gallery("g-1"));
        table.add(gallery("g-2"));
        assert_eq!(table.add(gallery("g-1")), "img_1");
        assert_eq!(table.latest(), Some("img_1"));
        assert_eq!(table.iter().count(), 2);
    }

    #[test]
    fn the_latest_picture_can_be_chosen() {
        let mut table = HandleTable::new();
        table.add(gallery("g-1"));
        table.add(gallery("g-2"));
        assert!(table.set_latest("img_1"));
        assert_eq!(table.latest(), Some("img_1"));
        assert!(!table.set_latest("img_9"));
        assert_eq!(table.latest(), Some("img_1"));
    }

    #[test]
    fn an_uploaded_picture_works_with_edit_and_inpaint_only() {
        let mut table = HandleTable::new();
        table.add(upload("C:/chat/a.png"));
        table.add(gallery("g-2"));
        for tool in PictureTool::ALL {
            assert!(table.accepts("img_2", tool), "{}", tool.name());
        }
        assert!(table.accepts("img_1", PictureTool::EditImage));
        assert!(table.accepts("img_1", PictureTool::Inpaint));
        assert!(!table.accepts("img_1", PictureTool::RemoveBackground));
        assert!(!table.accepts("img_1", PictureTool::Upscale));
        assert!(!table.accepts("img_7", PictureTool::EditImage));
    }

    #[test]
    fn a_deleted_picture_keeps_its_place_but_is_never_the_latest_or_usable() {
        let mut table = HandleTable::new();
        table.add(gallery("g-1"));
        let gone = PictureRef::Deleted("gallery:g-2".into());
        assert_eq!(table.add(gone.clone()), "img_2");
        assert_eq!(
            table.latest(),
            Some("img_1"),
            "a deleted picture isn't the latest"
        );
        assert_eq!(
            table.add(gallery("g-3")),
            "img_3",
            "the next one keeps its number"
        );
        // Seen again, it keeps its handle.
        assert_eq!(table.add(gone), "img_2");
        assert_eq!(table.latest(), Some("img_3"));
        for tool in PictureTool::ALL {
            assert!(!table.accepts("img_2", tool), "{}", tool.name());
        }
    }

    #[test]
    fn tool_names_are_the_ones_the_model_calls() {
        let names: Vec<&str> = PictureTool::ALL.iter().map(|t| t.name()).collect();
        assert_eq!(
            names,
            ["edit_image", "inpaint", "remove_background", "upscale"]
        );
    }
}
