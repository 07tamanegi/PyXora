//! Fonts and text layout (spec §11.2 Font, §12.2 UI).
//!
//! * **Built-in pixel font** (`Font::bitmap`): the public-domain 8x8 font from `font8x8`; ASCII, Latin-1,
//!   Greek, box/block drawing and Hiragana. Monospace, scales to any size, needs no files.
//! * **TrueType / OpenType** (`Font::from_file`): rasterised on demand with `fontdue` into a glyph
//!   atlas. No shaping: no ligatures, no right-to-left, no combining marks.
//!
//! Each font owns an atlas texture. A TrueType atlas gets a *new* immutable `TextureAsset` whenever
//! glyphs were added (old versions stay alive while draw commands still reference them), so the
//! renderer needs no texture-update path. Growth is geometric (256 -> 4096), so uploads are rare.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use font8x8::{
    FontUnicode, BASIC_UNICODE, BLOCK_UNICODE, BOX_UNICODE, GREEK_UNICODE, HIRAGANA_UNICODE,
    LATIN_UNICODE, MISC_UNICODE,
};
use thiserror::Error;

use crate::assets::{Filter, Region, TextureAsset};

#[derive(Debug, Error)]
pub enum TextError {
    #[error("font file not found: {0}")]
    NotFound(String),
    #[error("could not read font {path}: {reason}")]
    Read { path: String, reason: String },
    #[error("invalid font data: {0}")]
    Parse(String),
    #[error("the glyph atlas is full: this text needs more glyphs at once than fit in a 4096x4096 atlas")]
    AtlasFull,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutOptions {
    /// Wrap lines wider than this (at spaces; over-long words are split).
    pub max_width: Option<f32>,
    pub align: Align,
    /// Multiplier on the font's natural line height.
    pub line_spacing: f32,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self { max_width: None, align: Align::Left, line_spacing: 1.0 }
    }
}

/// One positioned glyph, relative to the top-left of the text block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Region of the atlas texture (pixels).
    pub region: Region,
}

#[derive(Debug, Clone)]
pub struct TextLayout {
    pub glyphs: Vec<Glyph>,
    /// Width of the widest line (or `max_width` when wrapping / aligning needs the full block).
    pub width: f32,
    pub height: f32,
    pub lines: usize,
}

pub struct Font {
    kind: Kind,
}

enum Kind {
    Bitmap(Bitmap),
    Ttf(Mutex<Ttf>),
}

// ---- built-in bitmap font ---------------------------------------------------------------------

const CELL: u32 = 10; // 8x8 glyph + 1 px transparent padding on every side
const BITMAP_COLUMNS: u32 = 32;

struct Bitmap {
    atlas: Arc<TextureAsset>,
    regions: HashMap<char, Region>,
}

fn bitmap_glyphs() -> Vec<(char, [u8; 8])> {
    let mut map: HashMap<char, [u8; 8]> = HashMap::new();
    let sets: [&[FontUnicode]; 7] =
        [&BASIC_UNICODE, &LATIN_UNICODE, &GREEK_UNICODE, &BLOCK_UNICODE, &BOX_UNICODE, &HIRAGANA_UNICODE, &MISC_UNICODE];
    for set in sets {
        for u in set {
            map.entry(u.0).or_insert(u.1);
        }
    }
    // Control characters have no picture; whitespace is handled by layout.
    let mut v: Vec<_> = map.into_iter().filter(|(c, _)| !c.is_control()).collect();
    v.sort_by_key(|(c, _)| *c);
    v
}

