//! Local-only persistence. JSON documents in the store dir; images under media/ keyed by sha256.
use std::path::PathBuf;
use web_time::{SystemTime, UNIX_EPOCH};
use serde::{de::DeserializeOwned, Serialize};
use crate::model::{Exam, Id, Question, QuestionBank};

fn data_base() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn store_dir_from_env() -> PathBuf {
    if let Ok(dir) = crate::env_var("VERSHION_STORE_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(dir) = portable_dir() {
        return dir;
    }
    data_base().join("vershion")
}

/// A `portable` file beside the app keeps its data in a sibling `verSHion-data` directory.
fn portable_dir() -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        #[cfg(target_os = "macos")]
        let dir = {
            let bundle = dir.parent().and_then(std::path::Path::parent);
            match bundle.filter(|bundle| {
                bundle.extension().is_some_and(|extension| extension == "app")
                    && dir == bundle.join("Contents/MacOS")
            }) {
                Some(bundle) => bundle.parent()?,
                None => dir,
            }
        };
        if dir.join("portable").is_file() {
            return Some(dir.join("verSHion-data"));
        }
    }
    None
}

/// Legacy path helper. New code goes through the backend (`save_json`, `read_media`, …) so the
/// native filesystem and the browser IndexedDB store stay interchangeable.
pub fn store_dir() -> PathBuf {
    store_dir_from_env()
}

#[cfg(target_arch = "wasm32")]
pub mod web;

/// The storage seam. Native uses [`FsBackend`]; the web build installs an IndexedDB backend
/// before constructing the app.
pub trait Backend {
    fn read_doc(&self, name: &str) -> Option<Vec<u8>>;
    fn write_doc(&self, name: &str, bytes: &[u8]) -> Result<(), String>;
    fn exists(&self, rel: &str) -> bool;
    fn read(&self, rel: &str) -> Option<Vec<u8>>;
    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String>;
    fn list(&self, sub: &str) -> Vec<String>;
    fn label(&self) -> String;
}

#[cfg(not(target_arch = "wasm32"))]
static BACKEND: std::sync::OnceLock<Box<dyn Backend + Send + Sync>> = std::sync::OnceLock::new();

#[cfg(not(target_arch = "wasm32"))]
pub fn init(backend: Box<dyn Backend + Send + Sync>) {
    let _ = BACKEND.set(backend);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn with_backend<R>(f: impl FnOnce(&dyn Backend) -> R) -> R {
    let backend = BACKEND.get_or_init(default_backend);
    f(backend.as_ref())
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn default_backend() -> Box<dyn Backend + Send + Sync> {
    Box::new(FsBackend::from_env())
}

/// Tests that save (a written question, a library) never reach the teacher's real store: unless a
/// test installs its own backend first, they write to a scratch folder for this test run.
#[cfg(all(not(target_arch = "wasm32"), test))]
fn default_backend() -> Box<dyn Backend + Send + Sync> {
    Box::new(FsBackend::new(std::env::temp_dir().join(format!("dad-test-store-{}", std::process::id()))))
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static BACKEND: std::cell::RefCell<Option<Box<dyn Backend>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_arch = "wasm32")]
pub fn init(backend: Box<dyn Backend>) {
    BACKEND.with(|slot| *slot.borrow_mut() = Some(backend));
}

#[cfg(target_arch = "wasm32")]
pub fn with_backend<R>(f: impl FnOnce(&dyn Backend) -> R) -> R {
    BACKEND.with(|slot| {
        let slot = slot.borrow();
        let backend = slot.as_ref().expect("store backend: call store::init before use");
        f(backend.as_ref())
    })
}

/// Filesystem backend: JSON documents, media and backups under one root.
#[cfg(not(target_arch = "wasm32"))]
pub struct FsBackend {
    pub root: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl FsBackend {
    pub fn from_env() -> FsBackend {
        FsBackend { root: store_dir_from_env() }
    }

    pub fn new(root: impl Into<PathBuf>) -> FsBackend {
        FsBackend { root: root.into() }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Backend for FsBackend {
    fn read_doc(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(name)).ok()
    }

    fn write_doc(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let path = self.root.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let tmp = self.root.join(format!("{name}.tmp"));
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    fn exists(&self, rel: &str) -> bool {
        self.root.join(rel).exists()
    }

    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(rel)).ok()
    }

    fn write(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        // Written beside the final name and renamed into place, so a crash or a full disk never
        // leaves a half-written picture under its real (content) name.
        let mut tmp = path.clone().into_os_string();
        tmp.push(".part");
        let tmp = PathBuf::from(tmp);
        let done = std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, &path));
        if done.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        done.map_err(|e| e.to_string())
    }

    fn list(&self, sub: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(sub))
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn label(&self) -> String {
        self.root.display().to_string()
    }
}

