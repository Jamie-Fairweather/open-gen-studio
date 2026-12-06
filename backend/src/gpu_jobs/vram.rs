//! What is on the graphics card: the chat model, an image model, or unknown.
//!
//! One model kind is on the card at a time, swapped only when needed (Chat mode spec 8). A
//! chat model and an image model won't share a 16 GB card, but the chat model stays loaded
//! between back-to-back chat calls (the gate measured the second call at 0.5 s instead of
//! 0.8 s, with no reload). So before a job loads a model it asks [`make_room`]:
//!
//! - Chat after Chat keeps the card as it is.
//! - Any switch between kinds frees it first (`POST /free`).
//! - Unknown always frees first.
//!
//! The record goes back to unknown on every `/free` ([`crate::generate::free_vram`] says so
//! itself, so the uninstall unload and Prompt Tools' own free before and after count too),
//! and whenever a new ComfyUI process starts (`comfy::process`).
//!
//! The record is what the last job left behind; it can only be wrong towards "free again",
//! never towards keeping the wrong model. It is set as soon as the card is cleared for a
//! job, so a job that fails after loading still counts, and anything else that frees the
//! card resets it.

use std::sync::Mutex;

/// The status line while a job frees the card or loads its model.
pub(crate) const LOADING_MODELS: &str = "Loading models…";

/// The kind of model a job loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelKind {
    /// The chat model (a Qwen3.5 text model) a chat reply runs on.
    Chat,
    /// An image model: generate, upscale, Select by name or Remove background.
    Image,
}

/// What the card holds, as far as the app knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Loaded {
    /// Nothing is known: after a `/free`, a ComfyUI start or restart, or a Prompt Tools run.
    Unknown,
    /// The chat model, from the last chat reply.
    Chat,
    /// An image model, from the last image job.
    Image,
}

impl From<ModelKind> for Loaded {
    fn from(kind: ModelKind) -> Self {
        match kind {
            ModelKind::Chat => Self::Chat,
            ModelKind::Image => Self::Image,
        }
    }
}

/// True when the card must be freed before a job loads a `next` model while it holds
/// `loaded`: always, unless that same kind is known to be loaded already.
pub(crate) fn needs_free(loaded: Loaded, next: ModelKind) -> bool {
    loaded != Loaded::from(next)
}

/// The record of what is loaded. The app keeps one ([`global`]); tests make their own.
#[derive(Debug)]
pub(crate) struct VramRecord(Mutex<Loaded>);

impl VramRecord {
    /// A record that knows nothing yet.
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(Loaded::Unknown))
    }

    /// What the card holds, as far as the record knows.
    pub(crate) fn loaded(&self) -> Loaded {
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn set(&self, loaded: Loaded) {
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = loaded;
    }

    /// Forget what is loaded: the next job frees the card first.
    pub(crate) fn forget(&self) {
        self.set(Loaded::Unknown);
    }

    /// Get the card ready for a job that loads a `next` model: call `free` when
    /// [`needs_free`] says so, then record `next` as loaded. When the free fails the record
    /// stays unknown, so the next job tries again. Returns true when `next` was already
    /// loaded (nothing was freed).
    ///
    /// The lock is not held while `free` runs: freeing resets the record itself
    /// ([`crate::generate::free_vram`]).
    pub(crate) fn make_room(
        &self,
        next: ModelKind,
        free: impl FnOnce() -> Result<(), String>,
    ) -> bool {
        if !needs_free(self.loaded(), next) {
            return true;
        }
        if let Err(e) = free() {
            log::warn!("could not free graphics memory before loading the {next:?} model: {e}");
            self.forget();
            return false;
        }
        self.set(next.into());
        false
    }
}

/// The app's record of what is on the card.
static RECORD: VramRecord = VramRecord::new();

/// The app's record of what is on the card.
pub(crate) fn global() -> &'static VramRecord {
    &RECORD
}

/// Forget what is on the card: something freed it, or a new ComfyUI started.
pub(crate) fn forget() {
    RECORD.forget();
}

/// Before a job loads a `next` model on the ComfyUI on `port`: free the card when the record
/// says another kind (or unknown) is there ([`VramRecord::make_room`]). Returns true when
/// `next` was already loaded.
pub(crate) fn make_room(port: u16, next: ModelKind) -> bool {
    RECORD.make_room(next, || crate::generate::free_vram(port))
}

/// Serializes the tests that use the app's one record ([`global`]).
#[cfg(test)]
pub(crate) static GLOBAL_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_chat_after_chat_keeps_the_card() {
        use Loaded::Unknown;
        use ModelKind::{Chat, Image};
        assert!(!needs_free(Loaded::Chat, Chat));
        assert!(needs_free(Loaded::Chat, Image));
        assert!(needs_free(Loaded::Image, Chat));
        assert!(needs_free(Unknown, Chat));
        assert!(needs_free(Unknown, Image));
        // Image after image never freed and still doesn't.
        assert!(!needs_free(Loaded::Image, Image));
    }

    #[test]
    fn make_room_frees_only_on_a_switch_and_records_the_new_kind() {
        let record = VramRecord::new();
        let frees = Cell::new(0);
        let free = || {
            frees.set(frees.get() + 1);
            Ok(())
        };

        assert!(!record.make_room(ModelKind::Chat, free), "unknown frees");
        assert_eq!((record.loaded(), frees.get()), (Loaded::Chat, 1));
        assert!(record.make_room(ModelKind::Chat, free), "chat after chat");
        assert_eq!(frees.get(), 1, "back-to-back chat calls skip /free");
        assert!(!record.make_room(ModelKind::Image, free));
        assert_eq!((record.loaded(), frees.get()), (Loaded::Image, 2));
        assert!(record.make_room(ModelKind::Image, free));
        assert!(!record.make_room(ModelKind::Chat, free));
        assert_eq!((record.loaded(), frees.get()), (Loaded::Chat, 3));
    }

    #[test]
    fn a_failed_free_leaves_the_record_unknown() {
        let record = VramRecord::new();
        record.make_room(ModelKind::Image, || Ok(()));
        assert!(!record.make_room(ModelKind::Chat, || Err("HTTP 500".into())));
        assert_eq!(record.loaded(), Loaded::Unknown);
        // So the next chat call frees again.
        let freed = Cell::new(false);
        record.make_room(ModelKind::Chat, || {
            freed.set(true);
            Ok(())
        });
        assert!(freed.get());
    }

    #[test]
    fn any_other_free_resets_the_record() {
        let _serial = GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // (Other tests may start a fake ComfyUI meanwhile, which only resets it too.)
        global().make_room(ModelKind::Chat, || Ok(()));
        // An uninstall unload, or Prompt Tools freeing around its run. Port 1 has no ComfyUI:
        // even a free that fails leaves the card unknown.
        let _ = crate::generate::free_vram(1);
        assert_eq!(global().loaded(), Loaded::Unknown);
    }
}
