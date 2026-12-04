//! Add the `parameters` text to a JPEG or WebP as an EXIF `UserComment`, the way A1111 does
//! (piexif): a big-endian TIFF block whose only tag is `UserComment`, holding the text as
//! `UNICODE` (UTF-16BE). Like `png_text`, nothing is decoded: the image data is copied as
//! it is, and only the metadata around it changes.

/// TIFF tag of IFD0's pointer to the Exif IFD.
const EXIF_IFD_POINTER: u16 = 0x8769;
/// Exif tag `UserComment`.
const USER_COMMENT: u16 = 0x9286;
/// TIFF field type `LONG` (u32).
const LONG: u16 = 4;
/// TIFF field type `UNDEFINED` (bytes).
const UNDEFINED: u16 = 7;
/// `UserComment`'s character code for UTF-16 text (A1111 writes this one).
const UNICODE: &[u8; 8] = b"UNICODE\0";
/// What an EXIF `APP1` segment's data starts with.
const JPEG_EXIF_HEADER: &[u8; 6] = b"Exif\0\0";
/// VP8X flag: the file has an `EXIF` chunk.
const VP8X_EXIF: u8 = 0x08;
/// VP8X flag: the image has alpha.
const VP8X_ALPHA: u8 = 0x10;

/// True when `head` (a file's first bytes) starts a JPEG.
pub(crate) fn is_jpeg(head: &[u8]) -> bool {
    head.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// True when `head` (a file's first 12 bytes or more) starts a WebP.
pub(crate) fn is_webp(head: &[u8]) -> bool {
    head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP"
}

/// The EXIF block (a TIFF structure) whose only tag is `UserComment` = `text`. `None` when the
/// text is too long for a TIFF count.
fn user_comment_tiff(text: &str) -> Option<Vec<u8>> {
    let mut comment = UNICODE.to_vec();
    comment.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
    let count = u32::try_from(comment.len()).ok()?;
    // The 8-byte header, then IFD0 and the Exif IFD (one 12-byte entry each, with its
    // 2-byte count and 4-byte next-IFD offset), then the comment.
    const IFD_LEN: u32 = 2 + 12 + 4;
    const EXIF_IFD: u32 = 8 + IFD_LEN;
    const COMMENT: u32 = EXIF_IFD + IFD_LEN;
    let mut out = Vec::with_capacity(COMMENT as usize + comment.len());
    out.extend_from_slice(b"MM\0\x2A");
    out.extend_from_slice(&8u32.to_be_bytes());
    one_entry_ifd(&mut out, EXIF_IFD_POINTER, LONG, 1, EXIF_IFD);
    one_entry_ifd(&mut out, USER_COMMENT, UNDEFINED, count, COMMENT);
    out.extend_from_slice(&comment);
    Some(out)
}

/// A big-endian IFD with one entry, and no IFD after it.
fn one_entry_ifd(out: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32) {
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&tag.to_be_bytes());
    out.extend_from_slice(&kind.to_be_bytes());
    out.extend_from_slice(&count.to_be_bytes());
    out.extend_from_slice(&value.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
}

/// `jpeg` with an EXIF `UserComment` of `text`, in an `APP1` segment right after the start
/// of the file (after a JFIF `APP0`, which has to come first). Any EXIF segment it had is
/// replaced, as A1111's piexif does. `None` when `jpeg` is not a well-formed JPEG up to its
/// image data, or the text does not fit one segment (64 KB, about 32,000 characters).
pub(crate) fn jpeg_with_comment(jpeg: &[u8], text: &str) -> Option<Vec<u8>> {
    let tiff = user_comment_tiff(text)?;
    let len = u16::try_from(2 + JPEG_EXIF_HEADER.len() + tiff.len()).ok()?;
    let (segments, scan) = jpeg_segments(jpeg)?;

    let mut out = Vec::with_capacity(jpeg.len() + tiff.len() + 16);
    out.extend_from_slice(&[0xFF, 0xD8]);
    let jfif = segments.iter().take_while(|s| s.marker == 0xE0).count();
    for segment in &segments[..jfif] {
        out.extend_from_slice(segment.raw);
    }
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(JPEG_EXIF_HEADER);
    out.extend_from_slice(&tiff);
    for segment in &segments[jfif..] {
        let is_exif = segment.marker == 0xE1 && segment.data.starts_with(JPEG_EXIF_HEADER);
        if !is_exif {
            out.extend_from_slice(segment.raw);
        }
    }
    out.extend_from_slice(scan);
    Some(out)
}

/// One marker segment of a JPEG header.
struct Segment<'a> {
    marker: u8,
    /// The segment's data, after its length.
    data: &'a [u8],
    /// The whole segment as stored: marker, length and data.
    raw: &'a [u8],
}