/// One-time, non-destructive copy of the pre-rename data dir (`…/queshion`).
/// Runs only when `…/vershion` is absent or empty; the old dir is left untouched.
#[cfg(not(target_arch = "wasm32"))]
pub fn migrate_legacy_dir() {
    let base = data_base();
    let old = base.join("queshion");
    let new = base.join("vershion");
    if !old.is_dir() {
        return;
    }
    let new_empty = std::fs::read_dir(&new)
        .map(|mut d| d.next().is_none())
        .unwrap_or(true);
    if !new_empty {
        return;
    }
    if let Err(e) = copy_tree(&old, &new) {
        eprintln!("verSHion: could not copy legacy data from {}: {e}", old.display());
    } else {
        eprintln!("verSHion: copied legacy data from {} to {}", old.display(), new.display());
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&src, &dst)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Serializes and writes a JSON document through the backend (atomic on the filesystem).
pub fn save_json<T: Serialize>(name: &str, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    with_backend(|b| b.write_doc(name, &bytes))
}

pub fn load_json<T: DeserializeOwned>(name: &str) -> Option<T> {
    let bytes = with_backend(|b| b.read_doc(name))?;
    serde_json::from_slice(&bytes).ok()
}

/// Most bytes a picture may have before it is even looked at.
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// Widest or tallest source picture that is decoded at all (a flood guard; checked from the header).
pub const MAX_SOURCE_SIDE: u32 = 16384;
/// Most pixels a source picture may have (64 Mpix is about 256 MB as RGBA).
pub const MAX_SOURCE_PIXELS: u64 = 64_000_000;
/// A stored picture is scaled down until neither side is longer than this (the pool's cap).
pub const MAX_STORED_SIDE: u32 = 4096;

/// Stores a picture under media/<sha256 of the stored bytes>.webp and returns the ImageRef.
///
/// Everything is checked before anything is written (see [`prepare_image`]); a refused picture
/// leaves nothing in `media/`. Older stores keep working: their `.png`/`.jpg`/`.gif` files are
/// still read by name.
pub fn put_image(bytes: &[u8]) -> Result<crate::model::ImageRef, String> {
    with_backend(|b| put_image_in(b, bytes))
}

/// [`put_image`] against a given backend.
pub fn put_image_in(backend: &dyn Backend, bytes: &[u8]) -> Result<crate::model::ImageRef, String> {
    let img = prepare_image(bytes)?;
    put_prepared_image_in(backend, &img)
}

/// Allows a package reader to validate all its pictures before writing the first.
pub(crate) fn put_prepared_image_in(backend: &dyn Backend, img: &PreparedImage) -> Result<crate::model::ImageRef, String> {
    let file = format!("media/{}.webp", sha_hex(&img.bytes));
    if !backend.exists(&file) {
        backend.write(&file, &img.bytes)?;
    }
    Ok(crate::model::ImageRef { file, width: img.width, height: img.height, worksheet_alt: None })
}

/// Puts back a picture from a bank file under the name it had there (`media/<sha256><ext>` of
/// exactly these bytes), so pictures exported by older builds, whose names are the hash of a PNG
/// or JPEG, still match their questions. The bytes get the same checks as any picture and are
/// kept as they are; returns false (nothing written) if they fail or do not match the name.
pub fn restore_image(file: &str, bytes: &[u8]) -> bool {
    with_backend(|b| restore_image_in(b, file, bytes))
}

pub fn restore_image_in(backend: &dyn Backend, file: &str, bytes: &[u8]) -> bool {
    let Some(rest) = file.strip_prefix("media/") else { return false };
    let Some((stem, ext)) = rest.split_once('.') else { return false };
    if stem != sha_hex(bytes) || format!(".{ext}") != sniff_ext(bytes) || prepare_image(bytes).is_err() {
        return false;
    }
    backend.exists(file) || backend.write(file, bytes).is_ok()
}

fn sha_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(bytes))
}

/// A picture that passed every check, in the form that is stored.
pub struct PreparedImage {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Validates a picture and returns what would be stored, touching no storage:
/// - the bytes must start with the magic of PNG, JPEG, GIF, WebP or BMP (a name or extension
///   never counts), and the decoder for *that* format must accept them, so a file whose magic
///   says one thing and whose body is another is refused;
/// - size, width, height and pixel count are capped before the pixels are decoded;
/// - the picture is decoded in full (a truncated or corrupt file fails here, not later), with
///   its EXIF orientation applied; an animated GIF or WebP contributes its first frame;
/// - the result is lossless WebP (no EXIF, ICC or comments), scaled down to fit
///   [`MAX_STORED_SIDE`]. A still WebP that carries only picture data is kept byte for byte.
pub fn prepare_image(bytes: &[u8]) -> Result<PreparedImage, String> {
    use image::{ImageDecoder, ImageFormat};
    if bytes.is_empty() {
        return Err("empty image".into());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(format!("image is larger than {} MB", MAX_IMAGE_BYTES / 1024 / 1024));
    }
    let format = match sniff_format(bytes) {
        Some(f) => f,
        None => return Err("not a PNG, JPEG, GIF, WebP or BMP picture".into()),
    };
    let limits = || {
        let mut l = image::Limits::default();
        l.max_image_width = Some(MAX_SOURCE_SIDE);
        l.max_image_height = Some(MAX_SOURCE_SIDE);
        l.max_alloc = Some(512 * 1024 * 1024);
        l
    };
    let open = || {
        let mut r = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
        r.limits(limits());
        r.into_decoder().map_err(|e| format!("unreadable image: {e}"))
    };
    let mut decoder = open()?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > MAX_SOURCE_SIDE || h > MAX_SOURCE_SIDE || u64::from(w) * u64::from(h) > MAX_SOURCE_PIXELS {
        return Err(format!("image is too large ({w}x{h})"));
    }
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|e| format!("unreadable image: {e}"))?;
    img.apply_orientation(orientation);
    if format == ImageFormat::WebP && webp_is_plain_still(bytes) && img.width().max(img.height()) <= MAX_STORED_SIDE {
        return Ok(PreparedImage { bytes: bytes.to_vec(), width: img.width(), height: img.height() });
    }
    if img.width().max(img.height()) > MAX_STORED_SIDE {
        img = img.resize(MAX_STORED_SIDE, MAX_STORED_SIDE, image::imageops::FilterType::Lanczos3);
    }
    let (w, h) = (img.width(), img.height());
    let (raw, color) = if img.color().has_alpha() {
        (img.to_rgba8().into_raw(), image::ExtendedColorType::Rgba8)
    } else {
        (img.to_rgb8().into_raw(), image::ExtendedColorType::Rgb8)
    };
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(&raw, w, h, color)
        .map_err(|e| format!("could not store image: {e}"))?;
    Ok(PreparedImage { bytes: out, width: w, height: h })
}

