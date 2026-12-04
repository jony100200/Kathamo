//! Full-color static vector assets for the existing CPU/GPU image pipeline.
//! Parse once; rasterize only when requested physical dimensions change.
//! Text is rendered by Kathamo's own text stack; SVG text should be outlined.
//! External and embedded image resolution is intentionally disabled.
use resvg::{tiny_skia, usvg};
use std::sync::Arc;

const MAX_SOURCE_BYTES: usize = 1024 * 1024;
const MAX_PIXELS: u64 = 4 * 1024 * 1024;

pub(crate) fn valid_raster_size(width: u32, height: u32) -> bool {
    (1..=4096).contains(&width)
        && (1..=4096).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_PIXELS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvgError {
    SourceTooLarge,
    InvalidSvg,
    InvalidSize,
    Allocation,
}
impl std::fmt::Display for SvgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SVG asset: {:?}", self)
    }
}
impl std::error::Error for SvgError {}

#[derive(Clone, Debug)]
pub struct VectorFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}
impl VectorFrame {
    pub(crate) fn from_pixmap(mut pix: tiny_skia::Pixmap) -> Self {
        // The renderer consumes straight RGBA, while the rasterizer stores premultiplied pixels.
        for pixel in pix.data_mut().as_chunks_mut::<4>().0 {
            let a = u32::from(pixel[3]);
            if a != 0 && a != 255 {
                for c in &mut pixel[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        Self {
            width: pix.width(),
            height: pix.height(),
            rgba: Arc::from(pix.take()),
        }
    }
}

/// A bounded single-resolution cache per retained asset. Drop the asset to release its cache.
/// Raster output is straight RGBA8, as expected by AppContext::set_image_rgba8.
pub struct VectorAsset {
    tree: usvg::Tree,
    cached: Option<VectorFrame>,
}
impl VectorAsset {
    pub fn parse(svg: &str) -> Result<Self, SvgError> {
        if svg.len() > MAX_SOURCE_BYTES {
            return Err(SvgError::SourceTooLarge);
        }
        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_string: Box::new(|_, _| None),
                resolve_data: Box::new(|_, _, _| None),
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(svg, &options).map_err(|_| SvgError::InvalidSvg)?;
        Ok(Self { tree, cached: None })
    }
    pub fn natural_size(&self) -> (f32, f32) {
        let s = self.tree.size();
        (s.width(), s.height())
    }
    pub fn raster(&mut self, width: u32, height: u32) -> Result<&VectorFrame, SvgError> {
        if !valid_raster_size(width, height) {
            return Err(SvgError::InvalidSize);
        }
        if self
            .cached
            .as_ref()
            .is_some_and(|c| c.width == width && c.height == height)
        {
            return self.cached.as_ref().ok_or(SvgError::Allocation);
        }
        let mut pix = tiny_skia::Pixmap::new(width, height).ok_or(SvgError::Allocation)?;
        let (w, h) = self.natural_size();
        let scale = (width as f32 / w).min(height as f32 / h);
        let tx = (width as f32 - w * scale) * 0.5;
        let ty = (height as f32 - h * scale) * 0.5;
        resvg::render(
            &self.tree,
            tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty),
            &mut pix.as_mut(),
        );
        self.cached = Some(VectorFrame::from_pixmap(pix));
        self.cached.as_ref().ok_or(SvgError::Allocation)
    }
    pub fn clear_raster(&mut self) {
        self.cached = None;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_color_alpha_and_aspect() {
        let mut a=VectorAsset::parse(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="5" height="10" fill="red" opacity="0.5"/><rect x="5" width="5" height="10" fill="blue"/></svg>"#).unwrap();
        let frame = a.raster(20, 10).unwrap().clone();
        let pixel = |x: usize, y: usize| &frame.rgba[(y * 20 + x) * 4..(y * 20 + x) * 4 + 4];
        assert_eq!(pixel(0, 5), &[0, 0, 0, 0]);
        let r = pixel(7, 5);
        assert_eq!(r[0], 255);
        assert!((127..=128).contains(&r[3]));
        assert_eq!(pixel(12, 5), &[0, 0, 255, 255]);
        assert!(Arc::ptr_eq(&frame.rgba, &a.raster(20, 10).unwrap().rgba));
        assert!(!Arc::ptr_eq(&frame.rgba, &a.raster(10, 10).unwrap().rgba));
    }
    #[test]
    fn bounds_and_invalid_source() {
        assert!(VectorAsset::parse("not svg").is_err());
        let mut a =
            VectorAsset::parse(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#)
                .unwrap();
        assert!(matches!(a.raster(4096, 4096), Err(SvgError::InvalidSize)));
        assert!(matches!(a.raster(0, 1), Err(SvgError::InvalidSize)));
    }
    #[test]
    fn gradient_and_clip_are_rendered() {
        let mut a=VectorAsset::parse(r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><defs><linearGradient id="g"><stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><clipPath id="c"><rect width="28" height="16"/></clipPath></defs><rect width="32" height="16" fill="url(#g)" clip-path="url(#c)"/></svg>"##).unwrap();
        let f = a.raster(32, 16).unwrap();
        assert!(f.rgba[0] > f.rgba[2]);
        assert!(f.rgba[25 * 4 + 2] > f.rgba[25 * 4]);
        assert_eq!(f.rgba[31 * 4 + 3], 0);
    }
}
