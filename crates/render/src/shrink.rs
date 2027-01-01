//! Smaller copies of pictures. [`triangle`] gives the same bytes as `image::imageops::resize` with
//! `FilterType::Triangle`, which walks the picture by columns, one pixel at a time: in a slide with
//! photos that took longer than decoding and drawing them. Here it is done row by row, and without a
//! copy of the picture in floating point.

use image::{ImageBuffer, Pixel};

/// The source pixels that make up one of the result, and how much each counts.
struct Taps {
    first: usize,
    weights: Vec<f32>,
}

fn taps(from: u32, to: u32) -> Vec<Taps> {
    let ratio = from as f32 / to as f32;
    let scale = ratio.max(1.0);
    (0..to)
        .map(|out| {
            let center = (out as f32 + 0.5) * ratio;
            let first = ((center - scale).floor() as i64).clamp(0, from as i64 - 1);
            let end = ((center + scale).ceil() as i64).clamp(first + 1, from as i64);
            let center = center - 0.5;
            let weight = |i: i64| {
                let x = ((i as f32 - center) / scale).abs();
                if x < 1.0 { 1.0 - x } else { 0.0 }
            };
            let mut weights: Vec<f32> = (first..end).map(weight).collect();
            let sum = weights.iter().fold(0.0, |sum, w| sum + w);
            weights.iter_mut().for_each(|w| *w /= sum);
            Taps { first: first as usize, weights }
        })
        .collect()
}

/// How many threads to share a picture of `pixels` among: a small one is done sooner than they start.
fn threads(pixels: usize) -> usize {
    if cfg!(target_family = "wasm") || pixels < 1 << 20 {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

/// `img` in `to_w` × `to_h` pixels.
pub fn triangle<P>(img: &ImageBuffer<P, Vec<u8>>, to_w: u32, to_h: u32) -> ImageBuffer<P, Vec<u8>>
where
    P: Pixel<Subpixel = u8> + 'static,
{
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || to_w == 0 || to_h == 0 || (w, h) == (to_w, to_h) {
        return image::imageops::resize(img, to_w, to_h, image::imageops::FilterType::Triangle);
    }
    let of = usize::from(P::CHANNEL_COUNT);
    let across = match of {
        3 => across::<3>,
        4 => across::<4>,
        _ => return image::imageops::resize(img, to_w, to_h, image::imageops::FilterType::Triangle),
    };
    let stride = w as usize * of;
    let (columns, rows) = (taps(w, to_w), taps(h, to_h));
    let mut out = ImageBuffer::new(to_w, to_h);
    // The rows from `first` on, with `line` as room for one of the source.
    let source: &[u8] = img;
    let part = |first: usize, out: &mut [u8], line: &mut [f32]| {
        for (row, out) in rows[first..].iter().zip(out.chunks_exact_mut(to_w as usize * of)) {
            line.fill(0.0);
            for (source, weight) in source.chunks_exact(stride).skip(row.first).zip(&row.weights) {
                for (sum, value) in line.iter_mut().zip(source) {
                    *sum += f32::from(*value) * weight;
                }
            }
            across(line, &columns, out);
        }
    };
    let threads = threads(w as usize * h as usize);
    let each = (to_h as usize).div_ceil(threads);
    let mut lines = vec![0f32; stride * threads];
    let parts = out.chunks_mut(each * to_w as usize * of).zip(lines.chunks_exact_mut(stride)).enumerate();
    if threads == 1 {
        parts.for_each(|(i, (out, line))| part(i * each, out, line));
    } else {
        std::thread::scope(|scope| {
            for (i, (out, line)) in parts {
                let part = &part;
                scope.spawn(move || part(i * each, out, line));
            }
        });
    }
    out
}

/// One row of the result from `line`, whose pixels have `N` values each.
fn across<const N: usize>(line: &[f32], columns: &[Taps], out: &mut [u8]) {
    let (pixels, _) = line.as_chunks::<N>();
    for (column, out) in columns.iter().zip(out.as_chunks_mut::<N>().0) {
        let mut sum = [0f32; N];
        for (pixel, weight) in pixels[column.first..].iter().zip(&column.weights) {
            for (sum, value) in sum.iter_mut().zip(pixel) {
                *sum += value * weight;
            }
        }
        for (out, sum) in out.iter_mut().zip(sum) {
            // The same as `round`, without a call for each value.
            let sum = sum.clamp(0.0, 255.0);
            let whole = sum as u8;
            *out = whole + u8::from(sum - f32::from(whole) >= 0.5);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_bytes_as_the_image_crate() {
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        for ((w, h), (to_w, to_h)) in [
            ((301, 200), (64, 43)),
            ((97, 131), (96, 130)),
            ((40, 9), (16, 1)),
            ((5, 300), (1, 64)),
            ((30, 20), (45, 60)),
            ((1201, 1000), (512, 426)),
            ((1500, 800), (4, 2)),
        ] {
            let img = image::RgbaImage::from_fn(w, h, |_, _| image::Rgba([noise(), noise(), noise(), noise()]));
            let expected = image::imageops::resize(&img, to_w, to_h, image::imageops::FilterType::Triangle);
            assert!(triangle(&img, to_w, to_h) == expected, "{w}×{h} to {to_w}×{to_h}");
            // An opaque picture is the same made smaller before or after it gets its alpha.
            let rgb = image::DynamicImage::ImageRgba8(img).into_rgb8();
            let opaque = image::DynamicImage::ImageRgb8(rgb.clone()).into_rgba8();
            let after = image::DynamicImage::ImageRgb8(triangle(&rgb, to_w, to_h)).into_rgba8();
            assert!(after == triangle(&opaque, to_w, to_h), "opaque {w}×{h} to {to_w}×{to_h}");
        }
    }
}