fn sniff_format(bytes: &[u8]) -> Option<image::ImageFormat> {
    use image::ImageFormat as F;
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(F::Png)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(F::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(F::Gif)
    } else if is_webp(bytes) {
        Some(F::WebP)
    } else if bytes.starts_with(b"BM") {
        Some(F::Bmp)
    } else {
        None
    }
}

/// `RIFF`, a size that matches the file, and `WEBP` at byte 8 (any other RIFF, e.g. WAV, is not).
fn is_webp(b: &[u8]) -> bool {
    b.len() >= 20 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" && {
        let riff = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        riff + 8 == b.len() || riff + 8 + (riff & 1) == b.len()
    }
}

/// True for a WebP whose chunks are only picture data: `VP8 `/`VP8L`/`ALPH`, or `VP8X` with the
/// animation, ICC, EXIF and XMP flags clear. Anything else is re-encoded.
fn webp_is_plain_still(b: &[u8]) -> bool {
    let mut i = 12;
    let mut n = 0;
    while i + 8 <= b.len() {
        let tag = &b[i..i + 4];
        let len = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        match tag {
            b"VP8X" => {
                // flags: ICC 0x20, alpha 0x10, EXIF 0x08, XMP 0x04, animation 0x02
                if len < 10 || i + 9 > b.len() || b[i + 8] & 0x2e != 0 {
                    return false;
                }
            }
            b"VP8 " | b"VP8L" | b"ALPH" => {}
            _ => return false,
        }
        n += 1;
        i = match i.checked_add(8 + len + (len & 1)) {
            Some(v) => v,
            None => return false,
        };
    }
    n > 0 && i == b.len()
}

/// Reads a stored media file (`ImageRef.file`) through the backend.
pub fn read_media(file: &str) -> Option<Vec<u8>> {
    with_backend(|b| b.read(file))
}

/// Whether a media file is already present in the backend.
pub fn media_exists(image: &crate::model::ImageRef) -> bool {
    with_backend(|b| b.exists(&image.file))
}

/// Lists the names in a store subdirectory (`media`, `backups`, …).
pub fn list_dir(sub: &str) -> Vec<String> {
    with_backend(|b| b.list(sub))
}

// ---------- side tables keyed by question id ----------
//
// Per-question data kept apart from `Question` (no schema change): small JSON maps from question
// id to a value. A missing or unreadable file reads as empty; a write happens only when an entry
// changes, under one lock, so pages imported at once cannot drop each other's entries.

static SIDE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A side table; empty when the file is missing or unreadable.
pub fn load_side_in<T: DeserializeOwned>(backend: &dyn Backend, doc: &str) -> std::collections::BTreeMap<Id, T> {
    backend.read_doc(doc).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_side_in<T: Serialize>(backend: &dyn Backend, doc: &str, table: &std::collections::BTreeMap<Id, T>) -> Result<(), String> {
    let bytes = serde_json::to_vec(table).map_err(|e| e.to_string())?;
    backend.write_doc(doc, &bytes)
}

/// Sets (`Some`) or removes (`None`) entries of a side table in one write, skipped when nothing
/// changes (entries compare by their JSON).
pub fn set_side_in<T: Serialize + DeserializeOwned + Clone>(backend: &dyn Backend, doc: &str, entries: &[(Id, Option<T>)]) -> Result<(), String> {
    let _guard = SIDE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut table: std::collections::BTreeMap<Id, T> = load_side_in(backend, doc);
    let mut changed = false;
    for (qid, value) in entries {
        let now = table.get(qid).and_then(|v| serde_json::to_value(v).ok());
        if now == value.as_ref().and_then(|v| serde_json::to_value(v).ok()) {
            continue;
        }
        changed = true;
        match value {
            Some(v) => table.insert(qid.clone(), v.clone()),
            None => table.remove(qid),
        };
    }
    if changed { save_side_in(backend, doc, &table) } else { Ok(()) }
}

/// Side table of the pictures a question had before "Make editable" replaced them with a
/// generated figure, so "Back to original" can restore them. Nothing ever deletes media files, so
/// the originals stay on disk.
pub const ORIGINALS_DOC: &str = "originals.json";

pub type Originals = std::collections::BTreeMap<Id, crate::model::ImageRef>;

/// The originals table; empty when the file is missing or unreadable.
pub fn load_originals_in(backend: &dyn Backend) -> Originals {
    load_side_in(backend, ORIGINALS_DOC)
}

pub fn save_originals_in(backend: &dyn Backend, table: &Originals) -> Result<(), String> {
    save_side_in(backend, ORIGINALS_DOC, table)
}

/// The original picture recorded for one question.
pub fn original_image(qid: &Id) -> Option<crate::model::ImageRef> {
    with_backend(|b| load_originals_in(b).remove(qid))
}

/// Records (`Some`) or forgets (`None`) a question's original picture. Writes only when the entry
/// changes, so saving an ordinary question never touches the file.
pub fn set_original_image_in(backend: &dyn Backend, qid: &Id, image: Option<&crate::model::ImageRef>) -> Result<(), String> {
    set_side_in(backend, ORIGINALS_DOC, &[(qid.clone(), image.cloned())])
}

pub fn set_original_image(qid: &Id, image: Option<&crate::model::ImageRef>) -> Result<(), String> {
    with_backend(|b| set_original_image_in(b, qid, image))
}

/// Side table of where an imported figure crop came from, so the teacher can adjust the crop:
/// the source page (stored once in media) and the rectangle cut from it.
pub const CROP_SOURCES_DOC: &str = "crop_sources.json";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CropSource {
    /// The whole source page, as stored.
    pub page: crate::model::ImageRef,
    /// The crop in the stored page's pixels: left, top, right, bottom (right/bottom exclusive).
    pub rect: [u32; 4],
    /// The media file of the crop cut from `rect`: the source only answers for a question whose
    /// picture (or remembered original) is still this crop.
    pub crop: String,
}

impl PartialEq for CropSource {
    fn eq(&self, o: &Self) -> bool {
        self.page.file == o.page.file && self.rect == o.rect && self.crop == o.crop
    }
}

pub fn load_crop_sources_in(backend: &dyn Backend) -> std::collections::BTreeMap<Id, CropSource> {
    load_side_in(backend, CROP_SOURCES_DOC)
}

/// The crop source recorded for one question.
pub fn crop_source(qid: &Id) -> Option<CropSource> {
    with_backend(|b| load_crop_sources_in(b).remove(qid))
}

pub fn set_crop_source_in(backend: &dyn Backend, qid: &Id, src: Option<&CropSource>) -> Result<(), String> {
    set_side_in(backend, CROP_SOURCES_DOC, &[(qid.clone(), src.cloned())])
}

pub fn set_crop_source(qid: &Id, src: Option<&CropSource>) -> Result<(), String> {
    with_backend(|b| set_crop_source_in(b, qid, src))
}

/// Crop sources found while parsing an import, by question id, held in memory until the questions
/// are saved into a bank (an import the teacher discards writes nothing to the table).
static PENDING_CROPS: std::sync::Mutex<Option<std::collections::HashMap<Id, CropSource>>> = std::sync::Mutex::new(None);

/// Holds a just-imported question's crop source until `keep_crop_sources`.
pub fn note_crop_source(qid: &Id, src: CropSource) {
    let mut p = PENDING_CROPS.lock().unwrap_or_else(|e| e.into_inner());
    p.get_or_insert_with(Default::default).insert(qid.clone(), src);
}

/// The pending crop source of a question parsed by an import (not yet saved).
pub fn pending_crop_source(qid: &Id) -> Option<CropSource> {
    PENDING_CROPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|p| p.get(qid).cloned())
}