/// The marker segments after a JPEG's start marker, up to its first scan, and the rest of
/// the file from that scan on (copied as it is). `None` when `jpeg` does not start with a
/// start marker, a segment runs past the end, or the file ends before a scan.
fn jpeg_segments(jpeg: &[u8]) -> Option<(Vec<Segment<'_>>, &[u8])> {
    let mut at = jpeg.strip_prefix(&[0xFF, 0xD8])?;
    let mut segments = Vec::new();
    loop {
        // A marker is 0xFF (any number of them: fill bytes) and a code.
        let fill = at.iter().take_while(|&&b| b == 0xFF).count();
        if fill == 0 {
            return None;
        }
        let marker = *at.get(fill)?;
        match marker {
            // Start of scan: the image data follows, with no length to skip by.
            0xDA => return Some((segments, at)),
            // A stray 0xFF00, or the end of the image before any scan.
            0x00 | 0xD9 => return None,
            _ => {}
        }
        let start = fill - 1;
        // Markers without a length (`TEM`, restart markers).
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            at = &at[fill + 1..];
            continue;
        }
        let len = usize::from(u16::from_be_bytes(
            at.get(fill + 1..fill + 3)?.try_into().ok()?,
        ));
        if len < 2 {
            return None;
        }
        let end = fill + 1 + len;
        let raw = at.get(start..end)?;
        segments.push(Segment {
            marker,
            data: &at[fill + 3..end],
            raw,
        });
        at = &at[end..];
    }
}

/// `webp` with an EXIF `UserComment` of `text`, in an `EXIF` chunk. A simple (lossy or
/// lossless) WebP gets the extended-format `VP8X` header that metadata needs; any `EXIF`
/// chunk it had is replaced. `None` when `webp` is not a well-formed WebP.
pub(crate) fn webp_with_comment(webp: &[u8], text: &str) -> Option<Vec<u8>> {
    let tiff = user_comment_tiff(text)?;
    let chunks = webp_chunks(webp)?;
    let first = chunks.first()?;
    let vp8x = match &first.kind {
        b"VP8X" => {
            let mut data = first.data.to_vec();
            *data.first_mut()? |= VP8X_EXIF;
            data
        }
        b"VP8 " | b"VP8L" => vp8x_for(first)?,
        _ => return None,
    };
    let rest = &chunks[usize::from(&first.kind == b"VP8X")..];

    let mut body = b"WEBP".to_vec();
    push_chunk(&mut body, b"VP8X", &vp8x);
    // EXIF goes after the image data and before XMP.
    let xmp = rest
        .iter()
        .position(|c| &c.kind == b"XMP ")
        .unwrap_or(rest.len());
    for chunk in rest[..xmp].iter().filter(|c| &c.kind != b"EXIF") {
        push_raw(&mut body, chunk);
    }
    push_chunk(&mut body, b"EXIF", &tiff);
    for chunk in rest[xmp..].iter().filter(|c| &c.kind != b"EXIF") {
        push_raw(&mut body, chunk);
    }

    let size = u32::try_from(body.len()).ok()?;
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&body);
    Some(out)
}

/// One chunk of a WebP's RIFF container.
struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
    /// The whole chunk as stored: type, size, data and any padding byte.
    raw: &'a [u8],
}

/// Every chunk of `webp`; `None` when the RIFF header is wrong or a chunk runs past the end.
fn webp_chunks(webp: &[u8]) -> Option<Vec<Chunk<'_>>> {
    if !is_webp(webp) {
        return None;
    }
    let size = usize::try_from(u32::from_le_bytes(webp[4..8].try_into().ok()?)).ok()?;
    let mut at = webp.get(12..size.checked_add(8)?)?;
    let mut out = Vec::new();
    while !at.is_empty() {
        let kind: [u8; 4] = at.get(..4)?.try_into().ok()?;
        let len = usize::try_from(u32::from_le_bytes(at.get(4..8)?.try_into().ok()?)).ok()?;
        let data = at.get(8..8usize.checked_add(len)?)?;
        // Odd-sized chunks are padded to an even length (a writer may leave the last off).
        let total = (8 + len + (len & 1)).min(at.len());
        out.push(Chunk {
            kind,
            data,
            raw: &at[..total],
        });
        at = &at[total..];
    }
    Some(out)
}

