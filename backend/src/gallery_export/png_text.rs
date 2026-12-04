//! Add a text chunk to a PNG without decoding it: the image data is copied as it is, so the
//! pixels (and ComfyUI's own `prompt` / `workflow` chunks) stay exactly as saved.

/// The eight bytes every PNG file starts with.
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// True when `head` (a file's first bytes) is the PNG signature.
pub(crate) fn is_png(head: &[u8]) -> bool {
    head.starts_with(&SIGNATURE)
}

/// `png` with a text chunk `keyword` = `text` right after its header (where readers that
/// only look at the start of a file still find it), replacing any text chunk that already
/// had that keyword. `None` when `png` is not a well-formed PNG.
///
/// Text that fits Latin-1 goes in a `tEXt` chunk, the form A1111 writes; anything else
/// (emoji, CJK) goes in an uncompressed UTF-8 `iTXt` chunk, as A1111 does then too.
pub(crate) fn with_text(png: &[u8], keyword: &str, text: &str) -> Option<Vec<u8>> {
    let chunks = chunks(png)?;
    let (header, rest) = chunks.split_first()?;
    if &header.kind != b"IHDR" {
        return None;
    }
    let mut out = Vec::with_capacity(png.len() + text.len() + 64);
    out.extend_from_slice(&SIGNATURE);
    out.extend_from_slice(header.raw);
    out.extend_from_slice(&text_chunk(keyword, text));
    for chunk in rest {
        if chunk.text_keyword() != Some(keyword.as_bytes()) {
            out.extend_from_slice(chunk.raw);
        }
    }
    Some(out)
}

/// The text `png` holds under `keyword`: from a `tEXt` chunk (Latin-1) or an uncompressed
/// `iTXt` chunk (UTF-8), the two forms [`with_text`] writes. `None` when there is no such
/// chunk, it is compressed, or `png` is not a well-formed PNG.
pub(crate) fn text(png: &[u8], keyword: &str) -> Option<String> {
    let chunks = chunks(png)?;
    let chunk = chunks
        .iter()
        .find(|c| c.text_keyword() == Some(keyword.as_bytes()))?;
    let body = &chunk.data[keyword.len() + 1..];
    match &chunk.kind {
        b"tEXt" => Some(body.iter().map(|&b| char::from(b)).collect()),
        b"iTXt" => {
            // Compression flag, method, then the language tag and translated keyword.
            let (&compressed, rest) = body.split_first()?;
            if compressed != 0 {
                return None;
            }
            let mut rest = rest.get(1..)?;
            for _ in 0..2 {
                let nul = rest.iter().position(|&b| b == 0)?;
                rest = &rest[nul + 1..];
            }
            String::from_utf8(rest.to_vec()).ok()
        }
        _ => None,
    }
}

/// One chunk of a PNG file.
struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
    /// The whole chunk as stored: length, type, data and CRC.
    raw: &'a [u8],
}

impl Chunk<'_> {
    /// The keyword of a `tEXt`, `zTXt` or `iTXt` chunk (its data up to the first NUL).
    fn text_keyword(&self) -> Option<&[u8]> {
        if !matches!(&self.kind, b"tEXt" | b"zTXt" | b"iTXt") {
            return None;
        }
        let end = self.data.iter().position(|&b| b == 0)?;
        Some(&self.data[..end])
    }
}

/// Every chunk of `png` up to and including `IEND`; `None` when the signature is wrong, a
/// chunk runs past the end of the file, or there is no `IEND`.
fn chunks(png: &[u8]) -> Option<Vec<Chunk<'_>>> {
    let mut at = png.strip_prefix(&SIGNATURE)?;
    let mut out = Vec::new();
    loop {
        let len = u32::from_be_bytes(at.get(..4)?.try_into().ok()?) as usize;
        let total = len.checked_add(12)?;
        let raw = at.get(..total)?;
        let kind: [u8; 4] = raw[4..8].try_into().ok()?;
        out.push(Chunk {
            kind,
            data: &raw[8..8 + len],
            raw,
        });
        at = &at[total..];
        if &kind == b"IEND" {
            return Some(out);
        }
    }
}

/// A `tEXt` chunk when `text` fits Latin-1, else an uncompressed `iTXt` chunk.
fn text_chunk(keyword: &str, text: &str) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    let latin1: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c).ok()).collect();
    match latin1 {
        Some(bytes) => {
            data.extend_from_slice(&bytes);
            chunk(b"tEXt", &data)
        }
        None => {
            // Not compressed, compression method 0, then an empty language tag and
            // translated keyword (each NUL-terminated).
            data.extend_from_slice(&[0, 0, 0, 0]);
            data.extend_from_slice(text.as_bytes());
            chunk(b"iTXt", &data)
        }
    }
}