/// Crops an import's figure redraw replaced, by question id, held like the crop sources: they
/// become the questions' originals (Back to original, Adjust crop) once the questions are saved.
static PENDING_ORIGINALS: std::sync::Mutex<Option<std::collections::HashMap<Id, crate::model::ImageRef>>> = std::sync::Mutex::new(None);

/// Holds the crop an import redraw replaced until `keep_crop_sources`.
pub fn note_pending_original(qid: &Id, crop: crate::model::ImageRef) {
    let mut p = PENDING_ORIGINALS.lock().unwrap_or_else(|e| e.into_inner());
    p.get_or_insert_with(Default::default).insert(qid.clone(), crop);
}

/// The pending original of a question an import redrew (not yet saved).
pub fn pending_original(qid: &Id) -> Option<crate::model::ImageRef> {
    PENDING_ORIGINALS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|p| p.get(qid).cloned())
}

/// Saves the pending crop sources, and the originals of redrawn crops, of the questions going into
/// a bank (one write per table). Returns how many crop sources were saved.
pub fn keep_crop_sources_in<'a>(backend: &dyn Backend, ids: impl IntoIterator<Item = &'a Id>) -> Result<usize, String> {
    let ids: Vec<&Id> = ids.into_iter().collect();
    let take = |m: &std::sync::Mutex<Option<std::collections::HashMap<Id, CropSource>>>| -> Vec<(Id, Option<CropSource>)> {
        let mut p = m.lock().unwrap_or_else(|e| e.into_inner());
        p.as_mut().map(|p| ids.iter().filter_map(|id| p.remove(*id).map(|s| ((*id).clone(), Some(s)))).collect()).unwrap_or_default()
    };
    let entries = take(&PENDING_CROPS);
    let originals: Vec<(Id, Option<crate::model::ImageRef>)> = {
        let mut p = PENDING_ORIGINALS.lock().unwrap_or_else(|e| e.into_inner());
        p.as_mut().map(|p| ids.iter().filter_map(|id| p.remove(*id).map(|s| ((*id).clone(), Some(s)))).collect()).unwrap_or_default()
    };
    if !originals.is_empty() {
        set_side_in(backend, ORIGINALS_DOC, &originals)?;
    }
    if entries.is_empty() {
        return Ok(0);
    }
    set_side_in(backend, CROP_SOURCES_DOC, &entries)?;
    Ok(entries.len())
}

pub fn keep_crop_sources<'a>(ids: impl IntoIterator<Item = &'a Id>) -> Result<usize, String> {
    with_backend(|b| keep_crop_sources_in(b, ids))
}

/// Side table of figures teachers asked to have added to the catalog ("Request this figure" after
/// an AI redraw found no fit), keyed by request id, kept here until the app can send them.
pub const FIGURE_REQUESTS_DOC: &str = "figure_requests.json";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FigureRequest {
    /// The question it was asked from (None: a question not saved yet).
    pub question: Option<Id>,
    /// The picture to recreate.
    pub crop: crate::model::ImageRef,
    pub stem: String,
    /// What the teacher wrote about it.
    pub note: String,
    /// When it was asked (Unix seconds).
    pub time: i64,
    /// Sent to the server's issues panel (always false until that exists).
    #[serde(default)]
    pub sent: bool,
}

pub fn load_figure_requests_in(backend: &dyn Backend) -> std::collections::BTreeMap<Id, FigureRequest> {
    load_side_in(backend, FIGURE_REQUESTS_DOC)
}