/// `chunk` as stored, with the padding byte put back when a writer left it off an odd-sized
/// last chunk, so a chunk added after it still starts on an even offset.
fn push_raw(out: &mut Vec<u8>, chunk: &Chunk) {
    out.extend_from_slice(chunk.raw);
    if chunk.raw.len() % 2 == 1 {
        out.push(0);
    }
}

/// A RIFF chunk of `kind` holding `data`, padded to an even length.
fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(kind);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
}

/// The `VP8X` data for a simple WebP whose image is `image` (a `VP8 ` or `VP8L` chunk): the
/// EXIF flag, the alpha flag when a lossless image says it uses alpha, and the canvas size
/// read from the image's own header. `None` when that header is not readable.
fn vp8x_for(image: &Chunk) -> Option<Vec<u8>> {
    let d = image.data;
    let (width, height, alpha) = if &image.kind == b"VP8 " {
        // Frame tag (3 bytes), start code 9D 01 2A, then 14-bit width and height.
        if d.get(3..6)? != [0x9D, 0x01, 0x2A] {
            return None;
        }
        let width = u32::from(u16::from_le_bytes(d.get(6..8)?.try_into().ok()?) & 0x3FFF);
        let height = u32::from(u16::from_le_bytes(d.get(8..10)?.try_into().ok()?) & 0x3FFF);
        (width, height, false)
    } else {
        // Signature 0x2F, then width - 1 and height - 1 (14 bits each) and the alpha bit.
        if *d.first()? != 0x2F {
            return None;
        }
        let bits = u32::from_le_bytes(d.get(1..5)?.try_into().ok()?);
        (
            (bits & 0x3FFF) + 1,
            ((bits >> 14) & 0x3FFF) + 1,
            (bits >> 28) & 1 == 1,
        )
    };
    if width == 0 || height == 0 {
        return None;
    }
    let flags = VP8X_EXIF | if alpha { VP8X_ALPHA } else { 0 };
    let mut data = vec![flags, 0, 0, 0];
    data.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
    data.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageDecoder;
    use std::io::Cursor;

    /// The text of a `UserComment` TIFF block as `user_comment_tiff` writes it, read the way
    /// piexif's `UserComment.load` does, after checking every offset in it.
    fn read_comment(tiff: &[u8]) -> String {
        let u16_at = |at: usize| u16::from_be_bytes(tiff[at..at + 2].try_into().unwrap());
        let u32_at = |at: usize| u32::from_be_bytes(tiff[at..at + 4].try_into().unwrap());
        assert_eq!(&tiff[..4], b"MM\0\x2A");
        let ifd0 = u32_at(4) as usize;
        assert_eq!((u16_at(ifd0), u16_at(ifd0 + 2)), (1, EXIF_IFD_POINTER));
        let exif = u32_at(ifd0 + 10) as usize;
        assert_eq!((u16_at(exif), u16_at(exif + 2)), (1, USER_COMMENT));
        assert_eq!(u16_at(exif + 4), UNDEFINED);
        let (count, at) = (u32_at(exif + 6) as usize, u32_at(exif + 10) as usize);
        let comment = &tiff[at..at + count];
        assert_eq!(at + count, tiff.len());
        assert_eq!(&comment[..8], UNICODE);
        let units: Vec<u16> = comment[8..]
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }

    fn rgba() -> image::RgbaImage {
        image::RgbaImage::from_pixel(3, 2, image::Rgba([200, 10, 10, 128]))
    }

    fn tiny_jpeg() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(rgba())
            .to_rgb8()
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .unwrap();
        out.into_inner()
    }

    fn tiny_webp() -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        rgba().write_to(&mut out, image::ImageFormat::WebP).unwrap();
        out.into_inner()
    }

    fn jpeg_exif(jpeg: &[u8]) -> Vec<u8> {
        image::codecs::jpeg::JpegDecoder::new(Cursor::new(jpeg))
            .unwrap()
            .exif_metadata()
            .unwrap()
            .expect("an EXIF block")
    }

    fn webp_exif(webp: &[u8]) -> Vec<u8> {
        image::codecs::webp::WebPDecoder::new(Cursor::new(webp))
            .unwrap()
            .exif_metadata()
            .unwrap()
            .expect("an EXIF block")
    }

    /// The EXIF block a reader handed back, without the JPEG `Exif\0\0` header if it kept it.
    fn tiff_of(exif: &[u8]) -> &[u8] {
        exif.strip_prefix(JPEG_EXIF_HEADER).unwrap_or(exif)
    }

    const TEXT: &str = "a fox, café 🦊\nNegative prompt: blur\nSteps: 20, Seed: 1";

    #[test]
    fn the_comment_is_a_unicode_user_comment_in_a_big_endian_tiff() {
        let tiff = user_comment_tiff(TEXT).unwrap();
        assert_eq!(read_comment(&tiff), TEXT);
        assert_eq!(read_comment(&user_comment_tiff("").unwrap()), "");
    }

    #[test]
    fn a_jpeg_gets_the_comment_after_its_jfif_header_and_keeps_its_pixels() {
        let jpeg = tiny_jpeg();
        let out = jpeg_with_comment(&jpeg, TEXT).unwrap();
        assert_eq!(read_comment(tiff_of(&jpeg_exif(&out))), TEXT);

        let (segments, scan) = jpeg_segments(&out).unwrap();
        let first_exif = segments.iter().position(|s| s.marker == 0xE1).unwrap();
        assert!(segments[..first_exif].iter().all(|s| s.marker == 0xE0));
        let (_, old_scan) = jpeg_segments(&jpeg).unwrap();
        assert_eq!(scan, old_scan, "the image data is copied as it is");
        let before = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        let after = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(before, after);

        // Tagging again replaces the comment instead of adding a second one.
        let again = jpeg_with_comment(&out, "new").unwrap();
        let (segments, _) = jpeg_segments(&again).unwrap();
        assert_eq!(segments.iter().filter(|s| s.marker == 0xE1).count(), 1);
        assert_eq!(read_comment(tiff_of(&jpeg_exif(&again))), "new");
    }

    #[test]
    fn a_jpeg_without_jfif_gets_the_comment_first() {
        // Drop the JFIF APP0 the encoder wrote.
        let jpeg = tiny_jpeg();
        let (segments, scan) = jpeg_segments(&jpeg).unwrap();
        let mut bare = vec![0xFF, 0xD8];
        for s in segments.iter().filter(|s| s.marker != 0xE0) {
            bare.extend_from_slice(s.raw);
        }
        bare.extend_from_slice(scan);

        let out = jpeg_with_comment(&bare, TEXT).unwrap();
        let (segments, _) = jpeg_segments(&out).unwrap();
        assert_eq!(segments[0].marker, 0xE1);
        assert_eq!(read_comment(tiff_of(&jpeg_exif(&out))), TEXT);
    }

    #[test]
    fn a_broken_jpeg_or_a_huge_comment_is_refused() {
        let jpeg = tiny_jpeg();
        assert!(jpeg_with_comment(b"", TEXT).is_none());
        assert!(jpeg_with_comment(b"\xFF\xD8", TEXT).is_none());
        assert!(jpeg_with_comment(&jpeg[..20], TEXT).is_none(), "cut short");
        assert!(
            jpeg_with_comment(b"\xFF\xD8\xFF\xD9", TEXT).is_none(),
            "no scan"
        );
        assert!(jpeg_with_comment(b"\xFF\xD8\xFF\xE0\x00\x01", TEXT).is_none());
        // 40,000 UTF-16 characters are 80 KB: more than one JPEG segment holds.
        assert!(jpeg_with_comment(&jpeg, &"x".repeat(40_000)).is_none());
    }

    #[test]
    fn a_simple_webp_gets_a_vp8x_header_and_the_comment() {
        let webp = tiny_webp();
        assert_eq!(&webp_chunks(&webp).unwrap()[0].kind, b"VP8L");
        let out = webp_with_comment(&webp, TEXT).unwrap();

        let chunks = webp_chunks(&out).unwrap();
        let kinds: Vec<&[u8; 4]> = chunks.iter().map(|c| &c.kind).collect();
        assert_eq!(kinds, [b"VP8X", b"VP8L", b"EXIF"]);
        let vp8x = chunks[0].data;
        assert_eq!(vp8x[0], VP8X_EXIF | VP8X_ALPHA, "the image has alpha");
        assert_eq!(&vp8x[4..], [2, 0, 0, 1, 0, 0], "3 x 2, stored minus one");
        assert_eq!(
            u32::from_le_bytes(out[4..8].try_into().unwrap()) as usize,
            out.len() - 8
        );
        assert_eq!(read_comment(&webp_exif(&out)), TEXT);
        let before = image::load_from_memory(&webp).unwrap().to_rgba8();
        let after = image::load_from_memory(&out).unwrap().to_rgba8();
        assert_eq!(before, after);

        // An extended WebP keeps its header and has its comment replaced.
        let again = webp_with_comment(&out, "new").unwrap();
        let chunks = webp_chunks(&again).unwrap();
        assert_eq!(chunks.iter().filter(|c| &c.kind == b"EXIF").count(), 1);
        assert_eq!(chunks[0].data, vp8x);
        assert_eq!(read_comment(&webp_exif(&again)), "new");
    }

    #[test]
    fn exif_goes_before_xmp_and_odd_chunks_are_padded() {
        let mut body = b"WEBP".to_vec();
        push_chunk(&mut body, b"VP8X", &[0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        push_chunk(&mut body, b"VP8L", &[0x2F, 0, 0, 0, 0]);
        push_chunk(&mut body, b"XMP ", b"<x/>");
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
        webp.extend_from_slice(&body);

        let out = webp_with_comment(&webp, "odd").unwrap();
        let chunks = webp_chunks(&out).unwrap();
        let kinds: Vec<&[u8; 4]> = chunks.iter().map(|c| &c.kind).collect();
        assert_eq!(kinds, [b"VP8X", b"VP8L", b"EXIF", b"XMP "]);
        assert_eq!(chunks[0].data[0], 0x04 | VP8X_EXIF, "the XMP flag stays");
        assert_eq!(chunks[1].raw.len(), 8 + 5 + 1, "padded to an even length");
        assert_eq!(read_comment(chunks[2].data), "odd");
        assert_eq!(chunks[3].data, b"<x/>");
    }

    #[test]
    fn an_unpadded_last_chunk_is_padded_before_the_comment() {
        // A writer that left off the odd-sized image chunk's padding byte.
        let mut body = b"WEBP".to_vec();
        push_chunk(&mut body, b"VP8L", &[0x2F, 0, 0, 0, 0]);
        body.pop();
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
        webp.extend_from_slice(&body);

        let out = webp_with_comment(&webp, "odd").unwrap();
        let chunks = webp_chunks(&out).unwrap();
        let kinds: Vec<&[u8; 4]> = chunks.iter().map(|c| &c.kind).collect();
        assert_eq!(kinds, [b"VP8X", b"VP8L", b"EXIF"]);
        assert_eq!(chunks[1].raw.len(), 8 + 5 + 1, "the padding is put back");
        assert_eq!(read_comment(chunks[2].data), "odd");
    }

    #[test]
    fn a_lossy_webp_header_gives_its_size() {
        // Key frame tag, start code, then 640 x 480 (the top bits are scaling, not size).
        let data = [0x30, 0x01, 0x00, 0x9D, 0x01, 0x2A, 0x80, 0x42, 0xE0, 0x01];
        let chunk = Chunk {
            kind: *b"VP8 ",
            data: &data,
            raw: &data,
        };
        let vp8x = vp8x_for(&chunk).unwrap();
        assert_eq!(
            vp8x[0], VP8X_EXIF,
            "lossy images carry alpha in ALPH, not here"
        );
        assert_eq!(&vp8x[4..], [0x7F, 0x02, 0x00, 0xDF, 0x01, 0x00]);

        let bad = Chunk {
            kind: *b"VP8 ",
            data: &data[..5],
            raw: &data[..5],
        };
        assert!(vp8x_for(&bad).is_none());
    }

    #[test]
    fn anything_that_is_not_a_whole_webp_is_refused() {
        let webp = tiny_webp();
        assert!(webp_with_comment(b"", TEXT).is_none());
        assert!(webp_with_comment(b"RIFF\x04\0\0\0WAVE", TEXT).is_none());
        assert!(webp_with_comment(&webp[..webp.len() - 4], TEXT).is_none());
        let mut huge = webp.clone();
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(webp_with_comment(&huge, TEXT).is_none());
        assert!(is_webp(&webp) && !is_webp(&tiny_jpeg()));
        assert!(is_jpeg(&tiny_jpeg()) && !is_jpeg(&webp));
    }
}
