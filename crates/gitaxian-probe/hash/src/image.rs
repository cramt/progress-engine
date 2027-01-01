//! Frames as the camera hands them over, and the grey images the hash reads.

/// One camera frame: `width * height` RGBA pixels, row by row.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    width: usize,
    height: usize,
    rgba: &'a [u8],
}

impl<'a> Frame<'a> {
    /// `None` when `rgba` is not `width * height` pixels, or the frame is empty.
    pub fn new(width: usize, height: usize, rgba: &'a [u8]) -> Option<Self> {
        (width > 0 && height > 0 && rgba.len() == width * height * 4).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub(crate) fn rgba(&self) -> &'a [u8] {
        self.rgba
    }
}

/// A grey image, one `f32` per pixel on 0-255.
#[derive(Clone)]
pub struct Luma {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) pixels: Vec<f32>,
}

impl Luma {
    pub fn of(frame: Frame) -> Self {
        let pixels = frame
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| 0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]))
            .collect();
        Self {
            width: frame.width,
            height: frame.height,
            pixels,
        }
    }

    /// Half the size each way, each pixel the mean of the four it covers.
    pub(crate) fn half(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let at = |x: usize, y: usize| {
            self.pixels[y.min(self.height - 1) * self.width + x.min(self.width - 1)]
        };
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = (2 * x, 2 * y);
                pixels.push(
                    (at(sx, sy) + at(sx + 1, sy) + at(sx, sy + 1) + at(sx + 1, sy + 1)) / 4.0,
                );
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Bilinear, with the edge pixels extended past the border.
    pub(crate) fn sample(&self, x: f32, y: f32) -> f32 {
        let x = x.clamp(0.0, (self.width - 1) as f32);
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |x: usize, y: usize| self.pixels[y * self.width + x];
        let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * fx;
        let bottom = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * fx;
        top + (bottom - top) * fy
    }
}

/// A frame's grey image at every halving, so a card is hashed from pixels
/// about as many as the hash reads however close the camera is.
pub struct Pyramid {
    levels: Vec<Luma>,
}

impl Pyramid {
    pub fn of(frame: Frame) -> Self {
        let mut levels = vec![Luma::of(frame)];
        while let Some(last) = levels.last() {
            if last.width.min(last.height) < 64 {
                break;
            }
            let next = last.half();
            levels.push(next);
        }
        Self { levels }
    }

    /// The smallest level on which a span `long` pixels long at full size is
    /// still at least `at_least` pixels, and the scale from full size to it.
    pub(crate) fn level_for(&self, long: f32, at_least: f32) -> (&Luma, f32) {
        let mut scale = 1.0;
        let mut pick = &self.levels[0];
        for level in &self.levels[1..] {
            if long * scale / 2.0 < at_least {
                break;
            }
            scale /= 2.0;
            pick = level;
        }
        (pick, scale)
    }
}