/// Keeps a figure request; returns its id.
pub fn add_figure_request_in(backend: &dyn Backend, req: &FigureRequest) -> Result<Id, String> {
    let id = crate::model::new_id();
    set_side_in(backend, FIGURE_REQUESTS_DOC, &[(id.clone(), Some(req.clone()))])?;
    Ok(id)
}

pub fn add_figure_request(req: &FigureRequest) -> Result<Id, String> {
    with_backend(|b| add_figure_request_in(b, req))
}

pub fn load_figure_requests() -> std::collections::BTreeMap<Id, FigureRequest> {
    with_backend(load_figure_requests_in)
}

/// Forgets a figure request once the server has it (the issues panel's queue flush).
pub fn remove_figure_request_in(backend: &dyn Backend, id: &str) -> Result<(), String> {
    set_side_in::<FigureRequest>(backend, FIGURE_REQUESTS_DOC, &[(id.to_string(), None)])
}

pub fn remove_figure_request(id: &str) -> Result<(), String> {
    with_backend(|b| remove_figure_request_in(b, id))
}

/// Human-readable location of the active backend, for Settings/Storage.
pub fn backend_label() -> String {
    with_backend(|b| b.label())
}

/// Where automatic backups go: `<store>/backups`.
pub fn backup_dir() -> PathBuf {
    store_dir().join("backups")
}

/// "20261017-235201" for a unix time (UTC), for backup file names.
pub fn backup_stamp(secs: i64) -> String {
    let (y, m, d) = crate::time::civil_from_days(secs.div_euclid(86400));
    let t = secs.rem_euclid(86400);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", t / 3600, t % 3600 / 60, t % 60)
}

/// Saves a copy of the banks before a bulk change: `banks.json` from the store as it is on
/// disk (or `banks` serialized, when there is no file yet) to `<backups>/banks-<stamp>.json`,
/// never overwriting an earlier backup. Returns the backup's path.
pub fn backup_banks_in(store: &std::path::Path, backups: &std::path::Path, banks: &[QuestionBank], secs: i64) -> Result<PathBuf, String> {
    std::fs::create_dir_all(backups).map_err(|e| e.to_string())?;
    let stamp = backup_stamp(secs);
    let mut path = backups.join(format!("banks-{stamp}.json"));
    let mut n = 2;
    while path.exists() {
        path = backups.join(format!("banks-{stamp}-{n}.json"));
        n += 1;
    }
    let bytes = match std::fs::read(store.join("banks.json")) {
        Ok(b) => b,
        Err(_) => serde_json::to_vec(banks).map_err(|e| e.to_string())?,
    };
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// [`backup_banks_in`] for the app's own store.
pub fn backup_banks(banks: &[QuestionBank]) -> Result<PathBuf, String> {
    backup_banks_in(&store_dir(), &backup_dir(), banks, now())
}

/// The store directory as text (headless hooks print it so tests can find media files).
pub fn store_dir_string() -> String {
    store_dir().to_string_lossy().into_owned()
}

pub fn media_path(image: &crate::model::ImageRef) -> PathBuf {
    store_dir().join(&image.file)
}

/// The file extension for a picture's bytes (names are by content, never by what a file was
/// called). Reads old stores' files too, so `.tiff` stays for them. A RIFF file is `.webp` only
/// when `WEBP` is at byte 8.
pub fn sniff_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") { ".png" }
    else if bytes.starts_with(b"\xff\xd8") { ".jpg" }
    else if bytes.starts_with(b"GIF8") { ".gif" }
    else if bytes.starts_with(&[0x49, 0x49, 0x2a]) || bytes.starts_with(&[0x4d, 0x4d, 0x00]) { ".tiff" }
    else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" { ".webp" }
    else if bytes.starts_with(b"BM") { ".bmp" }
    else { ".bin" }
}

/// One shared Store the whole app reads and mutates. Saves the affected file on every mutation.
#[derive(Default)]
pub struct Store {
    pub banks: Vec<QuestionBank>,
    pub exams: Vec<Exam>,
    pub imports: Vec<crate::model::Import>,
    pub exports: Vec<crate::model::ExportRecord>,
    /// Ids of banks and exams the teacher put away: hidden from the lists and pickers, never deleted.
    pub archived: Vec<Id>,
    /// Student work handed in for an exam, with its transcripts and marks (the Grade screen).
    pub student_submissions: Vec<crate::model::StudentSubmission>,
}

impl Store {
    /// Loads all four JSON documents; missing or corrupt files yield empty vectors.
    pub fn load() -> Store {
        Store {
            banks: load_json("banks.json").unwrap_or_default(),
            exams: load_json("exams.json").unwrap_or_default(),
            imports: load_json("imports.json").unwrap_or_default(),
            exports: load_json("exports.json").unwrap_or_default(),
            archived: load_json("archived.json").unwrap_or_default(),
            student_submissions: load_json("submissions.json").unwrap_or_default(),
        }
    }

    pub fn save_banks(&self) { let _ = save_json("banks.json", &self.banks); }
    pub fn save_exams(&self) { let _ = save_json("exams.json", &self.exams); }
    pub fn save_imports(&self) { let _ = save_json("imports.json", &self.imports); }
    pub fn save_exports(&self) { let _ = save_json("exports.json", &self.exports); }
    pub fn save_archived(&self) { let _ = save_json("archived.json", &self.archived); }
    pub fn save_student_submissions(&self) { let _ = save_json("submissions.json", &self.student_submissions); }

    /// The submissions handed in for one exam.
    pub fn submissions_for(&self, exam: &Id) -> impl Iterator<Item = &crate::model::StudentSubmission> {
        self.student_submissions.iter().filter(move |s| &s.exam_id == exam)
    }

    pub fn is_archived(&self, id: &Id) -> bool {
        self.archived.contains(id)
    }