impl Bitmap {
    fn build() -> Self {
        let glyphs = bitmap_glyphs();
        let rows = (glyphs.len() as u32).div_ceil(BITMAP_COLUMNS);
        let (w, h) = (BITMAP_COLUMNS * CELL, rows * CELL);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mut regions = HashMap::with_capacity(glyphs.len());
        for (i, (ch, rowbits)) in glyphs.iter().enumerate() {
            let (cx, cy) = ((i as u32 % BITMAP_COLUMNS) * CELL + 1, (i as u32 / BITMAP_COLUMNS) * CELL + 1);
            for (y, bits) in rowbits.iter().enumerate() {
                for x in 0..8u32 {
                    if bits & (1 << x) != 0 {
                        // bit 0 is the leftmost pixel (font8x8 convention)
                        let o = (((cy + y as u32) * w + cx + x) * 4) as usize;
                        pixels[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
            regions.insert(*ch, (cx as f32, cy as f32, 8.0, 8.0));
        }
        let atlas = TextureAsset::from_rgba(w, h, pixels, Filter::Nearest).expect("valid atlas");
        Self { atlas, regions }
    }
}

static BITMAP_FONT: LazyLock<Arc<Font>> = LazyLock::new(|| Arc::new(Font { kind: Kind::Bitmap(Bitmap::build()) }));

// ---- TrueType -----------------------------------------------------------------------------------

const INITIAL_ATLAS: u32 = 256;
const MAX_ATLAS: u32 = 4096;
const PAD: u32 = 1;

struct Atlas {
    w: u32,
    h: u32,
    max: u32,
    pixels: Vec<u8>,
    cursor: (u32, u32),
    row_height: u32,
    dirty: bool,
    texture: Option<Arc<TextureAsset>>,
}

impl Atlas {
    fn new(initial: u32, max: u32) -> Self {
        Self {
            w: initial,
            h: initial,
            max,
            pixels: vec![0; (initial * initial * 4) as usize],
            cursor: (0, 0),
            row_height: 0,
            dirty: true,
            texture: None,
        }
    }

    /// Reserve a `gw x gh` rectangle (plus padding). Shelf packing.
    fn alloc(&mut self, gw: u32, gh: u32) -> Option<(u32, u32)> {
        let (pw, ph) = (gw + 2 * PAD, gh + 2 * PAD);
        if pw > self.w || ph > self.h {
            return None;
        }
        if self.cursor.0 + pw > self.w {
            self.cursor = (0, self.cursor.1 + self.row_height);
            self.row_height = 0;
        }
        if self.cursor.1 + ph > self.h {
            return None;
        }
        let at = (self.cursor.0 + PAD, self.cursor.1 + PAD);
        self.cursor.0 += pw;
        self.row_height = self.row_height.max(ph);
        Some(at)
    }

    /// Double the atlas (existing rectangles keep their pixel positions).
    fn grow(&mut self) -> bool {
        if self.w >= self.max {
            return false;
        }
        let (nw, nh) = ((self.w * 2).min(self.max), (self.h * 2).min(self.max));
        let mut np = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..self.h {
            let (src, dst) = ((y * self.w * 4) as usize, (y * nw * 4) as usize);
            np[dst..dst + (self.w * 4) as usize].copy_from_slice(&self.pixels[src..src + (self.w * 4) as usize]);
        }
        self.pixels = np;
        self.w = nw;
        self.h = nh;
        self.dirty = true;
        true
    }

    fn clear(&mut self) {
        self.pixels.fill(0);
        self.cursor = (0, 0);
        self.row_height = 0;
        self.dirty = true;
    }

    fn blit(&mut self, at: (u32, u32), w: u32, h: u32, coverage: &[u8]) {
        for y in 0..h {
            for x in 0..w {
                let o = (((at.1 + y) * self.w + at.0 + x) * 4) as usize;
                self.pixels[o..o + 4].copy_from_slice(&[255, 255, 255, coverage[(y * w + x) as usize]]);
            }
        }
        self.dirty = true;
    }

    fn texture(&mut self) -> Arc<TextureAsset> {
        if self.dirty || self.texture.is_none() {
            self.texture = Some(TextureAsset::from_rgba(self.w, self.h, self.pixels.clone(), Filter::Linear).expect("valid atlas"));
            self.dirty = false;
        }
        self.texture.clone().expect("just built")
    }
}

#[derive(Clone, Copy)]
struct Entry {
    /// `None` for glyphs without a picture (space).
    region: Option<Region>,
    xmin: f32,
    ymin: f32,
    w: f32,
    h: f32,
}

struct Ttf {
    font: fontdue::Font,
    atlas: Atlas,
    cache: HashMap<(char, u32), Entry>,
}

/// Sizes are quantised to quarter pixels so near-identical sizes share glyphs.
fn size_key(size: f32) -> u32 {
    (size.max(1.0) * 4.0).round() as u32
}

fn quantised(size: f32) -> f32 {
    size_key(size) as f32 / 4.0
}

impl Ttf {
    fn ensure_one(&mut self, ch: char, size: f32) -> Result<(), TextError> {
        let key = (ch, size_key(size));
        if self.cache.contains_key(&key) {
            return Ok(());
        }
        let (m, coverage) = self.font.rasterize(ch, quantised(size));
        let (w, h) = (m.width as u32, m.height as u32);
        let entry = if w == 0 || h == 0 {
            Entry { region: None, xmin: m.xmin as f32, ymin: m.ymin as f32, w: 0.0, h: 0.0 }
        } else {
            let at = loop {
                if let Some(at) = self.atlas.alloc(w, h) {
                    break at;
                }
                if !self.atlas.grow() {
                    return Err(TextError::AtlasFull);
                }
            };
            self.atlas.blit(at, w, h, &coverage);
            Entry { region: Some((at.0 as f32, at.1 as f32, w as f32, h as f32)), xmin: m.xmin as f32, ymin: m.ymin as f32, w: w as f32, h: h as f32 }
        };
        self.cache.insert(key, entry);
        Ok(())
    }

    /// Make sure every glyph of `chars` is cached. If the atlas is at its maximum and full, it is
    /// flushed once and the whole set is rebuilt (earlier draw commands keep their old atlas version).
    fn ensure_all(&mut self, chars: &[char], size: f32) -> Result<(), TextError> {
        for attempt in 0..2 {
            let mut full = false;
            for &ch in chars {
                match self.ensure_one(ch, size) {
                    Ok(()) => {}
                    Err(TextError::AtlasFull) => {
                        full = true;
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
            if !full {
                return Ok(());
            }
            if attempt == 1 {
                return Err(TextError::AtlasFull);
            }
            self.atlas.clear();
            self.cache.clear();
        }
        Err(TextError::AtlasFull)
    }
}

// ---- layout -------------------------------------------------------------------------------------

struct Metrics<'a> {
    advance: &'a dyn Fn(char) -> f32,
    kern: &'a dyn Fn(char, char) -> f32,
}

impl Metrics<'_> {
    fn line_width(&self, chars: &[char]) -> f32 {
        let mut w = 0.0;
        let mut prev: Option<char> = None;
        for &c in chars {
            if let Some(p) = prev {
                w += (self.kern)(p, c);
            }
            w += (self.advance)(c);
            prev = Some(c);
        }
        w
    }
}

/// Split text into lines: hard breaks at `\n`, soft breaks (word wrap) when `max_width` is set.
fn break_lines(text: &str, max_width: Option<f32>, m: &Metrics<'_>) -> Vec<Vec<char>> {
    let text = text.replace('\r', "").replace('\t', "    ");
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let chars: Vec<char> = para.chars().collect();
        let Some(limit) = max_width else {
            lines.push(chars);
            continue;
        };
        let mut start = 0;
        while start < chars.len() {
            // longest prefix [start, end) that fits (at least one char)
            let mut end = start;
            let mut last_space: Option<usize> = None;
            while end < chars.len() {
                if m.line_width(&chars[start..=end]) > limit && end > start {
                    break;
                }
                if chars[end] == ' ' {
                    last_space = Some(end);
                }
                end += 1;
            }
            if end >= chars.len() {
                lines.push(chars[start..].to_vec());
                break;
            }
            // The character that did not fit is a space: the line before it fits exactly.
            if chars[end] == ' ' {
                lines.push(chars[start..end].to_vec());
                start = end + 1;
                while start < chars.len() && chars[start] == ' ' {
                    start += 1; // spaces at a soft break are dropped
                }
                continue;
            }
            // Otherwise break at the last space inside the line, else inside the word.
            match last_space.filter(|&s| s > start) {
                Some(s) => {
                    lines.push(chars[start..s].to_vec());
                    start = s + 1;
                    while start < chars.len() && chars[start] == ' ' {
                        start += 1; // spaces at a soft break are dropped
                    }
                }
                None => {
                    lines.push(chars[start..end].to_vec());
                    start = end;
                }
            }
            if start >= chars.len() {
                break;
            }
        }
        if chars.is_empty() {
            lines.push(Vec::new());
        }
    }
    lines
}

impl Font {
    /// The built-in 8x8 pixel font (shared).
    pub fn bitmap() -> Arc<Font> {
        BITMAP_FONT.clone()
    }

    pub fn from_bytes(data: &[u8]) -> Result<Arc<Font>, TextError> {
        let font = fontdue::Font::from_bytes(data, fontdue::FontSettings::default()).map_err(|e| TextError::Parse(e.to_string()))?;
        Ok(Arc::new(Font { kind: Kind::Ttf(Mutex::new(Ttf { font, atlas: Atlas::new(INITIAL_ATLAS, MAX_ATLAS), cache: HashMap::new() })) }))
    }

    pub fn from_file(path: &str) -> Result<Arc<Font>, TextError> {
        let data = std::fs::read(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => TextError::NotFound(path.to_owned()),
            _ => TextError::Read { path: path.to_owned(), reason: e.to_string() },
        })?;
        Self::from_bytes(&data)
    }

    pub fn is_bitmap(&self) -> bool {
        matches!(self.kind, Kind::Bitmap(_))
    }

    /// Whether the font has a picture for `ch` (spaces count as supported).
    pub fn has_glyph(&self, ch: char) -> bool {
        if ch == ' ' {
            return true;
        }
        match &self.kind {
            Kind::Bitmap(b) => b.regions.contains_key(&ch),
            Kind::Ttf(t) => t.lock().unwrap_or_else(|e| e.into_inner()).font.lookup_glyph_index(ch) != 0,
        }
    }

    pub fn line_height(&self, size: f32) -> f32 {
        match &self.kind {
            Kind::Bitmap(_) => size * 1.25,
            Kind::Ttf(t) => {
                let t = t.lock().unwrap_or_else(|e| e.into_inner());
                t.font.horizontal_line_metrics(quantised(size)).map_or(size * 1.2, |m| m.new_line_size)
            }
        }
    }

    /// Width/height of `text` without rasterising anything.
    pub fn measure(&self, text: &str, size: f32, opts: &LayoutOptions) -> (f32, f32) {
        let l = self.layout_impl(text, size, opts, false).expect("measuring never fails");
        (l.width, l.height)
    }

    /// Position every glyph of `text` and return the atlas texture the regions refer to.
    pub fn layout(&self, text: &str, size: f32, opts: &LayoutOptions) -> Result<(TextLayout, Arc<TextureAsset>), TextError> {
        let l = self.layout_impl(text, size, opts, true)?;
        let atlas = match &self.kind {
            Kind::Bitmap(b) => b.atlas.clone(),
            Kind::Ttf(t) => t.lock().unwrap_or_else(|e| e.into_inner()).atlas.texture(),
        };
        Ok((l, atlas))
    }

    fn layout_impl(&self, text: &str, size: f32, opts: &LayoutOptions, want_glyphs: bool) -> Result<TextLayout, TextError> {
        let size = size.max(1.0);
        match &self.kind {
            Kind::Bitmap(b) => {
                let adv = |_: char| size;
                let kern = |_: char, _: char| 0.0;
                let m = Metrics { advance: &adv, kern: &kern };
                let lh = size * 1.25 * opts.line_spacing;
                Ok(self.place(text, opts, &m, lh, want_glyphs, |ch, pen, top| {
                    let region = b.regions.get(&ch).or_else(|| b.regions.get(&'?'))?;
                    Some(Glyph { ch, x: pen, y: top, w: size, h: size, region: *region })
                }))
            }
            Kind::Ttf(t) => {
                let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
                let q = quantised(size);
                if want_glyphs {
                    let mut chars: Vec<char> = text.chars().filter(|c| !c.is_control() && *c != ' ').collect();
                    chars.sort_unstable();
                    chars.dedup();
                    t.ensure_all(&chars, size)?;
                }
                let line_metrics = t.font.horizontal_line_metrics(q);
                let (ascent, natural) = line_metrics.map_or((q * 0.8, q * 1.2), |m| (m.ascent, m.new_line_size));
                let lh = natural * opts.line_spacing;
                let font = &t.font;
                let adv = |c: char| font.metrics(c, q).advance_width;
                let kern = |a: char, b: char| font.horizontal_kern(a, b, q).unwrap_or(0.0);
                let m = Metrics { advance: &adv, kern: &kern };
                let cache = &t.cache;
                Ok(self.place(text, opts, &m, lh, want_glyphs, |ch, pen, top| {
                    let e = cache.get(&(ch, size_key(size)))?;
                    let region = e.region?;
                    Some(Glyph {
                        ch,
                        x: (pen + e.xmin).round(),
                        y: (top + ascent - e.ymin - e.h).round(),
                        w: e.w,
                        h: e.h,
                        region,
                    })
                }))
            }
        }
    }

    /// Shared line placement: wrapping, alignment and glyph positions.
    fn place(
        &self,
        text: &str,
        opts: &LayoutOptions,
        m: &Metrics<'_>,
        line_height: f32,
        want_glyphs: bool,
        glyph_at: impl Fn(char, f32, f32) -> Option<Glyph>,
    ) -> TextLayout {
        let lines = break_lines(text, opts.max_width, m);
        let widths: Vec<f32> = lines.iter().map(|l| m.line_width(l)).collect();
        let widest = widths.iter().copied().fold(0.0, f32::max);
        let block = opts.max_width.map_or(widest, |w| w.max(widest));
        let mut glyphs = Vec::new();
        if want_glyphs {
            for (i, line) in lines.iter().enumerate() {
                let offset = match opts.align {
                    Align::Left => 0.0,
                    Align::Center => (block - widths[i]) / 2.0,
                    Align::Right => block - widths[i],
                };
                let top = i as f32 * line_height;
                let mut pen = offset;
                let mut prev: Option<char> = None;
                for &ch in line {
                    if let Some(p) = prev {
                        pen += (m.kern)(p, ch);
                    }
                    if ch != ' ' && !ch.is_control() {
                        if let Some(g) = glyph_at(ch, pen, top) {
                            glyphs.push(g);
                        }
                    }
                    pen += (m.advance)(ch);
                    prev = Some(ch);
                }
            }
        }
        TextLayout { glyphs, width: block, height: lines.len() as f32 * line_height, lines: lines.len() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use font8x8::{UnicodeFonts, BASIC_FONTS};

    fn opts() -> LayoutOptions {
        LayoutOptions::default()
    }

    // ---- bitmap font -------------------------------------------------------------------------

    #[test]
    fn glyph_data_uses_bit_zero_as_the_leftmost_pixel() {
        // '-' in font8x8 is a horizontal bar of 6 pixels starting at the left edge, on row 3.
        let rows = BASIC_FONTS.get('-').unwrap();
        assert_eq!(rows[3] & 0x3F, 0x3F, "six leftmost pixels set");
        assert_eq!(rows[3] & 0xC0, 0);
        assert!(rows.iter().enumerate().all(|(y, r)| y == 3 || *r == 0));
        // and the atlas must reproduce it
        let f = Font::bitmap();
        let (l, atlas) = f.layout("-", 8.0, &opts()).unwrap();
        let (rx, ry, _, _) = l.glyphs[0].region;
        let px = |x: u32, y: u32| atlas.rgba[(((ry as u32 + y) * atlas.width + rx as u32 + x) * 4 + 3) as usize];
        assert!((0..6).all(|x| px(x, 3) == 255) && px(6, 3) == 0 && px(0, 2) == 0 && px(0, 4) == 0);
    }

    #[test]
    fn supported_scripts() {
        let f = Font::bitmap();
        assert!(f.is_bitmap());
        for ch in ['A', 'z', '0', '~', 'é', 'ß', 'α', 'あ', 'ん', '─', '█'] {
            assert!(f.has_glyph(ch), "{ch} should be supported");
        }
        assert!(!f.has_glyph('漢') && !f.has_glyph('😀'));
        assert!(f.has_glyph(' '));
    }

    #[test]
    fn missing_glyphs_fall_back_to_a_question_mark() {
        let f = Font::bitmap();
        let (a, _) = f.layout("漢", 8.0, &opts()).unwrap();
        let (b, _) = f.layout("?", 8.0, &opts()).unwrap();
        assert_eq!(a.glyphs.len(), 1);
        assert_eq!(a.glyphs[0].region, b.glyphs[0].region);
    }

    #[test]
    fn bitmap_layout_is_monospace_and_scales() {
        let f = Font::bitmap();
        let (l, _) = f.layout("Hi!", 16.0, &opts()).unwrap();
        assert_eq!((l.width, l.height, l.lines), (48.0, 20.0, 1));
        assert_eq!(l.glyphs.iter().map(|g| g.x).collect::<Vec<_>>(), vec![0.0, 16.0, 32.0]);
        assert!(l.glyphs.iter().all(|g| g.w == 16.0 && g.h == 16.0 && g.y == 0.0));
        assert_eq!(f.measure("Hi!", 24.0, &opts()), (72.0, 30.0));
        assert_eq!(f.line_height(8.0), 10.0);
    }

    #[test]
    fn spaces_advance_but_draw_nothing_and_empty_text_is_empty() {
        let f = Font::bitmap();
        let (l, _) = f.layout("a b", 8.0, &opts()).unwrap();
        assert_eq!(l.glyphs.len(), 2);
        assert_eq!(l.glyphs[1].x, 16.0);
        let (e, _) = f.layout("", 8.0, &opts()).unwrap();
        assert_eq!((e.width, e.height, e.lines, e.glyphs.len()), (0.0, 0.0, 0, 0));
        assert_eq!(f.measure("\t", 8.0, &opts()).0, 32.0, "a tab is four spaces");
    }

    #[test]
    fn newlines_start_new_lines() {
        let f = Font::bitmap();
        let (l, _) = f.layout("ab\ncde\n\nf", 8.0, &opts()).unwrap();
        assert_eq!((l.lines, l.width, l.height), (4, 24.0, 40.0));
        let ys: Vec<f32> = l.glyphs.iter().map(|g| g.y).collect();
        assert_eq!(ys, vec![0.0, 0.0, 10.0, 10.0, 10.0, 30.0], "the empty third line has no glyphs");
        assert_eq!(f.measure("a\r\nb", 8.0, &opts()).1, 20.0, "\\r is ignored");
        let spaced = LayoutOptions { line_spacing: 2.0, ..opts() };
        assert_eq!(f.measure("a\nb", 8.0, &spaced).1, 40.0);
    }

    #[test]
    fn alignment_uses_the_widest_line_or_max_width() {
        let f = Font::bitmap();
        let center = LayoutOptions { align: Align::Center, ..opts() };
        let (l, _) = f.layout("abcd\nab", 8.0, &center).unwrap();
        // widest = 32; the second line (16 wide) is indented by 8
        let second: Vec<f32> = l.glyphs.iter().filter(|g| g.y > 0.0).map(|g| g.x).collect();
        assert_eq!(second, vec![8.0, 16.0]);
        let right = LayoutOptions { align: Align::Right, max_width: Some(100.0), ..opts() };
        let (r, _) = f.layout("ab", 8.0, &right).unwrap();
        assert_eq!(r.width, 100.0);
        assert_eq!(r.glyphs.iter().map(|g| g.x).collect::<Vec<_>>(), vec![84.0, 92.0]);
    }

    #[test]
    fn word_wrap_breaks_at_spaces_and_splits_long_words() {
        let f = Font::bitmap();
        let wrap = |t: &str, w: f32| LayoutOptions { max_width: Some(w), ..opts() }.pipe(|o| f.layout(t, 8.0, &o).unwrap().0);
        // 8 px per char: "hello world foo" at 11 chars width -> "hello world" / "foo"
        let l = wrap("hello world foo", 88.0);
        assert_eq!(l.lines, 2);
        assert_eq!(l.glyphs.iter().filter(|g| g.y > 0.0).count(), 3);
        // the space at the break is dropped, so the second line starts at x = 0
        assert_eq!(l.glyphs.iter().filter(|g| g.y > 0.0).map(|g| g.x).next(), Some(0.0));
        // a word longer than the line is split mid-word instead of overflowing
        let long = wrap("abcdefghij", 40.0);
        assert_eq!(long.lines, 2);
        assert!(long.glyphs.iter().all(|g| g.x + g.w <= 40.0));
        // nothing is lost: all letters are still drawn
        assert_eq!(long.glyphs.len(), 10);
        // a width narrower than one glyph still makes progress (one char per line)
        assert_eq!(wrap("abc", 1.0).lines, 3);
        // hard newlines survive wrapping
        assert_eq!(wrap("ab\ncd", 400.0).lines, 2);
    }

    trait Pipe: Sized {
        fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
            f(self)
        }
    }
    impl<T> Pipe for T {}

    #[test]
    fn the_bitmap_atlas_is_shared_and_stable() {
        let f = Font::bitmap();
        let (_, a) = f.layout("a", 8.0, &opts()).unwrap();
        let (_, b) = f.layout("completely different text", 20.0, &opts()).unwrap();
        assert_eq!(a.id, b.id, "one atlas texture for the whole built-in font");
        assert!(Arc::ptr_eq(&Font::bitmap(), &f));
    }

    // ---- TrueType (uses fonts installed on the machine; skipped if there are none) -----------------

    fn find_font(cjk: bool) -> Option<String> {
        let candidates: &[&str] = if cjk {
            &["/etc/alternatives/fonts-japanese-gothic.ttf", "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
              "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]
        } else {
            &["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
              "/usr/share/fonts/TTF/DejaVuSans.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf", "/etc/alternatives/fonts-japanese-gothic.ttf"]
        };
        candidates.iter().find(|p| std::path::Path::new(p).is_file()).map(|p| p.to_string())
    }

    fn ttf() -> Option<Arc<Font>> {
        match find_font(false) {
            Some(p) => Some(Font::from_file(&p).unwrap()),
            None => {
                eprintln!("no TrueType font installed: skipping");
                None
            }
        }
    }

    #[test]
    fn ttf_errors_are_specific() {
        assert!(matches!(Font::from_file("/no/such/font.ttf"), Err(TextError::NotFound(_))));
        assert!(matches!(Font::from_bytes(b"this is not a font"), Err(TextError::Parse(_))));
        let dir = std::env::temp_dir();
        assert!(matches!(Font::from_file(&dir.to_string_lossy()), Err(TextError::Read { .. })));
    }

    #[test]
    fn ttf_widths_are_proportional_and_scale_with_size() {
        let Some(f) = ttf() else { return };
        assert!(!f.is_bitmap());
        let (narrow, wide) = (f.measure("iiii", 24.0, &opts()).0, f.measure("WWWW", 24.0, &opts()).0);
        assert!(narrow < wide * 0.6, "proportional font: {narrow} vs {wide}");
        let (a, b) = (f.measure("Hello", 16.0, &opts()).0, f.measure("Hello", 32.0, &opts()).0);
        assert!((b / a - 2.0).abs() < 0.15, "doubling the size roughly doubles the width: {a} -> {b}");
        assert!(f.line_height(20.0) > 20.0 * 0.9 && f.line_height(20.0) < 20.0 * 2.0);
        assert!(f.has_glyph('A') && !f.has_glyph('\u{10FFFF}'));
    }

    #[test]
    fn ttf_glyphs_sit_on_a_shared_baseline_inside_the_block() {
        let Some(f) = ttf() else { return };
        let (l, atlas) = f.layout("Hxg,", 32.0, &opts()).unwrap();
        assert_eq!(l.glyphs.len(), 4);
        let baseline = |g: &Glyph| g.y + g.h;
        let (h, x) = (&l.glyphs[0], &l.glyphs[1]);
        assert!((baseline(h) - baseline(x)).abs() <= 1.0, "H and x share the baseline");
        assert!(h.h > x.h, "capital taller than x-height");
        assert!(l.glyphs[2].y + l.glyphs[2].h > baseline(h) + 2.0, "g descends below the baseline");
        for g in &l.glyphs {
            assert!(g.y >= -1.0 && g.y + g.h <= l.height + 1.0, "{g:?} outside the block of height {}", l.height);
            let (rx, ry, rw, rh) = g.region;
            assert!(rx + rw <= atlas.width as f32 && ry + rh <= atlas.height as f32);
        }
        assert!(l.glyphs.windows(2).all(|w| w[0].x < w[1].x), "left to right");
    }

    #[test]
    fn ttf_glyph_pixels_are_real_coverage() {
        let Some(f) = ttf() else { return };
        let (l, atlas) = f.layout("I", 40.0, &opts()).unwrap();
        let (rx, ry, rw, rh) = l.glyphs[0].region;
        let alpha = |x: u32, y: u32| atlas.rgba[(((ry as u32 + y) * atlas.width + rx as u32 + x) * 4 + 3) as usize];
        let lit = (0..rh as u32).flat_map(|y| (0..rw as u32).map(move |x| (x, y))).filter(|&(x, y)| alpha(x, y) > 128).count();
        assert!(lit > 20, "a 40px 'I' must have solid pixels");
        assert_eq!(atlas.rgba[((ry as u32 * atlas.width + rx as u32) * 4) as usize], 255, "glyph pixels are white (tinted by colour at draw time)");
    }

    #[test]
    fn ttf_atlas_only_changes_when_glyphs_are_added() {
        let Some(f) = ttf() else { return };
        let (_, a) = f.layout("abc", 20.0, &opts()).unwrap();
        let (_, b) = f.layout("abc abc cab", 20.0, &opts()).unwrap();
        assert_eq!(a.id, b.id, "no new glyphs, same texture (no re-upload)");
        let (_, c) = f.layout("abcd", 20.0, &opts()).unwrap();
        assert_ne!(a.id, c.id, "a new glyph produces a new atlas version");
        let (_, d) = f.layout("abc", 21.0, &opts()).unwrap();
        assert_ne!(c.id, d.id, "a new size needs new glyphs");
        let (_, e) = f.layout("abc", 21.1, &opts()).unwrap();
        assert_eq!(d.id, e.id, "sizes are quantised to quarter pixels and share glyphs");
    }

    #[test]
    fn ttf_atlas_grows_and_regions_never_overlap() {
        let Some(f) = ttf() else { return };
        let text: String = ('!'..='~').chain('\u{a1}'..='\u{17f}').collect();
        let mut all: Vec<Region> = Vec::new();
        let mut last_atlas = None;
        for size in [14.0, 22.0, 31.0, 48.0] {
            let (l, atlas) = f.layout(&text, size, &opts()).unwrap();
            all.extend(l.glyphs.iter().map(|g| g.region));
            last_atlas = Some(atlas);
        }
        let atlas = last_atlas.unwrap();
        assert!(atlas.width > INITIAL_ATLAS, "the atlas grew to {}", atlas.width);
        assert!(atlas.width <= MAX_ATLAS);
        all.sort_by(|a, b| a.partial_cmp(b).unwrap());
        all.dedup();
        for (i, a) in all.iter().enumerate() {
            assert!(a.0 + a.2 <= atlas.width as f32 && a.1 + a.3 <= atlas.height as f32, "{a:?} outside the atlas");
            for b in &all[i + 1..] {
                let apart = a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
                assert!(apart, "glyph regions overlap: {a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn a_full_atlas_is_flushed_or_reported_never_corrupted() {
        let Some(path) = find_font(false) else { return };
        let data = std::fs::read(path).unwrap();
        let font = fontdue::Font::from_bytes(&data[..], fontdue::FontSettings::default()).unwrap();
        // tiny atlas: 64x64, no growth
        let mut t = Ttf { font, atlas: Atlas::new(64, 64), cache: HashMap::new() };
        // 'W' at 40px alone fits; a long string of big glyphs does not -> flush, then AtlasFull
        assert!(t.ensure_all(&['W'], 40.0).is_ok());
        let many: Vec<char> = ('A'..='Z').collect();
        assert!(matches!(t.ensure_all(&many, 40.0), Err(TextError::AtlasFull)));
        // the atlas is still usable afterwards
        assert!(t.ensure_all(&['i'], 40.0).is_ok());
        // a smaller set fits after a flush caused by earlier content
        let mut t2 = Ttf { font: fontdue::Font::from_bytes(&data[..], fontdue::FontSettings::default()).unwrap(), atlas: Atlas::new(64, 64), cache: HashMap::new() };
        assert!(t2.ensure_all(&['W', 'M', 'Q'], 28.0).is_ok());
        assert!(t2.ensure_all(&['A', 'B', 'C', 'D', 'E', 'F'], 28.0).is_ok(), "flush then rebuild the needed set");
        assert!(t2.cache.keys().any(|(c, _)| *c == 'F'));
    }

    #[test]
    fn cjk_text_with_a_cjk_font() {
        let Some(path) = find_font(true) else { return };
        let f = Font::from_file(&path).unwrap();
        for ch in ['あ', '日', '本', '語'] {
            assert!(f.has_glyph(ch), "{ch}");
        }
        let (l, atlas) = f.layout("日本語", 32.0, &opts()).unwrap();
        assert_eq!(l.glyphs.len(), 3);
        assert!(l.width > 80.0 && l.width < 120.0, "CJK glyphs are about one em wide: {}", l.width);
        let (rx, ry, rw, rh) = l.glyphs[0].region;
        let lit = (0..rh as u32).flat_map(|y| (0..rw as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| atlas.rgba[(((ry as u32 + y) * atlas.width + rx as u32 + x) * 4 + 3) as usize] > 128).count();
        assert!(lit > 100, "a 32px kanji has plenty of ink, got {lit}");
    }
}
