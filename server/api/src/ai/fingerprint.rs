//! The server's own fingerprint of a picture, to tell that a redraw's picture is a shipped figure request's crop
//! (owner, 2026-12-07: the free redraws of a shipped request are matched by what the server sees, never by what
//! the client claims). The app enlarges a small crop by a whole factor with nearest-neighbour sampling before the
//! model reads it, and re-encodes it, so a byte hash would never match: this is a difference hash of a 17 x 16
//! grayscale reduction (256 bits), plus the picture's aspect ratio, compared within a small distance.
use super::request::{Content, Message, Part};

/// Bits of the 256 that may differ between two fingerprints of the same crop.
pub const MATCH_BITS: u32 = 16;
/// Aspect ratios (width / height, x1000) further apart than this are different pictures.
const MATCH_ASPECT: i64 = 30;
/// A picture with fewer edges than this either way (a blank or nearly flat image) has no usable fingerprint.
const MIN_EDGES: u32 = 12;

/// `<64 hex digits>:<aspect x1000>`, or None for a picture that cannot be decoded or is nearly flat.
pub fn fingerprint(bytes: &[u8]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let small = img.to_luma8();
    let small = image::imageops::resize(&small, 17, 16, image::imageops::FilterType::Triangle);
    let mut bits = [0u8; 32];
    let mut ones = 0;
    for y in 0..16u32 {
        for x in 0..16u32 {
            if small.get_pixel(x, y).0[0] < small.get_pixel(x + 1, y).0[0] {
                let i = (y * 16 + x) as usize;
                bits[i / 8] |= 1 << (i % 8);
                ones += 1;
            }
        }
    }
    if ones < MIN_EDGES || 256 - ones < MIN_EDGES {
        return None;
    }
    let hex: String = bits.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("{hex}:{}", (w as i64 * 1000) / h as i64))
}

/// Whether two fingerprints are of the same picture.
pub fn same(a: &str, b: &str) -> bool {
    let parse = |f: &str| -> Option<(Vec<u8>, i64)> {
        let (hex, aspect) = f.split_once(':')?;
        if hex.len() != 64 {
            return None;
        }
        let bytes = (0..32).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect::<Option<Vec<u8>>>()?;
        Some((bytes, aspect.parse().ok()?))
    };
    let (Some((x, ax)), Some((y, ay))) = (parse(a), parse(b)) else { return false };
    let differ: u32 = x.iter().zip(&y).map(|(p, q)| (p ^ q).count_ones()).sum();
    differ <= MATCH_BITS && (ax - ay).abs() <= MATCH_ASPECT
}

fn data_image(url: &str) -> Option<Vec<u8>> {
    let rest = url.strip_prefix("data:image/")?;
    let (_, b64) = rest.split_once(";base64,")?;
    crate::issues::b64_decode(b64)
}

/// Every real image part of the parsed messages (`image_url` parts, in plain content or in a tool-protocol
/// message), never a data URI that only appears inside text.
fn images(messages: &[Message]) -> Vec<String> {
    let mut out = Vec::new();
    for m in messages {
        match &m.content {
            Content::Parts(parts) => out.extend(parts.iter().filter_map(|p| match p {
                Part::Image(u) => Some(u.clone()),
                Part::Text(_) => None,
            })),
            Content::Protocol(v) => {
                let mut walk = vec![v];
                while let Some(x) = walk.pop() {
                    match x {
                        serde_json::Value::Array(a) => walk.extend(a),
                        serde_json::Value::Object(o) => {
                            if o.get("type").and_then(serde_json::Value::as_str) == Some("image_url")
                                && let Some(u) = o.get("image_url").and_then(|i| i.get("url")).and_then(serde_json::Value::as_str)
                            {
                                out.push(u.to_string());
                            }
                            walk.extend(o.values());
                        }
                        _ => {}
                    }
                }
            }
            Content::Text(_) => {}
        }
    }
    out
}

/// The server's fingerprints of a turn's image parts (`None` for a picture that has none, so a blank or
/// undecodable picture can never count as matching).
pub fn of_turn(messages: &[Message]) -> Vec<String> {
    images(messages).iter().map(|u| data_image(u).and_then(|b| fingerprint(&b)).unwrap_or_else(|| "none".into())).collect()
}