    /// Puts a bank or exam away (or brings it back). Saves.
    pub fn set_archived(&mut self, id: &Id, on: bool) {
        self.archived.retain(|a| a != id);
        if on {
            self.archived.push(id.clone());
        }
        self.save_archived();
    }

    /// Archived entries whose bank or exam no longer exists are dropped (after a delete).
    pub fn forget_archived(&mut self, id: &Id) {
        if self.archived.contains(id) {
            self.archived.retain(|a| a != id);
            self.save_archived();
        }
    }

    pub fn bank(&self, id: &Id) -> Option<&QuestionBank> {
        self.banks.iter().find(|b| b.id == *id)
    }

    pub fn bank_mut(&mut self, id: &Id) -> Option<&mut QuestionBank> {
        self.banks.iter_mut().find(|b| b.id == *id)
    }

    pub fn exam(&self, id: &Id) -> Option<&Exam> {
        self.exams.iter().find(|e| e.id == *id)
    }

    pub fn exam_mut(&mut self, id: &Id) -> Option<&mut Exam> {
        self.exams.iter_mut().find(|e| e.id == *id)
    }

    pub fn question(&self, bank_id: &Id, question_id: &Id) -> Option<&Question> {
        self.bank(bank_id)?.questions.iter().find(|q| q.id == *question_id)
    }

    pub fn question_mut(&mut self, bank_id: &Id, question_id: &Id) -> Option<&mut Question> {
        self.bank_mut(bank_id)?.questions.iter_mut().find(|q| q.id == *question_id)
    }
}
#[cfg(test)]
mod archive_tests {
    use super::*;

