//! Real Unicode text pipeline shared by the GPU and CPU backends.
//!
//! * **Shaping**: `rustybuzz` (HarfBuzz port) turns Unicode strings into positioned
//!   glyph IDs, including Bengali conjuncts, reph and vowel-sign reordering.
//! * **Font fallback**: text is split into runs per font. Bengali code points prefer
//!   Noto Sans Bengali; everything else uses Inter, then falls back down a chain.
//! * **Rasterization**: `ab_glyph` renders anti-aliased coverage masks from the real
//!   TrueType outlines (no bitmap glyphs).
//!
//! Fonts are loaded once from the shared `Fonts/binaries` collection (see
//! `Fonts/manifest.toml`). Lookup order: `KOLPONA_FONTS_DIR`, folders next to the
//! executable and its parents, the working directory and its parents, then the
//! workspace path known at compile time. If no font can be found the backends fall
//! back to the built-in bitmap glyphs so rendering never fails.

use ab_glyph::{Font as _, FontRef, GlyphId, PxScale};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Anti-aliased 8-bit coverage mask (glyph or icon).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    /// Offset of the mask's left edge from the pen origin, in physical pixels.
    pub left: i32,
    /// Offset of the mask's top edge from the baseline (negative = above), in physical pixels.
    pub top: i32,
    pub data: Vec<u8>,
}

/// One font face loaded from disk, shared for the lifetime of the process.
pub struct LoadedFont {
    pub file_name: String,
    pub shaper: rustybuzz::Face<'static>,
    pub outlines: FontRef<'static>,
    units_per_em: f32,
    /// Converts an em-size in px into ab_glyph's `PxScale` (which is height based).
    em_to_px_scale: f32,
    cap_height_em: f32,
}

impl LoadedFont {
    fn load(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        // Fonts live for the whole process; leaking gives us `'static` faces for both
        // the shaper and the rasterizer without self-referential structs.
        let data: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::from_static(name, data)
    }

    fn from_static(file_name: String, data: &'static [u8]) -> Option<Self> {
        let shaper = rustybuzz::Face::from_slice(data, 0)?;
        let outlines = FontRef::try_from_slice(data).ok()?;
        let units_per_em = shaper.units_per_em() as f32;
        if units_per_em <= 0.0 {
            return None;
        }
        let em_to_px_scale = outlines.height_unscaled() / units_per_em;
        let cap_height_em = shaper
            .capital_height()
            .map(|h| h as f32 / units_per_em)
            .filter(|h| *h > 0.2)
            .unwrap_or(0.72);
        Some(Self {
            file_name,
            shaper,
            outlines,
            units_per_em,
            em_to_px_scale,
            cap_height_em,
        })
    }

    #[inline]
    fn has_glyph(&self, c: char) -> bool {
        self.outlines.glyph_id(c).0 != 0
    }
}

/// The process-wide font collection.
/// Typeface role. `Mono` is for code, logs and tabular numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Regular,
    Strong,
    Mono,
    /// Inter Medium (500): labels and buttons that need a little more weight than body text.
    Medium,
    /// Inter Bold (700): headings.
    Bold,
    /// Space Grotesk Bold: titles and brand marks.
    Display,
}

impl Face {
    pub fn from_strong(strong: bool) -> Self {
        if strong {
            Self::Strong
        } else {
            Self::Regular
        }
    }
}

pub struct FontSet {
    pub fonts: Vec<LoadedFont>,
    pub source_dir: Option<PathBuf>,
    regular: Option<usize>,
    strong: Option<usize>,
    mono: Option<usize>,
    medium: Option<usize>,
    bold: Option<usize>,
    display: Option<usize>,
    bengali: Option<usize>,
    fallbacks: Vec<usize>,
}