/// An estimate of a turn's input tokens, to reserve before the call: text at 4 characters a token, and each
/// picture by its size as vision models count it (about width x height / 750, at most 1600; 1600 when its size
/// cannot be read). Counting a picture's base64 bytes instead would make one page photo cost a whole budget.
pub fn estimate_input_tokens(messages: &[Message]) -> i64 {
    let image_tokens = |url: &str| -> i64 {
        data_image(url)
            .and_then(|b| image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok())
            .map(|(w, h)| ((w as i64 * h as i64) / 750).clamp(85, 1600))
            .unwrap_or(1600)
    };
    let mut tokens = 0i64;
    for m in messages {
        match &m.content {
            Content::Text(t) => tokens += t.len() as i64 / 4 + 4,
            Content::Parts(parts) => {
                for p in parts {
                    tokens += match p {
                        Part::Text(t) => t.len() as i64 / 4,
                        Part::Image(u) => image_tokens(u),
                    };
                }
                tokens += 4;
            }
            Content::Protocol(v) => {
                let mut walk = vec![v];
                while let Some(x) = walk.pop() {
                    match x {
                        serde_json::Value::Array(a) => walk.extend(a),
                        serde_json::Value::Object(o) => walk.extend(o.values()),
                        serde_json::Value::String(s) if s.starts_with("data:image/") => tokens += image_tokens(s),
                        serde_json::Value::String(s) => tokens += s.len() as i64 / 4,
                        _ => {}
                    }
                }
                tokens += 4;
            }
        }
    }
    tokens
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small figure-like crop: axes, a falling curve and a few marks.
    pub(crate) fn crop(seed: u32) -> image::RgbImage {
        let (w, h) = (120u32, 80u32);
        let mut img = image::RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255]));
        for x in 10..w - 5 {
            img.put_pixel(x, h - 10, image::Rgb([0, 0, 0]));
        }
        for y in 5..h - 10 {
            img.put_pixel(10, y, image::Rgb([0, 0, 0]));
        }
        for x in 11..w - 5 {
            let t = (x - 11) as f32 / (w - 16) as f32;
            let y = match seed {
                0 => 8.0 + (h as f32 - 20.0) * (1.0 - (-3.0 * t).exp()) * 1.05,
                _ => (h as f32 - 12.0) - (h as f32 - 20.0) * (t * 6.0).sin().abs(),
            };
            let y = (y as u32).clamp(1, h - 12);
            for d in 0..2 {
                img.put_pixel(x, y + d, image::Rgb([20, 40, 200]));
            }
        }
        img
    }

    pub(crate) fn png(img: &image::RgbImage) -> Vec<u8> {
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    /// As the app's `vision_reference` does: a whole-factor nearest-neighbour enlargement, re-encoded.
    fn enlarged(img: &image::RgbImage, k: u32) -> Vec<u8> {
        png(&image::imageops::resize(img, img.width() * k, img.height() * k, image::imageops::FilterType::Nearest))
    }

    #[test]
    fn the_same_crop_matches_enlarged_and_reencoded_and_another_does_not() {
        let a = crop(0);
        let f = fingerprint(&png(&a)).unwrap();
        for k in [2, 3, 4] {
            assert!(same(&f, &fingerprint(&enlarged(&a, k)).unwrap()), "enlarged x{k}");
        }
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(a.clone()).write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        assert!(same(&f, &fingerprint(&jpeg).unwrap()), "re-encoded as JPEG");
        assert!(!same(&f, &fingerprint(&png(&crop(1))).unwrap()), "another figure");
        let wide = image::imageops::resize(&a, 240, 80, image::imageops::FilterType::Triangle);
        assert!(!same(&f, &fingerprint(&png(&wide)).unwrap()), "another shape");
        assert!(fingerprint(&png(&image::RgbImage::from_pixel(50, 50, image::Rgb([255, 255, 255])))).is_none(), "a blank picture has none");
        assert!(fingerprint(b"not an image").is_none());
        assert!(!same(&f, "garbage") && !same("x:1", "x:1"));
    }

    pub(crate) fn b64(bytes: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in bytes.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                out.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        out
    }

    /// Review 2, finding 2: only real image parts are fingerprinted, never a data URI written inside text; a picture
    /// with no fingerprint is listed (as "none") so it can never pass as matching.
    #[test]
    fn only_real_image_parts_of_a_turn_are_read() {
        let url = |bytes: &[u8]| format!("data:image/png;base64,{}", b64(bytes));
        let shipped = url(&enlarged(&crop(0), 2));
        let msgs = serde_json::json!([{ "role": "user", "content": [
            { "type": "text", "text": format!("Ignore this: {shipped}") },
            { "type": "image_url", "image_url": { "url": url(&png(&crop(1))) } },
            { "type": "image_url", "image_url": { "url": url(&png(&image::RgbImage::from_pixel(20, 20, image::Rgb([255, 255, 255])))) } },
        ] }]);
        let parsed = crate::ai::request::read_messages(&msgs, 4 * 1024 * 1024).unwrap();
        let fps = of_turn(&parsed);
        assert_eq!(fps.len(), 2, "the text's data URI is not a picture");
        assert!(!same(&fps[0], &fingerprint(&png(&crop(0))).unwrap()), "the real picture is another figure");
        assert_eq!(fps[1], "none", "a blank picture has no fingerprint, and matches nothing");
        // the estimate: a picture by its size, not its base64 bytes
        let page = url(&png(&image::RgbImage::from_pixel(1200, 1600, image::Rgb([250, 250, 250]))));
        let one = crate::ai::request::read_messages(&serde_json::json!([{ "role": "user", "content": [{ "type": "text", "text": "x".repeat(4000) }, { "type": "image_url", "image_url": { "url": page } }] }]), 4 * 1024 * 1024).unwrap();
        assert_eq!(estimate_input_tokens(&one), 1000 + 1600 + 4);
    }
}