    #[test]
    fn archiving_is_a_toggle_that_never_duplicates() {
        let mut st = Store::default();
        let id: Id = "b1".into();
        assert!(!st.is_archived(&id));
        st.set_archived(&id, true);
        st.set_archived(&id, true);
        assert_eq!(st.archived, vec![id.clone()]);
        assert!(st.is_archived(&id));
        st.set_archived(&id, false);
        assert!(!st.is_archived(&id));
        st.set_archived(&id, true);
        st.forget_archived(&id);
        assert!(st.archived.is_empty());
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Mem(RefCell<BTreeMap<String, Vec<u8>>>);
    impl Backend for Mem {
        fn read_doc(&self, n: &str) -> Option<Vec<u8>> { self.0.borrow().get(n).cloned() }
        fn write_doc(&self, n: &str, b: &[u8]) -> Result<(), String> { self.0.borrow_mut().insert(n.into(), b.to_vec()); Ok(()) }
        fn exists(&self, r: &str) -> bool { self.0.borrow().contains_key(r) }
        fn read(&self, r: &str) -> Option<Vec<u8>> { self.0.borrow().get(r).cloned() }
        fn write(&self, r: &str, b: &[u8]) -> Result<(), String> { self.0.borrow_mut().insert(r.into(), b.to_vec()); Ok(()) }
        fn list(&self, _: &str) -> Vec<String> { self.0.borrow().keys().cloned().collect() }
        fn label(&self) -> String { "mem".into() }
    }
    impl Mem { fn n(&self) -> usize { self.0.borrow().len() } }

    fn pic(w: u32, h: u32, f: image::ImageFormat) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 7) as u8, (y * 5) as u8, 90]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, f).unwrap();
        out.into_inner()
    }

    #[test]
    fn each_format_is_stored_as_webp() {
        for f in [image::ImageFormat::Png, image::ImageFormat::Jpeg, image::ImageFormat::Gif, image::ImageFormat::WebP, image::ImageFormat::Bmp] {
            let m = Mem::default();
            let r = put_image_in(&m, &pic(37, 21, f)).unwrap_or_else(|e| panic!("{f:?}: {e}"));
            assert!(r.file.starts_with("media/") && r.file.ends_with(".webp"), "{f:?}: {}", r.file);
            assert_eq!((r.width, r.height), (37, 21));
            let stored = m.read(&r.file).unwrap();
            assert!(is_webp(&stored) && sniff_ext(&stored) == ".webp");
            assert_eq!(r.file, format!("media/{}.webp", sha_hex(&stored)));
            assert_eq!(m.n(), 1);
            // same picture again: same name, nothing new
            assert_eq!(put_image_in(&m, &pic(37, 21, f)).unwrap().file, r.file);
            assert_eq!(m.n(), 1);
        }
    }

    #[test]
    fn a_plain_webp_is_kept_byte_for_byte() {
        let m = Mem::default();
        let w = pic(10, 10, image::ImageFormat::WebP);
        let r = put_image_in(&m, &w).unwrap();
        assert_eq!(m.read(&r.file).unwrap(), w);
    }

    #[test]
    fn refused_pictures_write_nothing() {
        let m = Mem::default();
        let png = pic(20, 20, image::ImageFormat::Png);
        let mut wav = b"RIFF".to_vec();
        wav.extend(40u32.to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend([0u8; 40]);
        let mut bad_magic_body = pic(20, 20, image::ImageFormat::Jpeg);
        bad_magic_body.splice(0..8, b"\x89PNG\r\n\x1a\n".iter().copied()); // PNG magic, JPEG body
        let mut svg = b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec();
        svg.resize(200, b' ');
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("empty", vec![]),
            ("text", b"hello world, not a picture".to_vec()),
            ("svg", svg),
            ("wav", wav),
            ("truncated header", png[..12].to_vec()),
            ("truncated body", png[..png.len() / 2].to_vec()),
            ("magic does not match body", bad_magic_body),
            ("tiff", b"II*\0\x08\0\0\0\0\0".to_vec()),
            ("too many bytes", vec![0x89; MAX_IMAGE_BYTES + 1]),
        ];
        for (name, bytes) in cases {
            assert!(put_image_in(&m, &bytes).is_err(), "{name} was accepted");
            assert_eq!(m.n(), 0, "{name} left a file behind");
        }
    }

    #[test]
    fn dimension_caps_are_checked_from_the_header() {
        // 20000x1 is a 20 KB-ish PNG that would decode fine but is over the side cap.
        let wide = pic(MAX_SOURCE_SIDE + 1, 1, image::ImageFormat::Png);
        let m = Mem::default();
        let e = put_image_in(&m, &wide).unwrap_err();
        assert!(e.contains("large") || e.contains("limit") || e.contains("unreadable"), "{e}");
        assert_eq!(m.n(), 0);
    }

    #[test]
    fn big_pictures_are_scaled_to_the_stored_cap() {
        let m = Mem::default();
        let r = put_image_in(&m, &pic(MAX_STORED_SIDE * 2, 100, image::ImageFormat::Png)).unwrap();
        assert_eq!(r.width, MAX_STORED_SIDE);
        assert_eq!(r.height, 50);
    }

    #[test]
    fn exif_orientation_is_applied_and_metadata_dropped() {
        // A JPEG with an APP1 EXIF segment (orientation 6 = rotate 90) and a comment.
        let base = pic(30, 10, image::ImageFormat::Jpeg);
        let exif: Vec<u8> = {
            let mut t = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
            let mut seg = vec![0xff, 0xe1];
            seg.extend(((t.len() + 2) as u16).to_be_bytes());
            seg.append(&mut t);
            seg
        };
        let mut jpg = base[..2].to_vec();
        jpg.extend(exif);
        jpg.extend(&base[2..]);
        let m = Mem::default();
        let r = put_image_in(&m, &jpg).unwrap();
        assert_eq!((r.width, r.height), (10, 30), "orientation not applied");
        let stored = m.read(&r.file).unwrap();
        assert!(!stored.windows(4).any(|w| w == b"EXIF") && !stored.windows(4).any(|w| w == b"ICCP"));
    }

    #[test]
    fn alpha_survives() {
        let img = image::RgbaImage::from_fn(8, 8, |x, _| image::Rgba([10, 20, 30, if x < 4 { 0 } else { 255 }]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let m = Mem::default();
        let r = put_image_in(&m, &png.into_inner()).unwrap();
        let back = image::load_from_memory(&m.read(&r.file).unwrap()).unwrap().to_rgba8();
        assert_eq!(back.get_pixel(0, 0)[3], 0);
        assert_eq!(back.get_pixel(7, 0)[3], 255);
    }

    #[test]
    fn sniff_ext_wants_webp_at_byte_8() {
        assert_eq!(sniff_ext(b"RIFF\x24\0\0\0WAVEfmt "), ".bin");
        assert_eq!(sniff_ext(b"RIFF\x24\0\0\0WEBPVP8L"), ".webp");
        assert_eq!(sniff_ext(b"RIFF"), ".bin");
        assert_eq!(sniff_ext(b"\x89PNG\r\n"), ".png");
        assert_eq!(sniff_ext(b"\xff\xd8\xff\xe0"), ".jpg");
        assert_eq!(sniff_ext(b"GIF89a"), ".gif");
    }

    #[test]
    fn old_exports_restore_under_their_old_names() {
        let png = pic(12, 12, image::ImageFormat::Png);
        let name = format!("media/{}.png", sha_hex(&png));
        let m = Mem::default();
        assert!(restore_image_in(&m, &name, &png));
        assert_eq!(m.read(&name).unwrap(), png); // still readable by the old name
        // wrong name, wrong extension, corrupt bytes, path tricks: refused, nothing written
        let m = Mem::default();
        assert!(!restore_image_in(&m, "media/deadbeef.png", &png));
        assert!(!restore_image_in(&m, &format!("media/{}.jpg", sha_hex(&png)), &png));
        assert!(!restore_image_in(&m, "../x.png", &png));
        let bad = png[..png.len() / 2].to_vec();
        assert!(!restore_image_in(&m, &format!("media/{}.png", sha_hex(&bad)), &bad));
        assert_eq!(m.n(), 0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn fs_backend_leaves_no_partial_files() {
        let dir = std::env::temp_dir().join(format!("vershion-img-{}-{}", std::process::id(), now()));
        let b = FsBackend::new(&dir);
        assert!(put_image_in(&b, b"not an image").is_err());
        assert!(!dir.join("media").exists() || std::fs::read_dir(dir.join("media")).unwrap().next().is_none());
        let r = put_image_in(&b, &pic(9, 9, image::ImageFormat::Png)).unwrap();
        let names = b.list("media");
        assert_eq!(names, vec![r.file.trim_start_matches("media/").to_string()], "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn img(file: &str) -> crate::model::ImageRef {
        crate::model::ImageRef { file: file.into(), width: 3, height: 2, worksheet_alt: None }
    }

    #[test]
    fn originals_round_trip_and_forget() {
        let m = Mem::default();
        assert!(load_originals_in(&m).is_empty(), "a missing file reads as empty");
        set_original_image_in(&m, &"q1".to_string(), Some(&img("media/a.webp"))).unwrap();
        set_original_image_in(&m, &"q2".to_string(), Some(&img("media/b.webp"))).unwrap();
        let t = load_originals_in(&m);
        assert_eq!(t.len(), 2);
        assert_eq!(t["q1"].file, "media/a.webp");
        assert_eq!((t["q1"].width, t["q1"].height), (3, 2));
        set_original_image_in(&m, &"q1".to_string(), None).unwrap();
        let t = load_originals_in(&m);
        assert!(!t.contains_key("q1"));
        assert_eq!(t["q2"].file, "media/b.webp");
    }

    #[test]
    fn originals_tolerate_a_malformed_file_and_skip_needless_writes() {
        let m = Mem::default();
        // forgetting what was never recorded writes nothing
        set_original_image_in(&m, &"q".to_string(), None).unwrap();
        assert!(m.read_doc(ORIGINALS_DOC).is_none());
        m.write_doc(ORIGINALS_DOC, b"{not json").unwrap();
        assert!(load_originals_in(&m).is_empty());
        // a malformed file is replaced by a good one on the next record
        set_original_image_in(&m, &"q".to_string(), Some(&img("media/c.webp"))).unwrap();
        assert_eq!(load_originals_in(&m)["q"].file, "media/c.webp");
    }

    fn src(rect: [u32; 4]) -> CropSource {
        CropSource { page: img("media/page.webp"), rect, crop: "media/crop.webp".into() }
    }

    #[test]
    fn crop_sources_round_trip_and_tolerate_a_missing_or_malformed_file() {
        let m = Mem::default();
        assert!(load_crop_sources_in(&m).is_empty(), "a missing file reads as empty");
        set_crop_source_in(&m, &"q1".to_string(), Some(&src([10, 20, 110, 90]))).unwrap();
        set_crop_source_in(&m, &"q2".to_string(), Some(&src([0, 0, 30, 30]))).unwrap();
        let t = load_crop_sources_in(&m);
        assert_eq!(t["q1"], src([10, 20, 110, 90]));
        assert_eq!(t["q1"].page.file, "media/page.webp");
        assert_eq!(t["q2"].rect, [0, 0, 30, 30]);
        // a moved rectangle replaces the entry; None forgets it
        set_crop_source_in(&m, &"q1".to_string(), Some(&src([5, 20, 140, 90]))).unwrap();
        assert_eq!(load_crop_sources_in(&m)["q1"].rect, [5, 20, 140, 90]);
        set_crop_source_in(&m, &"q1".to_string(), None).unwrap();
        assert!(!load_crop_sources_in(&m).contains_key("q1"));
        m.write_doc(CROP_SOURCES_DOC, b"[1, 2").unwrap();
        assert!(load_crop_sources_in(&m).is_empty(), "a malformed file reads as empty");
        set_crop_source_in(&m, &"q3".to_string(), Some(&src([1, 2, 40, 50]))).unwrap();
        assert_eq!(load_crop_sources_in(&m).len(), 1, "and is replaced by a good one");
    }

    #[test]
    fn pending_crop_sources_are_saved_only_for_kept_questions() {
        let m = Mem::default();
        let (kept, dropped) = ("pending-kept-q".to_string(), "pending-dropped-q".to_string());
        note_crop_source(&kept, src([1, 1, 50, 50]));
        note_crop_source(&dropped, src([2, 2, 60, 60]));
        assert_eq!(pending_crop_source(&kept).unwrap().rect, [1, 1, 50, 50]);
        assert!(m.read_doc(CROP_SOURCES_DOC).is_none(), "nothing written while pending");
        assert_eq!(keep_crop_sources_in(&m, [&kept]).unwrap(), 1);
        let t = load_crop_sources_in(&m);
        assert_eq!(t[&kept].rect, [1, 1, 50, 50]);
        assert!(!t.contains_key(&dropped));
        assert!(pending_crop_source(&kept).is_none(), "a saved source leaves the pending set");
        assert_eq!(keep_crop_sources_in(&m, [&kept]).unwrap(), 0);
    }

    #[test]
    fn figure_requests_are_kept_and_survive_a_missing_or_malformed_file() {
        let m = Mem::default();
        assert!(load_figure_requests_in(&m).is_empty());
        let req = |note: &str| FigureRequest { question: Some("q1".into()), crop: img("media/crop.webp"), stem: "Read the dial.".into(), note: note.into(), time: 1_700_000_000, sent: false };
        let a = add_figure_request_in(&m, &req("a dial with two needles")).unwrap();
        let b = add_figure_request_in(&m, &req("")).unwrap();
        assert_ne!(a, b);
        let t = load_figure_requests_in(&m);
        assert_eq!(t.len(), 2, "two requests for one question are both kept");
        assert_eq!(t[&a].note, "a dial with two needles");
        assert_eq!(t[&a].crop.file, "media/crop.webp");
        assert_eq!(t[&a].question.as_deref(), Some("q1"));
        assert!(!t[&a].sent);
        m.write_doc(FIGURE_REQUESTS_DOC, b"{oops").unwrap();
        assert!(load_figure_requests_in(&m).is_empty());
        add_figure_request_in(&m, &req("again")).unwrap();
        assert_eq!(load_figure_requests_in(&m).len(), 1);
    }

    #[test]
    fn a_redrawn_crop_becomes_the_original_when_its_question_is_saved() {
        let m = Mem::default();
        let qid = "pending-original-q".to_string();
        note_pending_original(&qid, img("media/crop.webp"));
        assert_eq!(pending_original(&qid).unwrap().file, "media/crop.webp");
        keep_crop_sources_in(&m, [&qid]).unwrap();
        assert_eq!(load_originals_in(&m)[&qid].file, "media/crop.webp");
        assert!(pending_original(&qid).is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn originals_persist_on_the_filesystem() {
        let dir = std::env::temp_dir().join(format!("vershion-orig-{}-{}", std::process::id(), now()));
        let b = FsBackend::new(&dir);
        assert!(load_originals_in(&b).is_empty());
        set_original_image_in(&b, &"q".to_string(), Some(&img("media/d.webp"))).unwrap();
        let b2 = FsBackend::new(&dir);
        assert_eq!(load_originals_in(&b2)["q"].file, "media/d.webp");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