const REGULAR: &str = "Inter-Regular.ttf";
const STRONG: &str = "Inter-SemiBold.ttf";
const MEDIUM: &str = "Inter-Medium.ttf";
const BOLD: &str = "Inter-Bold.ttf";
const DISPLAY: &str = "SpaceGrotesk-Bold.ttf";
const BENGALI: &str = "NotoSansBengali.ttf";
const MONO: &str = "JetBrainsMono-Regular.ttf";
const FALLBACK_CHAIN: [&str; 2] = [MONO, "NotoEmoji.ttf"];

/// Fonts compiled into the binary (Android, or the `embedded-fonts` feature). The
/// 2 MB emoji face is left out to keep app packages small.
#[cfg(any(target_os = "android", feature = "embedded-fonts"))]
const EMBEDDED_FONTS: &[(&str, &[u8])] = &[
    (
        REGULAR,
        include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    ),
    (
        STRONG,
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    ),
    (
        MEDIUM,
        include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    ),
    (BOLD, include_bytes!("../../assets/fonts/Inter-Bold.ttf")),
    (
        DISPLAY,
        include_bytes!("../../assets/fonts/SpaceGrotesk-Bold.ttf"),
    ),
    (
        BENGALI,
        include_bytes!("../../assets/fonts/NotoSansBengali.ttf"),
    ),
    (
        MONO,
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    ),
];
#[cfg(not(any(target_os = "android", feature = "embedded-fonts")))]
const EMBEDDED_FONTS: &[(&str, &[u8])] = &[];

impl FontSet {
    fn discover() -> Self {
        let dir = find_fonts_dir();
        let mut set = FontSet {
            fonts: Vec::new(),
            source_dir: dir.clone(),
            regular: None,
            strong: None,
            mono: None,
            medium: None,
            bold: None,
            display: None,
            bengali: None,
            fallbacks: Vec::new(),
        };
        // Phones and sandboxed installs have no fonts folder beside the binary, so a
        // build with embedded fonts uses those when no folder is found.
        if dir.is_none() && EMBEDDED_FONTS.is_empty() {
            return set;
        }
        let mut load = |name: &str| -> Option<usize> {
            let font = match &dir {
                Some(dir) => LoadedFont::load(&dir.join(name))?,
                None => {
                    let (_, data) = EMBEDDED_FONTS.iter().find(|(n, _)| *n == name)?;
                    LoadedFont::from_static(name.to_owned(), data)?
                }
            };
            set.fonts.push(font);
            Some(set.fonts.len() - 1)
        };
        let regular = load(REGULAR);
        let strong = load(STRONG);
        // Optional faces: a fonts folder from before they existed still works (they fall
        // back to the nearest face that is there).
        let medium = load(MEDIUM);
        let bold = load(BOLD);
        let display = load(DISPLAY);
        let bengali = load(BENGALI);
        let fallbacks: Vec<usize> = FALLBACK_CHAIN.iter().filter_map(|n| load(n)).collect();
        // The mono face is the first fallback; reuse it instead of loading it twice.
        set.mono = fallbacks
            .first()
            .copied()
            .filter(|&i| set.fonts[i].file_name == MONO);
        set.regular = regular;
        set.strong = strong.or(regular);
        set.medium = medium.or(regular);
        set.bold = bold.or(set.strong);
        set.display = display.or(set.bold);
        set.bengali = bengali;
        set.fallbacks = fallbacks;
        set
    }

    /// True when real outline fonts are available.
    pub fn is_available(&self) -> bool {
        self.regular.is_some()
    }

    fn primary(&self, face: Face) -> Option<usize> {
        match face {
            Face::Regular => self.regular,
            Face::Strong => self.strong,
            Face::Mono => self.mono.or(self.regular),
            Face::Medium => self.medium,
            Face::Bold => self.bold,
            Face::Display => self.display,
        }
    }

    fn font_for_char(&self, c: char, face: Face) -> Option<usize> {
        let primary = self.primary(face)?;
        if is_bengali(c) {
            if let Some(b) = self.bengali {
                return Some(b);
            }
        }
        if self.fonts[primary].has_glyph(c) {
            return Some(primary);
        }
        let candidates = self.bengali.iter().chain(self.fallbacks.iter());
        for &idx in candidates {
            if self.fonts[idx].has_glyph(c) {
                return Some(idx);
            }
        }
        Some(primary)
    }
}