/// A chunk of type `kind` holding `data`, with its length and CRC.
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.finalize().to_be_bytes());
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A real 2x2 PNG, encoded by the `image` crate.
    pub(crate) fn tiny_png() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 10, 10, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Every text chunk of `png` as (type, keyword, text), checking each chunk's CRC.
    pub(crate) fn text_chunks(png: &[u8]) -> Vec<(String, String, String)> {
        chunks(png)
            .expect("well-formed PNG")
            .iter()
            .inspect(|c| {
                let mut crc = crc32fast::Hasher::new();
                crc.update(&c.kind);
                crc.update(c.data);
                let stored = &c.raw[c.raw.len() - 4..];
                assert_eq!(stored, crc.finalize().to_be_bytes(), "bad CRC");
            })
            .filter_map(|c| {
                let keyword = c.text_keyword()?;
                let body = &c.data[keyword.len() + 1..];
                let text = match &c.kind {
                    b"tEXt" => body.iter().map(|&b| char::from(b)).collect(),
                    b"iTXt" => {
                        // Flag, method, then the language tag and translated keyword.
                        let mut rest = &body[2..];
                        for _ in 0..2 {
                            let nul = rest.iter().position(|&b| b == 0).unwrap();
                            rest = &rest[nul + 1..];
                        }
                        String::from_utf8(rest.to_vec()).unwrap()
                    }
                    _ => String::new(),
                };
                Some((
                    String::from_utf8_lossy(&c.kind).into_owned(),
                    String::from_utf8_lossy(keyword).into_owned(),
                    text,
                ))
            })
            .collect()
    }

    #[test]
    fn adds_a_text_chunk_right_after_the_header_and_keeps_the_image() {
        let png = tiny_png();
        let out = with_text(&png, "parameters", "a fox\nSteps: 20, Seed: 1").unwrap();

        let all = chunks(&out).unwrap();
        assert_eq!(&all[0].kind, b"IHDR");
        assert_eq!(&all[1].kind, b"tEXt");
        assert_eq!(
            text_chunks(&out),
            vec![(
                "tEXt".into(),
                "parameters".into(),
                "a fox\nSteps: 20, Seed: 1".into()
            )]
        );
        let before = image::load_from_memory(&png).unwrap().to_rgba8();
        let after = image::load_from_memory(&out).unwrap().to_rgba8();
        assert_eq!(before, after, "the pixels are untouched");
    }

    #[test]
    fn text_outside_latin1_goes_in_an_itxt_chunk() {
        let out = with_text(&tiny_png(), "parameters", "café 🦊 狐").unwrap();
        assert_eq!(
            text_chunks(&out),
            vec![("iTXt".into(), "parameters".into(), "café 🦊 狐".into())]
        );
        // Latin-1 accents alone still fit tEXt.
        let out = with_text(&tiny_png(), "parameters", "café").unwrap();
        assert_eq!(text_chunks(&out)[0].0, "tEXt");
        assert!(image::load_from_memory(&out).is_ok());
    }

    #[test]
    fn replaces_an_old_chunk_with_the_keyword_and_keeps_other_text() {
        let png = with_text(&tiny_png(), "prompt", "{\"comfy\": 1}").unwrap();
        let png = with_text(&png, "parameters", "old").unwrap();
        let out = with_text(&png, "parameters", "new").unwrap();
        let texts = text_chunks(&out);
        assert_eq!(texts.len(), 2);
        assert!(texts.contains(&("tEXt".into(), "parameters".into(), "new".into())));
        assert!(texts.contains(&("tEXt".into(), "prompt".into(), "{\"comfy\": 1}".into())));
    }

    #[test]
    fn reads_back_the_text_it_wrote_in_either_form() {
        let png = with_text(&tiny_png(), "prompt", "{\"comfy\": 1}").unwrap();
        let latin = with_text(&png, "record", "café").unwrap();
        assert_eq!(text(&latin, "record").as_deref(), Some("café"));
        assert_eq!(text(&latin, "prompt").as_deref(), Some("{\"comfy\": 1}"));
        let wide = with_text(&png, "record", "🦊 狐").unwrap();
        assert_eq!(text(&wide, "record").as_deref(), Some("🦊 狐"));

        assert_eq!(text(&tiny_png(), "record"), None, "no such chunk");
        assert_eq!(text(&latin[..latin.len() - 6], "record"), None, "cut short");
        assert_eq!(text(b"\xFF\xD8\xFF not a png", "record"), None);
        // A compressed iTXt chunk is not read (nothing here writes one).
        let mut data = b"record\0\x01\x00\0\0".to_vec();
        data.extend_from_slice(b"zlib bytes");
        let compressed = [
            &SIGNATURE[..],
            chunks(&tiny_png()).unwrap()[0].raw,
            &chunk(b"iTXt", &data),
            chunks(&tiny_png()).unwrap().last().unwrap().raw,
        ]
        .concat();
        assert_eq!(text(&compressed, "record"), None);
    }

    #[test]
    fn anything_that_is_not_a_whole_png_is_refused() {
        let png = tiny_png();
        assert!(with_text(b"", "parameters", "x").is_none());
        assert!(with_text(b"\xFF\xD8\xFF\xE0 jpeg", "parameters", "x").is_none());
        assert!(with_text(&png[..png.len() - 6], "parameters", "x").is_none());
        // A huge length field must not overflow or read past the end.
        let mut bad = SIGNATURE.to_vec();
        bad.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
        bad.extend_from_slice(b"IHDR");
        assert!(with_text(&bad, "parameters", "x").is_none());
    }
}
