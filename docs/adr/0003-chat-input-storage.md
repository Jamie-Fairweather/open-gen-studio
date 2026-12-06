# Chat copies its inputs into the thread's folder

A chat thread keeps reading the pictures you gave it, and the masks its tools made, for as long as the thread exists. "Keep untouched areas" finds a dropped-in original by its path, and inpaint reads a Select by name mask in a later Job. Today those files are uploads (`{library}/prompt-tools/upload_*`), and uploads are short-lived on purpose: they can be personal photos. They are deleted when the screen lets go of them (`discard_upload`, which Select by name's handler calls on any mask it didn't start) and at every launch (`prompt_tools::sweep_uploads`, which keeps only what a queued Job or the saved Studio session names).

**Decision:** chat copies each picture you drop, paste or pick, and each mask it uses, into `{library}/chat/<thread>/inputs/` (`chat::store::import_input`). The thread lists the copy (`chat_message_assets.path`, stored relative to the library) and its Jobs read the copy. The input check that decides what a generate or Select by name may read (`generate::allowed_input`, behind `input_image_file` and `is_input_image`) accepts files directly in a thread's `inputs/` folder, next to gallery images and uploads. Nothing else under `chat/` passes (a raw edit, a change mask, a file in a deeper folder, a folder that isn't a thread id).

Why this one:

- The sweep never has to know about chat. It only ever lists `prompt-tools/upload_*`, so it can't delete a chat input by mistake, and a chat thread outlives any number of restarts.
- Deleting a thread deletes its folder, and with it every copy: the personal-photo rule ("don't keep it longer than needed") now follows the thread instead of the screen.
- The folder is in the library (`MIGRATE_NAMES`), so moving the library moves it, and "Remove all app data" removes it. It is outside `gallery/`, so the gallery rescan never lists these files as pictures.

**Rejected:** keep inputs as uploads and add every path a chat references to the keep list in `prompt_tools::leftover_files`. It saves one copy per input, but the sweep, `discard_upload` and the Select by name handler would all have to read the chat tables before deleting anything, and one missed caller deletes a file a thread still needs. The upload would also live as long as any thread names it, while looking like a temporary file.
