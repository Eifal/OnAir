//! Rasterize an SVG icon into the square, premultiplied BGRA bitmap used by
//! the OnAir overlay. Shared by `onair` (live overlay) and `onair-settings`
//! (appearance preview) so both show exactly the same icon.

use std::path::Path;

use resvg::{tiny_skia, usvg};

/// A square, top-down, premultiplied BGRA bitmap (`0xAARRGGBB`), matching the
/// pixel format of `onair::render`. Pixels outside the fitted icon are zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedSvg {
    pub size: u32,
    pub pixels: Vec<u32>,
}

/// Parse and rasterize an SVG file. Relative paths/images inside the SVG are
/// resolved against the file's own directory.
pub fn render_svg_file(path: &Path, size: u32) -> Result<RenderedSvg, String> {
    let data = std::fs::read(path).map_err(|err| format!("Couldn't read SVG: {err}"))?;
    render_svg_bytes(&data, size, path.parent())
}

/// Parse and rasterize SVG bytes. `base_dir` is used for relative image links.
pub fn render_svg_bytes(
    data: &[u8],
    size: u32,
    base_dir: Option<&Path>,
) -> Result<RenderedSvg, String> {
    let size = size.clamp(1, 512);
    let options = usvg::Options {
        resources_dir: base_dir.map(|p| p.to_path_buf()),
        ..Default::default()
    };
    let tree =
        usvg::Tree::from_data(data, &options).map_err(|err| format!("Invalid SVG: {err}"))?;

    let svg_w = tree.size().width();
    let svg_h = tree.size().height();
    if !svg_w.is_finite() || !svg_h.is_finite() || svg_w <= 0.0 || svg_h <= 0.0 {
        return Err("SVG has no usable size.".into());
    }

    // Fit the icon inside the middle ~78% of the square, preserving aspect.
    let box_size = size as f32 * 0.78;
    let scale = (box_size / svg_w).min(box_size / svg_h);
    let tx = (size as f32 - svg_w * scale) * 0.5;
    let ty = (size as f32 - svg_h * scale) * 0.5;
    let transform = tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty);

    let mut pixmap =
        tiny_skia::Pixmap::new(size, size).ok_or_else(|| "SVG bitmap is too large.".to_string())?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let src = pixmap.data();
    let mut pixels = Vec::with_capacity((size as usize) * (size as usize));
    for rgba in src.chunks_exact(4) {
        // tiny-skia stores premultiplied RGBA8; repack as 0xAARRGGBB.
        pixels.push(
            ((rgba[3] as u32) << 24)
                | ((rgba[0] as u32) << 16)
                | ((rgba[1] as u32) << 8)
                | (rgba[2] as u32),
        );
    }
    Ok(RenderedSvg { size, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: &[u8] = br##"
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <circle cx="50" cy="50" r="40" fill="#3366CC"/>
        </svg>
    "##;

    #[test]
    fn rasterizes_into_a_square_with_transparent_margins() {
        let icon = render_svg_bytes(ICON, 64, None).unwrap();
        assert_eq!(icon.size, 64);
        assert_eq!(icon.pixels.len(), 64 * 64);
        let at = |x: usize, y: usize| icon.pixels[y * 64 + x];
        let alpha = |x, y| (at(x, y) >> 24) as u8;
        // Centre is opaque blue, corners stay transparent.
        assert_eq!(alpha(32, 32), 255);
        assert_eq!(at(32, 32) & 0xFF, 0xCC);
        assert_eq!((at(32, 32) >> 8) & 0xFF, 0x66);
        assert_eq!(alpha(0, 0), 0);
        // Circle fits inside the 78% box, so its top stays below y=7.
        assert_eq!(alpha(32, 4), 0);
        assert_eq!(alpha(32, 12), 255);
    }

    #[test]
    fn rejects_broken_svg_and_zero_size() {
        assert!(render_svg_bytes(b"not svg", 48, None).is_err());
        let empty =
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0" viewBox="0 0 0 0"/>"#;
        assert!(render_svg_bytes(empty, 48, None).is_err());
    }
}