fn is_bengali(c: char) -> bool {
    ('\u{0980}'..='\u{09FF}').contains(&c)
}

/// Characters that must stay in the run of the preceding character (joiners,
/// whitespace, combining marks) so shaping context is not broken.
fn sticks_to_previous_run(c: char) -> bool {
    c.is_whitespace()
        || c == '\u{200C}'
        || c == '\u{200D}'
        || ('\u{0300}'..='\u{036F}').contains(&c)
        || c == '\u{25CC}'
}

fn find_fonts_dir() -> Option<PathBuf> {
    let has_fonts = |p: &Path| p.join(REGULAR).is_file();
    if let Ok(env_dir) =
        std::env::var("KATHAMO_FONTS_DIR").or_else(|_| std::env::var("KOLPONA_FONTS_DIR"))
    {
        let p = PathBuf::from(env_dir);
        if has_fonts(&p) {
            return Some(p);
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    roots.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")));
    roots.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")));
    if let Ok(exe) = std::env::current_exe() {
        roots.extend(exe.ancestors().skip(1).map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().map(Path::to_path_buf));
    }
    for root in roots {
        for sub in ["assets/fonts", "Fonts/binaries", "fonts", "Fonts"] {
            let candidate = root.join(sub);
            if has_fonts(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Returns the lazily-initialised global font collection.
pub fn fonts() -> &'static FontSet {
    static FONTS: OnceLock<FontSet> = OnceLock::new();
    FONTS.get_or_init(FontSet::discover)
}

/// A glyph positioned relative to the text origin (pen start on the baseline), in px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedGlyph {
    pub font: u16,
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

/// Result of shaping one string at one pixel size.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextLayout {
    pub glyphs: Vec<PlacedGlyph>,
    pub advance: f32,
    /// Distance from the top of capitals to the baseline. Draw commands position text
    /// by its cap-top, so the baseline sits at `pos.y + cap_height`.
    pub cap_height: f32,
}

/// Shapes `text` at `px` (em size in pixels). Returns `None` when no outline fonts exist.
pub fn shape(text: &str, px: f32, strong: bool) -> Option<TextLayout> {
    shape_face(text, px, Face::from_strong(strong))
}

// Count both entries and retained text/glyph payload capacity. These are
// per-thread limits, not a process-wide bound or exact allocator accounting.
const LAYOUT_CACHE_LIMIT: usize = 4096;
const LAYOUT_CACHE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
struct LayoutCache {
    by_style: HashMap<(u32, Face), HashMap<String, Arc<TextLayout>>>,
    entries: usize,
    bytes: usize,
}

impl LayoutCache {
    fn get(&self, text: &str, style: (u32, Face)) -> Option<Arc<TextLayout>> {
        self.by_style.get(&style)?.get(text).cloned()
    }

    fn insert(&mut self, text: &str, style: (u32, Face), layout: Arc<TextLayout>) {
        let bytes = text.len().saturating_add(
            layout
                .glyphs
                .capacity()
                .saturating_mul(std::mem::size_of::<PlacedGlyph>()),
        );
        if bytes > LAYOUT_CACHE_BYTES {
            return;
        }
        if self.entries >= LAYOUT_CACHE_LIMIT
            || self.bytes.saturating_add(bytes) > LAYOUT_CACHE_BYTES
        {
            *self = Self::default();
        }
        self.by_style
            .entry(style)
            .or_default()
            .insert(text.to_owned(), layout);
        self.entries += 1;
        self.bytes += bytes;
    }
}

thread_local! {
    static LAYOUT_CACHE: std::cell::RefCell<LayoutCache> =
        std::cell::RefCell::new(LayoutCache::default());
}

/// Borrowed text lookup and shared immutable glyph storage on cache hits.
/// No cache borrow is held while the caller renders or measures the text.
pub(crate) fn shared_layout(text: &str, px: f32, face: Face) -> Option<Arc<TextLayout>> {
    let style = (px.to_bits(), face);
    if let Some(hit) = LAYOUT_CACHE.with_borrow(|cache| cache.get(text, style)) {
        return Some(hit);
    }
    let layout = Arc::new(shape_uncached(text, px, face)?);
    LAYOUT_CACHE.with_borrow_mut(|cache| cache.insert(text, style, Arc::clone(&layout)));
    Some(layout)
}

// Keep Bengali glyph joining and the exact previous tracking arithmetic.
pub(crate) fn effective_tracking(text: &str, tracking: f32) -> f32 {
    if tracking == 0.0 || text.chars().any(is_bengali) {
        0.0
    } else {
        tracking
    }
}

/// Like [`shape_face`], with extra letter spacing. Bengali text is never spaced.
pub fn shape_tracked(text: &str, px: f32, face: Face, tracking: f32) -> Option<TextLayout> {
    let mut layout = shape_face(text, px, face)?;
    let tracking = effective_tracking(text, tracking);
    if tracking != 0.0 {
        for (i, glyph) in layout.glyphs.iter_mut().enumerate() {
            glyph.x += tracking * i as f32;
        }
        layout.advance += tracking * layout.glyphs.len().saturating_sub(1) as f32;
    }
    Some(layout)
}

/// Width of text drawn with a given face and tracking, without copying glyphs.
pub fn measure_tracked(text: &str, px: f32, face: Face, tracking: f32) -> f32 {
    shared_layout(text, px, face)
        .map(|l| {
            let tracking = effective_tracking(text, tracking);
            if tracking == 0.0 {
                l.advance
            } else {
                l.advance + tracking * l.glyphs.len().saturating_sub(1) as f32
            }
        })
        .unwrap_or_else(|| text.chars().count() as f32 * (px * 0.55 + tracking))
}

/// The public owned result remains compatible with callers that edit glyphs.
pub fn shape_face(text: &str, px: f32, face: Face) -> Option<TextLayout> {
    shared_layout(text, px, face).map(|layout| (*layout).clone())
}

fn shape_uncached(text: &str, px: f32, face: Face) -> Option<TextLayout> {
    let set = fonts();
    let primary = set.primary(face)?;
    let mut layout = TextLayout {
        glyphs: Vec::with_capacity(text.chars().count()),
        advance: 0.0,
        cap_height: set.fonts[primary].cap_height_em * px,
    };

    // Split into font runs.
    let mut runs: Vec<(usize, usize, usize)> = Vec::new(); // (font, start, end)
    for (i, c) in text.char_indices() {
        if c == '\n' || c == '\r' {
            continue;
        }
        let font = match runs.last() {
            Some(&(f, _, _)) if sticks_to_previous_run(c) => f,
            _ => set.font_for_char(c, face)?,
        };
        let end = i + c.len_utf8();
        match runs.last_mut() {
            Some(run) if run.0 == font && run.2 == i => run.2 = end,
            _ => runs.push((font, i, end)),
        }
    }

    let mut pen = 0.0f32;
    for (font_idx, start, end) in runs {
        let font = &set.fonts[font_idx];
        let scale = px / font.units_per_em;
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(&text[start..end]);
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(&font.shaper, &[], buffer);
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            layout.glyphs.push(PlacedGlyph {
                font: font_idx as u16,
                id: info.glyph_id as u16,
                x: pen + pos.x_offset as f32 * scale,
                y: -(pos.y_offset as f32) * scale,
            });
            pen += pos.x_advance as f32 * scale;
        }
    }
    layout.advance = pen;
    Some(layout)
}

/// Measures the advance width of `text` at `px`. Falls back to a monospace estimate.
pub fn measure(text: &str, px: f32, strong: bool) -> f32 {
    measure_face(text, px, Face::from_strong(strong))
}

/// Measures with an explicit typeface role.
pub fn measure_face(text: &str, px: f32, face: Face) -> f32 {
    shared_layout(text, px, face)
        .map(|l| l.advance)
        .unwrap_or_else(|| text.chars().count() as f32 * px * 0.55)
}

/// Shortens `text` with a trailing ellipsis so it fits in `max_width`; unchanged if it fits.
/// Cuts at char boundaries (binary search, so about log2(len) measurements).
pub fn fit(text: &str, px: f32, strong: bool, max_width: f32) -> String {
    if measure(text, px, strong) <= max_width {
        return text.to_string();
    }
    let budget = max_width - measure("…", px, strong);
    let mut cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    cuts.push(text.len());
    let (mut lo, mut hi) = (0, cuts.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(&text[..cuts[mid]], px, strong) <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        return String::new();
    }
    format!("{}…", text[..cuts[lo]].trim_end())
}

/// Cache key for a rasterized glyph. Size is quantized to 1/4 px.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font: u16,
    pub id: u16,
    pub size_q: u32,
}

impl GlyphKey {
    pub fn new(font: u16, id: u16, px: f32) -> Self {
        Self {
            font,
            id,
            size_q: (px * 4.0).round().max(1.0) as u32,
        }
    }

    pub fn px(&self) -> f32 {
        self.size_q as f32 / 4.0
    }
}

/// Rasterizes one glyph from its TrueType outline. Returns `None` for blank glyphs (spaces).
pub fn rasterize_glyph(key: GlyphKey) -> Option<Mask> {
    let set = fonts();
    let font = set.fonts.get(key.font as usize)?;
    let scale = PxScale::from(key.px() * font.em_to_px_scale);
    let glyph = GlyphId(key.id).with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
    let outlined = font.outlines.outline_glyph(glyph)?;
    let bounds = outlined.px_bounds();
    let width = (bounds.max.x - bounds.min.x).max(0.0) as u32;
    let height = (bounds.max.y - bounds.min.y).max(0.0) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    let len = (width as usize).checked_mul(height as usize)?;
    // UI glyphs are bounded to a practical raster size before allocation.
    if width > 4096 || height > 4096 || len > 4 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u8; len];
    outlined.draw(|x, y, c| {
        if x < width && y < height {
            data[(y * width + x) as usize] = (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    Some(Mask {
        width,
        height,
        left: bounds.min.x as i32,
        top: bounds.min.y as i32,
        data,
    })
}

/// Bounded shared cache for raster masks, including negative cache entries.
/// Bulk reset keeps bookkeeping compact and avoids a per-entry linked list.
pub(crate) struct MaskCache<K> {
    map: HashMap<K, Option<Arc<Mask>>>,
    bytes: usize,
}

impl<K> Default for MaskCache<K> {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            bytes: 0,
        }
    }
}

impl<K: Eq + std::hash::Hash> MaskCache<K> {
    const MAX_BYTES: usize = 8 * 1024 * 1024;
    const MAX_ENTRIES: usize = 4096;

    pub(crate) fn get(&self, key: &K) -> Option<&Option<Arc<Mask>>> {
        self.map.get(key)
    }
    pub(crate) fn insert(&mut self, key: K, mask: Option<Arc<Mask>>) {
        let size = mask.as_ref().map_or(0, |m| m.data.capacity());
        if size > Self::MAX_BYTES {
            return;
        }
        if let Some(old) = self.map.remove(&key) {
            self.bytes -= old.as_ref().map_or(0, |m| m.data.capacity());
        }
        if self.map.len() >= Self::MAX_ENTRIES || self.bytes > Self::MAX_BYTES - size {
            self.clear();
        }
        self.bytes += size;
        self.map.insert(key, mask);
    }
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }
}

/// Memoizing glyph rasterizer used by the CPU backend (the GPU backend caches in its atlas).
#[derive(Default)]
pub struct GlyphCache {
    masks: MaskCache<GlyphKey>,
}

impl GlyphCache {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn get(&mut self, key: GlyphKey) -> Option<Arc<Mask>> {
        if let Some(hit) = self.masks.get(&key) {
            return hit.clone();
        }
        let mask = rasterize_glyph(key).map(Arc::new);
        self.masks.insert(key, mask.clone());
        mask
    }
    pub fn len(&self) -> usize {
        self.masks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn clear(&mut self) {
        self.masks.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_cache_bounds_negative_entries_and_payload() {
        let mut cache = MaskCache::<u32>::default();
        for key in 0..4097 {
            cache.insert(key, None);
        }
        assert_eq!(cache.len(), 1);
        let mask = Arc::new(Mask {
            width: 2048,
            height: 2048,
            left: 0,
            top: 0,
            data: vec![0; 4 * 1024 * 1024],
        });
        cache.insert(5000, Some(mask.clone()));
        cache.insert(5001, Some(mask.clone()));
        assert_eq!(cache.bytes, 8 * 1024 * 1024);
        cache.insert(5002, Some(mask.clone()));
        assert_eq!(cache.len(), 1);
        assert!(Arc::ptr_eq(
            cache.get(&5002).unwrap().as_ref().unwrap(),
            &mask
        ));
        cache.clear();
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn shared_cache_reuses_glyphs_and_separates_styles() {
        let a = shared_layout("Cache বাংলা", 14.0, Face::Regular).unwrap();
        let b = shared_layout("Cache বাংলা", 14.0, Face::Regular).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        let c = shared_layout("Cache বাংলা", 15.0, Face::Regular).unwrap();
        assert!(!Arc::ptr_eq(&a, &c));
        let d = shared_layout("Cache বাংলা", 14.0, Face::Bold).unwrap();
        assert!(!Arc::ptr_eq(&a, &d));
        let mut owned = shape_face("Cache বাংলা", 14.0, Face::Regular).unwrap();
        owned.glyphs.clear();
        assert!(!b.glyphs.is_empty());
    }

    #[test]
    fn cache_budget_rejects_oversized_payloads_and_evicts() {
        let mut cache = LayoutCache::default();
        let style = (14.0_f32.to_bits(), Face::Regular);
        let layout = Arc::new(TextLayout::default());
        let oversized = "x".repeat(LAYOUT_CACHE_BYTES + 1);
        cache.insert(&oversized, style, Arc::clone(&layout));
        assert_eq!(cache.entries, 0);
        let near_limit = "x".repeat(LAYOUT_CACHE_BYTES);
        cache.insert(&near_limit, style, Arc::clone(&layout));
        assert_eq!(cache.bytes, LAYOUT_CACHE_BYTES);
        cache.insert("next", style, Arc::clone(&layout));
        assert_eq!(cache.entries, 1);
        assert_eq!(cache.bytes, 4);
        assert!(cache.get(&near_limit, style).is_none());
        assert!(Arc::ptr_eq(&cache.get("next", style).unwrap(), &layout));
    }

    #[test]
    fn tracked_measurement_matches_owned_shaping() {
        for sample in ["Hello", "বাংলা", "Mixed বাংলা", ""] {
            for tracking in [0.0, 1.5, -0.25] {
                let owned = shape_tracked(sample, 14.0, Face::Regular, tracking).unwrap();
                assert_eq!(
                    measure_tracked(sample, 14.0, Face::Regular, tracking),
                    owned.advance
                );
            }
        }
    }

    #[test]
    fn fit_adds_ellipsis_only_when_text_overflows() {
        assert_eq!(fit("Scale", 12.0, false, 500.0), "Scale");
        let cut = fit("Rotation (Pitch, Yaw)", 12.0, false, 70.0);
        assert!(cut.ends_with('…'), "{cut}");
        assert!(measure(&cut, 12.0, false) <= 70.0, "{cut} too wide");
        assert_eq!(fit("Anything", 12.0, false, 1.0), "");
    }

    #[test]
    fn real_fonts_are_discovered_from_shared_collection() {
        let set = fonts();
        assert!(
            set.is_available(),
            "Inter must be found in Fonts/binaries (dir: {:?})",
            set.source_dir
        );
        assert!(set.bengali.is_some(), "Noto Sans Bengali must load");
    }

    #[test]
    fn heavier_faces_load_their_own_fonts() {
        let set = fonts();
        let name = |face: Face| set.primary(face).map(|i| set.fonts[i].file_name.clone());
        assert_eq!(name(Face::Medium).as_deref(), Some(MEDIUM));
        assert_eq!(name(Face::Bold).as_deref(), Some(BOLD));
        assert_eq!(name(Face::Display).as_deref(), Some(DISPLAY));
        // Heavier weights are wider for the same text.
        let w = |face| measure_face("Harbor Lights", 14.0, face);
        assert!(w(Face::Regular) < w(Face::Medium) && w(Face::Medium) < w(Face::Bold));
    }

    #[test]
    fn tracking_adds_space_between_glyphs_but_never_inside_bengali() {
        let plain = measure_face("SELECTED", 11.0, Face::Strong);
        let spaced = measure_tracked("SELECTED", 11.0, Face::Strong, 1.5);
        assert!(
            (spaced - plain - 1.5 * 7.0).abs() < 0.01,
            "{plain} -> {spaced}"
        );
        let bengali = "চলপো";
        assert_eq!(
            measure_tracked(bengali, 14.0, Face::Regular, 2.0),
            measure_face(bengali, 14.0, Face::Regular)
        );
    }

    #[test]
    fn latin_text_shapes_with_kerning_and_real_advances() {
        let layout = shape("Kolpona Studio", 14.0, false).expect("fonts available");
        assert_eq!(layout.glyphs.len(), 14);
        assert!(layout.advance > 60.0 && layout.advance < 140.0);
        // Proportional font: 'i' narrower than 'o'.
        let narrow = measure("iiii", 14.0, false);
        let wide = measure("oooo", 14.0, false);
        assert!(narrow < wide);
    }

    #[test]
    fn bengali_conjuncts_are_shaped_not_mapped_one_to_one() {
        // "কল্পনা" = ক ল ্ প ন া (6 code points). ল্প forms a conjunct, so a correct
        // shaper produces fewer glyphs than code points, all from the Bengali font.
        let text = "কল্পনা";
        let layout = shape(text, 20.0, false).expect("fonts available");
        let bengali = fonts().bengali.unwrap() as u16;
        assert!(layout.glyphs.iter().all(|g| g.font == bengali));
        assert!(layout.glyphs.iter().all(|g| g.id != 0), "no .notdef boxes");
        // OpenType Indic GPOS/GSUB positions subjoined consonant (প) below the base (ল) with non-zero y offset
        assert!(
            layout.glyphs.iter().any(|g| g.y.abs() > 0.5),
            "expected OpenType subjoined glyph positioning"
        );
        assert!(layout.advance > 40.0, "text advance must be positive");
    }

    #[test]
    fn mixed_script_text_uses_font_fallback_runs() {
        let layout = shape("Chobi (ছবি)", 16.0, true).expect("fonts available");
        let fonts_used: std::collections::HashSet<u16> =
            layout.glyphs.iter().map(|g| g.font).collect();
        assert!(fonts_used.len() >= 2, "Latin and Bengali runs expected");
    }

    #[test]
    fn glyphs_rasterize_to_antialiased_coverage() {
        let layout = shape("A", 32.0, false).unwrap();
        let g = layout.glyphs[0];
        let mask = rasterize_glyph(GlyphKey::new(g.font, g.id, 32.0)).unwrap();
        assert!(mask.width > 10 && mask.height > 15);
        assert!(mask.top < 0, "glyph sits above the baseline");
        let partial = mask.data.iter().filter(|&&c| c > 0 && c < 255).count();
        assert!(partial > 0, "edges must be anti-aliased");
    }
}
